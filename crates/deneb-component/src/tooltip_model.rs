//! 结构化 Tooltip 模型（v6）— provider 侧按 tooltip 配置合成
//!
//! 宿主只负责绘制 `TooltipModel`；模板为安全字符串占位（`{field}` /
//! `{x}` / `{y}` / `{series}` / `{value}` / `{share}` / `{path}`），不支持
//! 表达式/脚本。

use crate::layout::format_with_spec;
use crate::spec::{ChartSpec, TooltipTrigger};
use crate::theme::Theme;
use deneb_core::{DataTable, FieldValue};
use std::collections::HashMap;

/// tooltip 行
#[derive(Clone, Debug, PartialEq)]
pub struct TooltipRow {
    /// 行标签
    pub label: String,
    /// 格式化后的值文本
    pub value: String,
    /// 可选色点颜色
    pub color: Option<String>,
    /// 是否绘制色点
    pub swatch: bool,
}

/// tooltip 模型
#[derive(Clone, Debug, PartialEq)]
pub struct TooltipModel {
    /// 标题文本
    pub title: Option<String>,
    /// 数据行
    pub rows: Vec<TooltipRow>,
    /// 底部说明（share 等）
    pub footer: Option<String>,
}

/// item 触发：给定行索引生成单条 datum 的 tooltip
pub fn build_item_tooltip<T: Theme>(
    spec: &ChartSpec,
    theme: &T,
    data: &DataTable,
    row_idx: usize,
) -> Option<TooltipModel> {
    let default_cfg = crate::spec::TooltipConfig::default();
    let cfg = spec.tooltip.as_ref().unwrap_or(&default_cfg);
    if cfg.trigger == TooltipTrigger::None {
        return None;
    }
    let map = field_map(data, row_idx);
    let total = numeric_total(data, spec);
    let x_val = spec
        .encoding
        .x
        .as_ref()
        .and_then(|f| map.get(&f.name).cloned())
        .unwrap_or_default();
    let y_val = spec
        .encoding
        .y
        .as_ref()
        .and_then(|f| map.get(&f.name).cloned())
        .unwrap_or_default();
    let color_val = spec
        .encoding
        .color
        .as_ref()
        .and_then(|f| map.get(&f.name).cloned());
    let series = color_val.clone().unwrap_or_default();
    let path = tooltip_path(spec, data, row_idx).unwrap_or_else(|| x_val.clone());
    let raw_value = spec
        .encoding
        .y
        .as_ref()
        .and_then(|f| data.get_column(&f.name))
        .and_then(|c| c.get(row_idx))
        .and_then(FieldValue::as_numeric)
        .unwrap_or(0.0);
    let share = if total > 0.0 {
        raw_value / total * 100.0
    } else {
        0.0
    };

    let mut ctx = map.clone();
    ctx.insert("x".into(), x_val.clone());
    ctx.insert("y".into(), y_val.clone());
    ctx.insert("value".into(), y_val.clone());
    ctx.insert("series".into(), series);
    ctx.insert("share".into(), format!("{share:.1}%"));
    ctx.insert("path".into(), path.clone());

    let title = cfg
        .title
        .as_deref()
        .map(|t| render_template(t, &ctx))
        .or_else(|| (!x_val.is_empty()).then_some(x_val.clone()));
    let mut rows = if cfg.rows.is_empty() {
        let mut rows = default_rows(spec, theme, data, &map, &x_val);
        if let Some(fmt) = cfg.value_format.as_deref() {
            if let Some(first) = rows.first_mut() {
                if first.label == y_field_label(spec) {
                    if let Some(formatted) = format_number_text(&raw_value, Some(fmt)) {
                        first.value = formatted;
                    }
                }
            }
        }
        rows
    } else {
        cfg.rows
            .iter()
            .map(|rt| {
                let label = rt
                    .label
                    .as_deref()
                    .map(|t| render_template(t, &ctx))
                    .unwrap_or_else(|| y_field_label(spec).to_string());
                let fmt = rt.format.as_deref().or(cfg.value_format.as_deref());
                let raw_tmpl = rt.value.as_deref().unwrap_or("{y}");
                let value = if raw_tmpl.contains('{') {
                    let c2 = formatted_row_context(&ctx, data, row_idx, raw_value, fmt);
                    render_template(raw_tmpl, &c2)
                } else {
                    raw_tmpl.to_string()
                };
                let color = series_color(spec, theme, data, color_val.as_deref());
                TooltipRow {
                    label,
                    value,
                    color,
                    swatch: color_val.is_some(),
                }
            })
            .collect()
    };
    append_overlay_layer_rows(
        spec,
        theme,
        data,
        &mut rows,
        &[row_idx],
        cfg.value_format.as_deref(),
    );
    let footer = if cfg.share {
        Some(format!("share {share:.1}%"))
    } else {
        None
    };
    Some(TooltipModel {
        title,
        rows,
        footer,
    })
}

