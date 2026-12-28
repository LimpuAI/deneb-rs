//! 聚合特殊标记渲染：markPoint（max/min/avg/median/sum/first/last/value）
//! 与 markLine（水平/垂直线 + 均值/阈线 + 可定制标签/箭头）。

use crate::annotations::{build_x_map, build_y_map, XMap};
use crate::layout::{format_with_spec, LayoutResult, TickCalculator};
use crate::spec::{ChartSpec, MarkLabelConfig, MarkLine, MarkPoint, SeriesStyle};
use crate::theme::Theme;
use deneb_core::color::contrast_ink;
use deneb_core::{
    BoundingBox, Column, DataTable, DrawCmd, FieldValue, FillStyle, HitRegion, LinearScale,
    PathSegment, RenderOutput, Scale, StrokeStyle, TextAnchor, TextBaseline, TextStyle,
};

#[derive(Clone, Copy, Debug)]
struct AggValue {
    value: f64,
    row: Option<usize>,
    count: usize,
}

fn field_numeric<'a>(data: &'a DataTable, field: &str) -> Option<&'a Column> {
    data.get_column(field)
}

fn value_numeric(v: &FieldValue) -> Option<f64> {
    v.as_numeric().or_else(|| v.as_timestamp())
}

fn resolve_aggregate(
    spec: &ChartSpec,
    data: &DataTable,
    kind: &str,
    field_opt: Option<&str>,
    series_opt: Option<&str>,
    explicit_value: Option<f64>,
    x_axis: bool,
) -> Option<AggValue> {
    let default_field = if x_axis {
        spec.encoding.x.as_ref().map(|f| f.name.as_str())
    } else {
        spec.encoding.y.as_ref().map(|f| f.name.as_str())
    };
    let field = field_opt.filter(|s| !s.is_empty()).or(default_field)?;
    let col = field_numeric(data, field)?;
    let color_col = spec
        .encoding
        .color
        .as_ref()
        .and_then(|f| data.get_column(&f.name));
    let series_filter = series_opt.filter(|s| !s.is_empty() && *s != "*");
    if kind == "value" {
        let value = explicit_value?;
        let mut count = 0usize;
        for row in 0..data.row_count() {
            if let Some(series) = series_filter {
                let Some(c) = color_col else { continue };
                let Some(text) = c.get(row).and_then(FieldValue::as_text) else {
                    continue;
                };
                if text != series {
                    continue;
                }
            }
            count += 1;
        }
        return Some(AggValue {
            value,
            row: None,
            count,
        });
    }
    let mut rows: Vec<(usize, f64)> = Vec::new();
    for row in 0..data.row_count() {
        if let Some(series) = series_filter {
            let Some(c) = color_col else { continue };
            let Some(text) = c.get(row).and_then(FieldValue::as_text) else {
                continue;
            };
            if text != series {
                continue;
            }
        }
        if let Some(n) = col
            .get(row)
            .and_then(value_numeric)
            .filter(|n| n.is_finite())
        {
            rows.push((row, n));
        }
    }
    if rows.is_empty() {
        return None;
    }
    let count = rows.len();
    match kind {
        "max" | "min" | "first" | "last" => {
            let (row, value) =
                match kind {
                    "max" => rows.iter().copied().max_by(|a, b| {
                        a.1.partial_cmp(&b.1).unwrap_or(std::cmp::Ordering::Equal)
                    })?,
                    "min" => rows.iter().copied().min_by(|a, b| {
                        a.1.partial_cmp(&b.1).unwrap_or(std::cmp::Ordering::Equal)
                    })?,
                    "first" => rows[0],
                    _ => *rows.last()?,
                };
            Some(AggValue {
                value,
                row: Some(row),
                count,
            })
        }
        "sum" => Some(AggValue {
            value: rows.iter().map(|r| r.1).sum(),
            row: Some(rows[count / 2].0),
            count,
        }),
        "avg" => Some(AggValue {
            value: rows.iter().map(|r| r.1).sum::<f64>() / count as f64,
            row: Some(rows[count / 2].0),
            count,
        }),
        "median" => {
            let mut vals = rows.clone();
            vals.sort_by(|a, b| a.1.partial_cmp(&b.1).unwrap_or(std::cmp::Ordering::Equal));
            let mid = count / 2;
            let value = if count % 2 == 0 {
                (vals[mid - 1].1 + vals[mid].1) / 2.0
            } else {
                vals[mid].1
            };
            Some(AggValue {
                value,
                row: Some(vals[mid].0),
                count,
            })
        }
        _ => None,
    }
}