/// axis 触发：对同一 x 值的若干行合集生成 tooltip
pub fn build_axis_tooltip<T: Theme>(
    spec: &ChartSpec,
    theme: &T,
    data: &DataTable,
    row_indices: &[usize],
) -> Option<TooltipModel> {
    let default_cfg = crate::spec::TooltipConfig::default();
    let cfg = spec.tooltip.as_ref().unwrap_or(&default_cfg);
    if cfg.trigger != TooltipTrigger::Axis || row_indices.is_empty() {
        return None;
    }
    let first_map = field_map(data, row_indices[0]);
    let x_name = spec
        .encoding
        .x
        .as_ref()
        .map(|f| f.name.as_str())
        .unwrap_or("");
    let x_val = first_map.get(x_name).cloned().unwrap_or_default();
    let total = numeric_total(data, spec);
    let mut ctx = first_map.clone();
    ctx.insert("x".into(), x_val.clone());
    ctx.insert("series".into(), String::new());
    ctx.insert("y".into(), String::new());
    ctx.insert("value".into(), String::new());
    ctx.insert("share".into(), String::new());
    let title = cfg
        .title
        .as_deref()
        .map(|t| render_template(t, &ctx))
        .or_else(|| (!x_val.is_empty()).then_some(x_val.clone()));

    let color_col = spec
        .encoding
        .color
        .as_ref()
        .and_then(|f| data.get_column(&f.name));
    let y_col = spec
        .encoding
        .y
        .as_ref()
        .and_then(|f| data.get_column(&f.name));
    let fmt_all = cfg.value_format.as_deref();
    let mut rows = if cfg.rows.is_empty() {
        row_indices
            .iter()
            .map(|&ri| {
                let map = field_map(data, ri);
                let series_val = color_col
                    .and_then(|c| c.get(ri))
                    .and_then(value_text)
                    .unwrap_or_default();
                let raw = y_col
                    .and_then(|c| c.get(ri))
                    .and_then(FieldValue::as_numeric)
                    .unwrap_or(0.0);
                let value = format_number_text(&raw, fmt_all).unwrap_or_else(|| format!("{raw}"));
                let share = if total > 0.0 {
                    raw / total * 100.0
                } else {
                    0.0
                };
                let label = if series_val.is_empty() {
                    y_field_label(spec).to_string()
                } else {
                    series_val.clone()
                };
                let color = series_color(
                    spec,
                    theme,
                    data,
                    (!series_val.is_empty()).then_some(series_val.as_str()),
                );
                let mut value = value;
                if cfg.share {
                    value.push_str(&format!(" ({share:.1}%)"));
                }
                let _ = map;
                TooltipRow {
                    label,
                    value,
                    color,
                    swatch: !series_val.is_empty(),
                }
            })
            .collect()
    } else {
        let mut rows = Vec::new();
        for &ri in row_indices {
            let map = field_map(data, ri);
            let series_val = color_col
                .and_then(|c| c.get(ri))
                .and_then(value_text)
                .unwrap_or_default();
            let raw = y_col
                .and_then(|c| c.get(ri))
                .and_then(FieldValue::as_numeric)
                .unwrap_or(0.0);
            let share = if total > 0.0 {
                raw / total * 100.0
            } else {
                0.0
            };
            let mut rctx = map;
            rctx.insert("x".into(), x_val.clone());
            rctx.insert("series".into(), series_val.clone());
            rctx.insert(
                "y".into(),
                value_text(&FieldValue::Numeric(raw)).unwrap_or_default(),
            );
            rctx.insert("value".into(), rctx["y"].clone());
            rctx.insert("share".into(), format!("{share:.1}%"));
            rctx.insert(
                "path".into(),
                tooltip_path(spec, data, ri).unwrap_or_else(|| x_val.clone()),
            );
            for rt in &cfg.rows {
                let label = rt
                    .label
                    .as_deref()
                    .map(|t| render_template(t, &rctx))
                    .unwrap_or_else(|| y_field_label(spec).to_string());
                let fmt = rt.format.as_deref().or(cfg.value_format.as_deref());
                let mut value = match rt.value.as_deref() {
                    Some(tmpl) => {
                        let c2 = formatted_row_context(&rctx, data, ri, raw, fmt);
                        render_template(tmpl, &c2)
                    }
                    None => format_number_text(&raw, fmt).unwrap_or_else(|| format!("{raw}")),
                };
                if cfg.share && !rt.value.as_deref().is_some_and(|t| t.contains("{share}")) {
                    value.push_str(&format!(" ({share:.1}%)"));
                }
                rows.push(TooltipRow {
                    label,
                    value,
                    color: series_color(
                        spec,
                        theme,
                        data,
                        (!series_val.is_empty()).then_some(series_val.as_str()),
                    ),
                    swatch: !series_val.is_empty(),
                });
            }
        }
        rows
    };
    if let Some(&first_row) = row_indices.first() {
        append_overlay_layer_rows(spec, theme, data, &mut rows, &[first_row], fmt_all);
    }
    Some(TooltipModel {
        title,
        rows,
        footer: if cfg.share {
            Some(format!("share of total"))
        } else {
            None
        },
    })
}