fn format_number_with(value: f64, format: Option<&str>) -> String {
    if let Some(fmt) = format.filter(|s| !s.trim().is_empty()) {
        if let Some(out) = format_with_spec(value, fmt) {
            return out;
        }
        if fmt.contains("{}") {
            return fmt.replace("{}", &TickCalculator::format_number(value));
        }
    }
    TickCalculator::format_number(value)
}

fn render_label_text(
    label: &MarkLabelConfig,
    kind: &str,
    value: f64,
    series: Option<&str>,
    field: &str,
    x_text: Option<&str>,
) -> String {
    let formatted = format_number_with(value, label.format.as_deref());
    let template = label.text.as_deref().unwrap_or("{value}");
    let mut out = template.to_string();
    let replacements = [
        ("{value}", formatted.as_str()),
        ("{kind}", kind),
        ("{series}", series.unwrap_or("")),
        ("{field}", field),
        ("{x}", x_text.unwrap_or("")),
    ];
    for (needle, replacement) in replacements {
        out = out.replace(needle, replacement);
    }
    out
}

fn series_slot(spec: &ChartSpec, data: &DataTable, series: Option<&str>) -> usize {
    let (Some(series), Some(color_field)) = (series, spec.encoding.color.as_ref()) else {
        return 0;
    };
    let Some(col) = data.get_column(&color_field.name) else {
        return 0;
    };
    let mut labels: Vec<&str> = Vec::new();
    for v in &col.values {
        if let Some(text) = v.as_text() {
            if !labels.contains(&text) {
                labels.push(text);
            }
        }
    }
    labels
        .iter()
        .position(|label| *label == series)
        .unwrap_or(0)
}

fn mark_color<T: Theme>(
    spec: &ChartSpec,
    data: &DataTable,
    theme: &T,
    style: Option<&SeriesStyle>,
    series: Option<&str>,
    explicit: Option<&str>,
) -> String {
    explicit
        .map(str::to_string)
        .or_else(|| style.and_then(|s| s.color.clone()))
        .unwrap_or_else(|| theme.series_color(series_slot(spec, data, series)))
}

fn label_text_style<T: Theme>(fs: f64, color: &str, theme: &T) -> TextStyle {
    TextStyle::new()
        .with_font_size(fs)
        .with_font_family(theme.font_family())
        .with_fill(FillStyle::Color(color.to_string()))
}

#[allow(clippy::too_many_arguments)]
fn push_hit(
    hits: &mut Vec<HitRegion>,
    bounds: (f64, f64, f64, f64),
    part: &str,
    id: Option<&str>,
    kind: &str,
    value: f64,
    series: Option<&str>,
    text: &str,
    field: &str,
    extra: &[(&str, FieldValue)],
) {
    let mut region = HitRegion::new(
        0,
        None,
        BoundingBox::new(bounds.0, bounds.1, bounds.2, bounds.3),
        Vec::new(),
    )
    .with_part(part);
    if let Some(id) = id {
        region = region.with_meta("mark_id", FieldValue::Text(id.to_string()));
    }
    region = region
        .with_meta("mark_kind", FieldValue::Text(kind.to_string()))
        .with_meta("value", FieldValue::Numeric(value))
        .with_meta("text", FieldValue::Text(text.to_string()))
        .with_meta("field", FieldValue::Text(field.to_string()));
    if let Some(series) = series {
        region = region.with_meta("series", FieldValue::Text(series.to_string()));
    }
    for (k, v) in extra {
        region = region.with_meta(*k, v.clone());
    }
    hits.push(region);
}