/// 复合图层行：同一 x/行下追加每层 y 值（图层显示名 + 图层色）
fn append_overlay_layer_rows<T: Theme>(
    spec: &ChartSpec,
    theme: &T,
    data: &DataTable,
    rows: &mut Vec<TooltipRow>,
    row_indices: &[usize],
    fmt: Option<&str>,
) {
    if spec.layers.is_empty() {
        return;
    }
    for (layer_idx, layer) in spec.layers.iter().enumerate() {
        let y_name = layer
            .y_field
            .as_deref()
            .or_else(|| spec.encoding.y.as_ref().map(|f| f.name.as_str()));
        let Some(y_name) = y_name else { continue };
        let Some(col) = data.get_column(y_name) else {
            continue;
        };
        let color = layer
            .series_style
            .iter()
            .find_map(|s| {
                (s.field_value == "*" || s.field_value == layer.key)
                    .then(|| s.color.clone())
                    .flatten()
            })
            .or_else(|| layer.series_style.iter().find_map(|s| s.color.clone()))
            .or_else(|| {
                theme
                    .palette(spec.layers.len() + 1)
                    .get(layer_idx + 1)
                    .cloned()
            });
        for &ri in row_indices {
            let raw = col.get(ri).and_then(FieldValue::as_numeric).unwrap_or(0.0);
            let value = format_number_text(&raw, fmt).unwrap_or_else(|| format!("{raw}"));
            rows.push(TooltipRow {
                label: layer.display_name().to_string(),
                value,
                color: color.clone(),
                swatch: true,
            });
        }
    }
}

fn field_map(data: &DataTable, row: usize) -> HashMap<String, String> {
    let mut map = HashMap::new();
    for col in &data.columns {
        if let Some(v) = col.get(row) {
            map.insert(col.name.clone(), value_text(v).unwrap_or_default());
        }
    }
    map
}

fn value_text(v: &FieldValue) -> Option<String> {
    match v {
        FieldValue::Numeric(n) => Some(format!("{n}")),
        FieldValue::Text(s) => Some(s.clone()),
        FieldValue::Timestamp(t) => Some(crate::layout::format_timestamp_pattern(*t, "%Y-%m-%d")),
        FieldValue::Bool(b) => Some(b.to_string()),
        FieldValue::Null => None,
    }
}

fn numeric_total(data: &DataTable, spec: &ChartSpec) -> f64 {
    spec.encoding
        .y
        .as_ref()
        .and_then(|f| data.get_column(&f.name))
        .map(|c| {
            c.values
                .iter()
                .filter_map(FieldValue::as_numeric)
                .filter(|v| v.is_finite())
                .sum::<f64>()
        })
        .unwrap_or(0.0)
}

fn tooltip_path(spec: &ChartSpec, data: &DataTable, row: usize) -> Option<String> {
    if let Some(tmpl) = spec.tooltip.as_ref().and_then(|t| t.path.as_deref()) {
        let map = field_map(data, row);
        return Some(render_template(tmpl, &map));
    }
    let x = spec
        .encoding
        .x
        .as_ref()
        .and_then(|f| data.get_column(&f.name))
        .and_then(|c| c.get(row))
        .and_then(value_text);
    let color = spec
        .encoding
        .color
        .as_ref()
        .and_then(|f| data.get_column(&f.name))
        .and_then(|c| c.get(row))
        .and_then(value_text);
    match (color, x) {
        (Some(g), Some(l)) => Some(format!("{g} / {l}")),
        (None, Some(l)) => Some(l),
        _ => None,
    }
}

fn series_color<T: Theme>(
    spec: &ChartSpec,
    theme: &T,
    data: &DataTable,
    series: Option<&str>,
) -> Option<String> {
    let key = series?;
    let field = spec.encoding.color.as_ref()?;
    let col = data.get_column(&field.name)?;
    let mut unique: Vec<String> = Vec::new();
    for v in &col.values {
        if let Some(text) = value_text(v) {
            if !unique.iter().any(|u| u == &text) {
                unique.push(text);
            }
        }
    }
    let idx = unique.iter().position(|u| u == key)?;
    let palette = theme.palette(unique.len().max(1));
    if palette.is_empty() {
        return None;
    }
    palette.get(idx % palette.len()).cloned()
}

fn default_rows<T: Theme>(
    spec: &ChartSpec,
    theme: &T,
    data: &DataTable,
    map: &HashMap<String, String>,
    x_val: &str,
) -> Vec<TooltipRow> {
    let _ = theme;
    let mut rows = Vec::new();
    let x_name = spec
        .encoding
        .x
        .as_ref()
        .map(|f| f.name.as_str())
        .unwrap_or("");
    let y_name = spec
        .encoding
        .y
        .as_ref()
        .map(|f| f.name.as_str())
        .unwrap_or("");
    if !y_name.is_empty() {
        if let Some(v) = map.get(y_name) {
            rows.push(TooltipRow {
                label: y_name.to_string(),
                value: v.clone(),
                color: None,
                swatch: false,
            });
        }
    }
    for col in &data.columns {
        if col.name == x_name || col.name == y_name {
            continue;
        }
        if let Some(v) = map.get(&col.name) {
            rows.push(TooltipRow {
                label: col.name.clone(),
                value: v.clone(),
                color: None,
                swatch: false,
            });
        }
    }
    if rows.is_empty() && !x_val.is_empty() {
        rows.push(TooltipRow {
            label: "value".into(),
            value: x_val.to_string(),
            color: None,
            swatch: false,
        });
    }
    rows
}

fn y_field_label(spec: &ChartSpec) -> &str {
    spec.encoding
        .y
        .as_ref()
        .map(|f| f.name.as_str())
        .unwrap_or("value")
}

fn format_number_text(v: &f64, fmt: Option<&str>) -> Option<String> {
    let fmt = fmt?;
    format_with_spec(*v, fmt).or_else(|| Some(format!("{v}")))
}

/// 行模板上下文：按 fmt 格式化该行所有数值列（模板 `{field}` 也服从行
/// 的 `format`，如 `{open}` + `.2f` / `{volume}` + `,.0f`），并同步 y/value。
fn formatted_row_context(
    ctx: &HashMap<String, String>,
    data: &DataTable,
    row: usize,
    raw_value: f64,
    fmt: Option<&str>,
) -> HashMap<String, String> {
    let mut out = ctx.clone();
    if let Some(fmt) = fmt {
        for col in &data.columns {
            if let Some(FieldValue::Numeric(n)) = col.get(row) {
                if let Some(formatted) = format_number_text(n, Some(fmt)) {
                    out.insert(col.name.clone(), formatted);
                }
            }
        }
        if let Some(formatted) = format_number_text(&raw_value, Some(fmt)) {
            out.insert("y".into(), formatted.clone());
            out.insert("value".into(), formatted);
        }
    }
    out
}