fn draw_centered_bubble<T: Theme>(
    out: &mut RenderOutput,
    cx: f64,
    cy: f64,
    text: &str,
    label: &MarkLabelConfig,
    default_color: &str,
    theme: &T,
) {
    let fs = label
        .font_size
        .unwrap_or_else(|| theme.tick_font_size())
        .clamp(8.0, 28.0);
    let pad = label.padding.unwrap_or(4.0).clamp(0.0, 16.0);
    let text_w = text.chars().count() as f64 * fs * 0.6;
    let text_h = fs * 1.2;
    let color = label
        .color
        .clone()
        .unwrap_or_else(|| default_color.to_string());
    if let Some(bg) = &label.background {
        let bw = text_w + pad * 2.0;
        let bh = text_h + pad * 2.0;
        out.add_command(DrawCmd::Rect {
            x: cx - bw / 2.0,
            y: cy - bh / 2.0,
            width: bw,
            height: bh,
            fill: Some(FillStyle::Color(bg.clone())),
            stroke: None,
            corner_radius: Some(bh / 2.0),
            corner_radii: None,
            id: None,
        });
    }
    out.add_command(DrawCmd::Text {
        x: cx,
        y: cy,
        content: text.to_string(),
        style: label_text_style(fs, &color, theme),
        anchor: TextAnchor::Middle,
        baseline: TextBaseline::Middle,
    });
}

#[allow(clippy::too_many_arguments)]
fn draw_point_label<T: Theme>(
    output: &mut RenderOutput,
    theme: &T,
    label: &MarkLabelConfig,
    text: &str,
    px: f64,
    cy: f64,
    r: f64,
    size: f64,
    color: &str,
    default_color: Option<String>,
    inside_override: Option<String>,
    symbol: &str,
) {
    if text.is_empty() {
        return;
    }
    let position =
        label
            .position
            .as_deref()
            .unwrap_or(if symbol == "pin" { "inside" } else { "top" });
    if position == "inside" {
        let fs = label
            .font_size
            .unwrap_or((size * 0.32).clamp(8.0, 14.0))
            .clamp(7.0, 20.0);
        let ink = label
            .color
            .clone()
            .or(inside_override)
            .unwrap_or_else(|| contrast_ink(color));
        output.add_command(DrawCmd::Text {
            x: px,
            y: cy,
            content: text.to_string(),
            style: label_text_style(fs, &ink, theme),
            anchor: TextAnchor::Middle,
            baseline: TextBaseline::Middle,
        });
        return;
    }
    let fs = label
        .font_size
        .unwrap_or_else(|| theme.tick_font_size())
        .clamp(8.0, 24.0);
    let text_w = text.chars().count() as f64 * fs * 0.6;
    let text_h = fs * 1.2;
    let pad = label.padding.unwrap_or(4.0).clamp(0.0, 16.0);
    let gap = 5.0 + r * 0.2;
    let (cx, cy) = match position {
        "right" => (px + r + gap + text_w / 2.0 + pad, cy),
        "left" => (px - r - gap - text_w / 2.0 - pad, cy),
        "bottom" => (px, cy + r + gap + text_h / 2.0 + pad),
        _ => (px, cy - r - gap - text_h / 2.0 - pad),
    };
    let default_ink = label
        .color
        .clone()
        .or(default_color)
        .unwrap_or_else(|| theme.foreground_color().to_string());
    draw_centered_bubble(output, cx, cy, text, label, &default_ink, theme);
}