/// 安全模板替换：`{ident}` 占位，`{{`/`}}` 字面量；未知占位保留原样。
pub fn render_template(tmpl: &str, ctx: &HashMap<String, String>) -> String {
    let mut out = String::with_capacity(tmpl.len());
    let mut chars = tmpl.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '{' {
            if chars.peek() == Some(&'{') {
                chars.next();
                out.push('{');
                continue;
            }
            let mut key = String::new();
            let mut closed = false;
            for k in chars.by_ref() {
                if k == '}' {
                    closed = true;
                    break;
                }
                key.push(k);
            }
            if closed {
                if let Some(v) = ctx.get(key.trim()) {
                    out.push_str(v);
                } else {
                    out.push('{');
                    out.push_str(&key);
                    out.push('}');
                }
            } else {
                out.push('{');
                out.push_str(&key);
            }
        } else if c == '}' && chars.peek() == Some(&'}') {
            chars.next();
            out.push('}');
        } else {
            out.push(c);
        }
    }
    out
}

/// 验证模板文法（供宿主/工厂复用）：未知 `{ident}` 返回 Err(ident)。
pub fn validate_template(tmpl: &str, allowed: &[String]) -> Result<(), String> {
    let mut chars = tmpl.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '{' {
            if chars.peek() == Some(&'{') {
                chars.next();
                continue;
            }
            let mut key = String::new();
            let mut closed = false;
            for k in chars.by_ref() {
                if k == '}' {
                    closed = true;
                    break;
                }
                key.push(k);
            }
            if !closed {
                return Err(format!("unclosed '{{' in template `{tmpl}`"));
            }
            let key = key.trim().to_string();
            if !allowed.contains(&key) {
                return Err(format!("unknown tooltip placeholder `{{{key}}}`"));
            }
        } else if c == '}' {
            if chars.peek() == Some(&'}') {
                chars.next();
            } else {
                return Err(format!("unmatched '}}' in template `{tmpl}`"));
            }
        }
    }
    Ok(())
}

/// 验证 spec 的 tooltip 配置（模板占位/格式说明符）对照数据表的字段集。
///
/// 数据为空时不校验（列尚未到达）；有行时要求模板引用的字段确实存在、
/// 格式符符合 d3-format 子集。返回结构化错误消息供 provider Err 面使用。
pub fn validate_tooltip_config(spec: &ChartSpec, data: &DataTable) -> Result<(), String> {
    let Some(cfg) = &spec.tooltip else {
        return Ok(());
    };
    if data.row_count() == 0 {
        return Ok(());
    }
    let allowed = allowed_placeholders(data, &[]);
    if let Some(t) = &cfg.title {
        validate_template(t, &allowed)?;
    }
    if let Some(t) = &cfg.path {
        validate_template(t, &allowed)?;
    }
    if let Some(f) = &cfg.value_format {
        if crate::layout::number_format::parse_spec(f).is_none() {
            return Err(format!(
                "tooltip.valueFormat `{f}` is not a valid d3-format subset"
            ));
        }
    }
    for (i, row) in cfg.rows.iter().enumerate() {
        if let Some(t) = &row.label {
            validate_template(t, &allowed).map_err(|e| format!("tooltip.rows[{i}].label: {e}"))?;
        }
        if let Some(t) = &row.value {
            validate_template(t, &allowed).map_err(|e| format!("tooltip.rows[{i}].value: {e}"))?;
        }
        if let Some(f) = &row.format {
            if crate::layout::number_format::parse_spec(f).is_none() {
                return Err(format!(
                    "tooltip.rows[{i}].format `{f}` is not a valid d3-format subset"
                ));
            }
        }
    }
    Ok(())
}

/// 默认可用占位名（保留 + 数据列名）
pub fn allowed_placeholders(data: &DataTable, extra: &[String]) -> Vec<String> {
    let mut v: Vec<String> = vec![
        "x".into(),
        "y".into(),
        "series".into(),
        "value".into(),
        "share".into(),
        "path".into(),
    ];
    for col in &data.columns {
        if !v.contains(&col.name) {
            v.push(col.name.clone());
        }
    }
    for e in extra {
        if !v.contains(e) {
            v.push(e.clone());
        }
    }
    v
}