fn row_x_pixel(
    spec: &ChartSpec,
    data: &DataTable,
    x_map: &XMap,
    row: usize,
    x_text: &mut Option<String>,
) -> Option<f64> {
    let field = spec.encoding.x.as_ref()?;
    let col = data.get_column(&field.name)?;
    let value = col.get(row)?;
    if let Some(text) = value.as_text() {
        *x_text = Some(text.to_string());
        x_map.map_category(text)
    } else {
        let n = value.as_numeric().or_else(|| value.as_timestamp())?;
        *x_text = Some(TickCalculator::format_number(n));
        x_map.map_number(n)
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_mark_point<T: Theme>(
    spec: &ChartSpec,
    theme: &T,
    data: &DataTable,
    layout: &LayoutResult,
    x_map: &XMap,
    y_map: &Option<LinearScale>,
    mp: &MarkPoint,
    output: &mut RenderOutput,
    hits: &mut Vec<HitRegion>,
) {
    let series = mp.series.as_deref().filter(|s| !s.is_empty() && *s != "*");
    let Some(agg) = resolve_aggregate(
        spec,
        data,
        mp.kind.as_str(),
        mp.field.as_deref(),
        mp.series.as_deref(),
        mp.value,
        false,
    ) else {
        return;
    };
    let Some(y_map) = y_map.as_ref() else { return };
    let plot = &layout.plot_area;
    let py = y_map.map(agg.value);
    let mut x_text: Option<String> = None;
    let px = if mp.kind == "value" {
        if let Some(cat) = mp.category.as_deref() {
            x_text = Some(cat.to_string());
            x_map.map_category(cat)
        } else if let Some(x) = mp.x {
            x_map.map_number(x)
        } else if let Some(row) = agg.row {
            row_x_pixel(spec, data, x_map, row, &mut x_text)
        } else {
            None
        }
    } else if let Some(row) = agg.row {
        row_x_pixel(spec, data, x_map, row, &mut x_text)
    } else {
        None
    };
    let px = px.unwrap_or(plot.x + plot.width / 2.0);
    let style = spec.series_style_for(series);
    let color = mark_color(spec, data, theme, style, series, mp.color.as_deref());
    let field_name = mp
        .field
        .as_deref()
        .filter(|s| !s.is_empty())
        .or_else(|| spec.encoding.y.as_ref().map(|f| f.name.as_str()))
        .unwrap_or("");
    let label = mp.label.clone().unwrap_or_default();
    let text = render_label_text(
        &label,
        mp.kind.as_str(),
        agg.value,
        mp.series.as_deref(),
        field_name,
        x_text.as_deref(),
    );
    let symbol = mp.symbol.as_deref().unwrap_or("pin");
    let size = mp
        .size
        .unwrap_or(match symbol {
            "pin" => 32.0,
            _ => 20.0,
        })
        .clamp(12.0, 80.0);
    let bg = theme.background_color().to_string();
    let hit_bounds;

    match symbol {
        "circle" => {
            let r = size * 0.5;
            output.add_command(DrawCmd::Circle {
                cx: px,
                cy: py,
                r,
                fill: Some(FillStyle::Color(color.clone())),
                stroke: Some(StrokeStyle::WithWidth {
                    color: bg.clone(),
                    width: 1.5,
                }),
                id: None,
            });
            hit_bounds = (px - r - 2.0, py - r - 2.0, r * 2.0 + 4.0, r * 2.0 + 4.0);
            draw_point_label(
                output,
                theme,
                &label,
                &text,
                px,
                py,
                r,
                size,
                &color,
                Some(color.clone()),
                None,
                symbol,
            );
        }
        "diamond" => {
            let r = size * 0.5;
            output.add_command(DrawCmd::Path {
                segments: vec![
                    PathSegment::MoveTo(px, py - r),
                    PathSegment::LineTo(px + r, py),
                    PathSegment::LineTo(px, py + r),
                    PathSegment::LineTo(px - r, py),
                    PathSegment::Close,
                ],
                fill: Some(FillStyle::Color(color.clone())),
                stroke: Some(StrokeStyle::WithWidth {
                    color: bg.clone(),
                    width: 1.5,
                }),
                dash: None,
                line_cap: None,
                id: None,
            });
            hit_bounds = (px - r - 2.0, py - r - 2.0, r * 2.0 + 4.0, r * 2.0 + 4.0);
            draw_point_label(
                output,
                theme,
                &label,
                &text,
                px,
                py,
                r,
                size,
                &color,
                Some(color.clone()),
                None,
                symbol,
            );
        }
        _ => {
            // pin：尖端锚定数据点，圆头容纳标签
            let r = size * 0.38;
            let tail = (size - 2.0 * r).max(0.0);
            let cy = py - tail - r;
            output.add_command(DrawCmd::Path {
                segments: vec![
                    PathSegment::MoveTo(px - r * 0.55, cy + r * 0.65),
                    PathSegment::LineTo(px + r * 0.55, cy + r * 0.65),
                    PathSegment::LineTo(px, py),
                    PathSegment::Close,
                ],
                fill: Some(FillStyle::Color(color.clone())),
                stroke: None,
                dash: None,
                line_cap: None,
                id: None,
            });
            output.add_command(DrawCmd::Circle {
                cx: px,
                cy,
                r,
                fill: Some(FillStyle::Color(color.clone())),
                stroke: Some(StrokeStyle::WithWidth {
                    color: bg.clone(),
                    width: 1.5,
                }),
                id: None,
            });
            hit_bounds = (
                px - r - 2.0,
                cy - r - 2.0,
                r * 2.0 + 4.0,
                py - (cy - r) + 4.0,
            );
            draw_point_label(
                output,
                theme,
                &label,
                &text,
                px,
                cy,
                r,
                size,
                &color,
                None,
                Some(contrast_ink(&color)),
                symbol,
            );
        }
    }

    push_hit(
        hits,
        hit_bounds,
        "mark_point",
        mp.id.as_deref(),
        mp.kind.as_str(),
        agg.value,
        mp.series.as_deref(),
        &text,
        field_name,
        &[
            (
                "x",
                x_text
                    .clone()
                    .map(FieldValue::Text)
                    .unwrap_or(FieldValue::Null),
            ),
            ("count", FieldValue::Numeric(agg.count as f64)),
        ],
    );
}

#[allow(clippy::too_many_arguments)]
fn draw_line_label<T: Theme>(
    output: &mut RenderOutput,
    theme: &T,
    label: &MarkLabelConfig,
    text: &str,
    cx: f64,
    cy: f64,
    default_ink: &str,
    fs: f64,
) {
    let pad = label.padding.unwrap_or(4.0).clamp(0.0, 16.0);
    if let Some(bg) = &label.background {
        let w = text.chars().count() as f64 * fs * 0.6 + pad * 2.0;
        let h = fs * 1.2 + pad * 2.0;
        output.add_command(DrawCmd::Rect {
            x: cx - w / 2.0,
            y: cy - h / 2.0,
            width: w,
            height: h,
            fill: Some(FillStyle::Color(bg.clone())),
            stroke: None,
            corner_radius: Some(h / 2.0),
            corner_radii: None,
            id: None,
        });
    }
    let ink = label
        .color
        .clone()
        .unwrap_or_else(|| default_ink.to_string());
    output.add_command(DrawCmd::Text {
        x: cx,
        y: cy,
        content: text.to_string(),
        style: label_text_style(fs, &ink, theme),
        anchor: TextAnchor::Middle,
        baseline: TextBaseline::Middle,
    });
}

#[allow(clippy::too_many_arguments)]
fn draw_mark_line<T: Theme>(
    spec: &ChartSpec,
    theme: &T,
    data: &DataTable,
    layout: &LayoutResult,
    x_map: &XMap,
    y_map: &Option<LinearScale>,
    ml: &MarkLine,
    output: &mut RenderOutput,
    hits: &mut Vec<HitRegion>,
) {
    let axis_x = ml.axis.as_deref() == Some("x");
    let Some(agg) = resolve_aggregate(
        spec,
        data,
        ml.kind.as_str(),
        ml.field.as_deref(),
        ml.series.as_deref(),
        ml.value,
        axis_x,
    ) else {
        return;
    };
    let plot = &layout.plot_area;
    let series = ml.series.as_deref().filter(|s| !s.is_empty() && *s != "*");
    let style = spec.series_style_for(series);
    let color = mark_color(spec, data, theme, style, series, ml.color.as_deref());
    let field_name = ml
        .field
        .as_deref()
        .filter(|s| !s.is_empty())
        .or_else(|| {
            if axis_x {
                spec.encoding.x.as_ref().map(|f| f.name.as_str())
            } else {
                spec.encoding.y.as_ref().map(|f| f.name.as_str())
            }
        })
        .unwrap_or("");
    let x_text = if axis_x {
        Some(TickCalculator::format_number(agg.value))
    } else {
        None
    };
    let label_cfg = ml.label.clone().unwrap_or_default();
    let text = render_label_text(
        &label_cfg,
        ml.kind.as_str(),
        agg.value,
        ml.series.as_deref(),
        field_name,
        x_text.as_deref(),
    );
    let stroke_width = ml.stroke_width.unwrap_or(1.3).clamp(0.5, 8.0);
    let dash = ml.dash.clone().or(Some(vec![5.0, 4.0]));
    let label_position = ml
        .label_position
        .as_deref()
        .or(label_cfg.position.as_deref())
        .unwrap_or("end");
    let fs = label_cfg
        .font_size
        .unwrap_or_else(|| theme.tick_font_size())
        .clamp(8.0, 24.0);
    let pad = label_cfg.padding.unwrap_or(4.0).clamp(0.0, 16.0);
    let ink = label_cfg.color.clone().unwrap_or_else(|| color.clone());

    if axis_x {
        let Some(px) = x_map.map_number(agg.value) else {
            return;
        };
        let top = plot.y;
        let bottom = plot.y + plot.height;
        output.add_command(DrawCmd::Path {
            segments: vec![
                PathSegment::MoveTo(px, top),
                PathSegment::LineTo(px, bottom),
            ],
            fill: None,
            stroke: Some(StrokeStyle::WithWidth {
                color: color.clone(),
                width: stroke_width,
            }),
            dash,
            line_cap: Some("butt".to_string()),
            id: None,
        });
        if ml.start_dot {
            output.add_command(DrawCmd::Circle {
                cx: px,
                cy: bottom,
                r: 3.0,
                fill: Some(FillStyle::Color(color.clone())),
                stroke: None,
                id: None,
            });
        }
        if ml.end_arrow {
            output.add_command(DrawCmd::Path {
                segments: vec![
                    PathSegment::MoveTo(px, top),
                    PathSegment::LineTo(px - 4.0, top + 8.0),
                    PathSegment::LineTo(px + 4.0, top + 8.0),
                    PathSegment::Close,
                ],
                fill: Some(FillStyle::Color(color.clone())),
                stroke: None,
                dash: None,
                line_cap: None,
                id: None,
            });
        }
        if !text.is_empty() {
            let text_w = text.chars().count() as f64 * fs * 0.6;
            let text_h = fs * 1.2;
            let (cx, cy) = match label_position {
                "start" | "bottom" => (px, bottom - text_h / 2.0 - pad),
                "left" => (px - text_w / 2.0 - pad - 4.0, top + text_h / 2.0 + pad),
                "right" => (px + text_w / 2.0 + pad + 4.0, top + text_h / 2.0 + pad),
                _ => (px, top + text_h / 2.0 + pad + 2.0),
            };
            draw_line_label(output, theme, &label_cfg, &text, cx, cy, &ink, fs);
        }
        push_hit(
            hits,
            (px - 7.0, top, 14.0, bottom - top),
            "mark_line",
            ml.id.as_deref(),
            ml.kind.as_str(),
            agg.value,
            ml.series.as_deref(),
            &text,
            field_name,
            &[("axis", FieldValue::Text("x".into()))],
        );
    } else {
        let Some(y_map) = y_map.as_ref() else { return };
        let y = y_map.map(agg.value);
        let left = plot.x;
        let right = plot.x + plot.width;
        output.add_command(DrawCmd::Path {
            segments: vec![PathSegment::MoveTo(left, y), PathSegment::LineTo(right, y)],
            fill: None,
            stroke: Some(StrokeStyle::WithWidth {
                color: color.clone(),
                width: stroke_width,
            }),
            dash,
            line_cap: Some("butt".to_string()),
            id: None,
        });
        if ml.start_dot {
            output.add_command(DrawCmd::Circle {
                cx: left,
                cy: y,
                r: 3.0,
                fill: Some(FillStyle::Color(color.clone())),
                stroke: None,
                id: None,
            });
        }
        if ml.end_arrow {
            output.add_command(DrawCmd::Path {
                segments: vec![
                    PathSegment::MoveTo(right, y),
                    PathSegment::LineTo(right - 8.0, y - 4.0),
                    PathSegment::LineTo(right - 8.0, y + 4.0),
                    PathSegment::Close,
                ],
                fill: Some(FillStyle::Color(color.clone())),
                stroke: None,
                dash: None,
                line_cap: None,
                id: None,
            });
        }
        if !text.is_empty() {
            let text_w = text.chars().count() as f64 * fs * 0.6;
            let text_h = fs * 1.2;
            let (cx, cy) = match label_position {
                "start" | "left" => (left + text_w / 2.0 + pad + 4.0, y - text_h / 2.0 - 4.0),
                "right" => (right - text_w / 2.0 - pad - 2.0, y - text_h / 2.0 - 4.0),
                "bottom" => (left + plot.width / 2.0, y + text_h / 2.0 + pad + 4.0),
                "top" => (left + plot.width / 2.0, y - text_h / 2.0 - pad - 4.0),
                _ => (right - text_w / 2.0 - pad - 2.0, y - text_h / 2.0 - 4.0),
            };
            draw_line_label(output, theme, &label_cfg, &text, cx, cy, &ink, fs);
        }
        push_hit(
            hits,
            (left, y - 7.0, right - left, 14.0),
            "mark_line",
            ml.id.as_deref(),
            ml.kind.as_str(),
            agg.value,
            ml.series.as_deref(),
            &text,
            field_name,
            &[("axis", FieldValue::Text("y".into()))],
        );
    }
}

/// 渲染 markPoints 与 markLines（build_scene 在 Annotation 层调用）。
pub fn render_marks<T: Theme>(
    spec: &ChartSpec,
    theme: &T,
    data: &DataTable,
    layout: &LayoutResult,
) -> (RenderOutput, Vec<HitRegion>) {
    let mut output = RenderOutput::new();
    let mut hits: Vec<HitRegion> = Vec::new();
    if spec.mark_points.is_empty() && spec.mark_lines.is_empty() {
        return (output, hits);
    }
    let plot = &layout.plot_area;
    let x_map = build_x_map(spec, data, plot);
    let y_map = build_y_map(spec, data, plot);
    for ml in &spec.mark_lines {
        draw_mark_line(
            spec,
            theme,
            data,
            layout,
            &x_map,
            &y_map,
            ml,
            &mut output,
            &mut hits,
        );
    }
    for mp in &spec.mark_points {
        draw_mark_point(
            spec,
            theme,
            data,
            layout,
            &x_map,
            &y_map,
            mp,
            &mut output,
            &mut hits,
        );
    }
    (output, hits)
}
