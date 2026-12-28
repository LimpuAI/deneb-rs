//! 有状态图表会话 — WIT v6 `resource chart` 的实现核心
//!
//! 会话持有数据/主题/交互态/尺寸/视口/隐藏系列/过渡 from 快照；宿主经
//! resource 方法驱动：update-data / update-spec / resize / set-state /
//! set-theme / render(t) / hit-regions。

use crate::convert::{
    chart_output_to_wit_render_result, hit_region_to_wit_hit_region, layer_to_wit_layer,
    wit_chart_spec_with_table, wit_data_table_to_data_table, ConvertError,
};
use crate::presets::apply_preset;
use crate::wit_types::*;
use deneb_component::scene::build_scene_with_overview;
use deneb_component::theme::{Theme, ThemeRecord, ThemeRecordTheme};
use deneb_component::tooltip_model::{build_axis_tooltip, build_item_tooltip};
use deneb_component::transition::blend_outputs;
use deneb_component::{
    AreaChart, BarChart, BoxPlotChart, CalendarChart, CandlestickChart, ChartOutput, ChordChart,
    ContourChart, Encoding, Field, HeatmapChart, HistogramChart, LineChart, Mark, NetworkChart,
    ParallelChart, PieChart, RadarChart, SankeyChart, ScatterChart, StripChart, TreemapChart,
    WaterfallChart,
};
use deneb_core::{
    ChartAnim, Column, DataTable, DataType, DrawCmd, Easing, FieldValue, InteractionState,
    LayerKind, RenderLayers,
};

/// 单层静态(稳态)渲染分发 — 19 种 mark（不含叠加层编排）
fn render_single_static<T: Theme>(
    spec: &deneb_component::ChartSpec,
    theme: &T,
    data: &DataTable,
) -> Result<ChartOutput, String> {
    match spec.mark {
        Mark::Line => LineChart::render(spec, theme, data).map_err(|e| e.to_string()),
        Mark::Bar => BarChart::render(spec, theme, data).map_err(|e| e.to_string()),
        Mark::Scatter => ScatterChart::render(spec, theme, data).map_err(|e| e.to_string()),
        Mark::Area => AreaChart::render(spec, theme, data).map_err(|e| e.to_string()),
        Mark::Pie => PieChart::render(spec, theme, data).map_err(|e| e.to_string()),
        Mark::Histogram => HistogramChart::render(spec, theme, data).map_err(|e| e.to_string()),
        Mark::BoxPlot => BoxPlotChart::render(spec, theme, data).map_err(|e| e.to_string()),
        Mark::Waterfall => WaterfallChart::render(spec, theme, data).map_err(|e| e.to_string()),
        Mark::Candlestick => CandlestickChart::render(spec, theme, data).map_err(|e| e.to_string()),
        Mark::Radar => RadarChart::render(spec, theme, data).map_err(|e| e.to_string()),
        Mark::Heatmap => HeatmapChart::render(spec, theme, data).map_err(|e| e.to_string()),
        Mark::Strip => StripChart::render(spec, theme, data).map_err(|e| e.to_string()),
        Mark::Sankey => SankeyChart::render(spec, theme, data).map_err(|e| e.to_string()),
        Mark::Chord => ChordChart::render(spec, theme, data).map_err(|e| e.to_string()),
        Mark::Contour => ContourChart::render(spec, theme, data).map_err(|e| e.to_string()),
        Mark::Treemap => TreemapChart::render(spec, theme, data).map_err(|e| e.to_string()),
        Mark::Calendar => CalendarChart::render(spec, theme, data).map_err(|e| e.to_string()),
        Mark::Parallel => ParallelChart::render(spec, theme, data).map_err(|e| e.to_string()),
        Mark::Network => NetworkChart::render(spec, theme, data).map_err(|e| e.to_string()),
    }
}

/// 单层动画渲染分发（Bar 内联，其余走 mark_anim 后处理）
fn render_single_anim<T: Theme>(
    spec: &deneb_component::ChartSpec,
    theme: &T,
    data: &DataTable,
    anim: &ChartAnim,
) -> Result<ChartOutput, String> {
    match spec.mark {
        Mark::Bar => BarChart::render_with_anim(spec, theme, data, anim).map_err(|e| e.to_string()),
        ref mark => {
            let mut output = render_single_static(spec, theme, data)?;
            if let Some(layer) = output.layers.get_layer_mut(LayerKind::Data) {
                let cmds = &mut layer.commands.semantic;
                deneb_component::chart::mark_anim::apply_enter_for(mark, cmds, anim.enter_t, anim);
                deneb_component::chart::mark_anim::apply_state_for(
                    mark,
                    cmds,
                    &anim.state,
                    anim.state_t,
                    anim,
                );
            }
            Ok(output)
        }
    }
}

/// 静态(稳态)渲染分发 — 含复合叠加层编排
pub fn render_mark_static<T: Theme>(
    spec: &deneb_component::ChartSpec,
    theme: &T,
    data: &DataTable,
) -> Result<ChartOutput, String> {
    render_mark_static_hidden(spec, theme, data, &[])
}

/// 静态渲染（带图层可见性过滤：hidden_layers 匹配 layer.key / display_name）
fn render_mark_static_hidden<T: Theme>(
    spec: &deneb_component::ChartSpec,
    theme: &T,
    data: &DataTable,
    hidden_layers: &[String],
) -> Result<ChartOutput, String> {
    if spec.layers.is_empty() {
        render_single_static(spec, theme, data)
    } else {
        render_composite(spec, theme, data, None, hidden_layers)
    }
}

/// 动画渲染分发 — 含复合叠加层编排
fn render_mark_anim<T: Theme>(
    spec: &deneb_component::ChartSpec,
    theme: &T,
    data: &DataTable,
    anim: &ChartAnim,
    hidden_layers: &[String],
) -> Result<ChartOutput, String> {
    if spec.layers.is_empty() {
        render_single_anim(spec, theme, data, anim)
    } else {
        render_composite(spec, theme, data, Some(anim), hidden_layers)
    }
}

fn layer_hidden(layer: &deneb_component::OverlayLayer, hidden_layers: &[String]) -> bool {
    hidden_layers
        .iter()
        .any(|h| h == &layer.key || h == layer.display_name())
}

/// 复合图单基系列（≤1 个 color 标签）的图例键；无 color 编码时用内部键。
fn base_series_key(spec: &deneb_component::ChartSpec, data: &DataTable) -> Option<String> {
    if spec.layers.is_empty() {
        return None;
    }
    let mut labels: Vec<String> = Vec::new();
    if let Some(col) = spec
        .encoding
        .color
        .as_ref()
        .and_then(|f| data.get_column(&f.name))
    {
        for v in &col.values {
            if let Some(t) = v.as_text() {
                if !labels.iter().any(|l| l == t) {
                    labels.push(t.to_string());
                }
            }
        }
    }
    if labels.len() > 1 {
        return None;
    }
    Some(
        labels
            .into_iter()
            .next()
            .unwrap_or_else(|| "__base__".into()),
    )
}

fn base_layer_hidden(
    spec: &deneb_component::ChartSpec,
    data: &DataTable,
    hidden_layers: &[String],
) -> bool {
    base_series_key(spec, data).is_some_and(|key| hidden_layers.iter().any(|h| h == &key))
}

fn field_from_table(name: &str, data: &DataTable) -> Field {
    let dt = data
        .get_column(name)
        .map(|c| c.data_type)
        .unwrap_or(DataType::Quantitative);
    match dt {
        DataType::Nominal | DataType::Ordinal => Field::nominal(name),
        DataType::Temporal => Field::temporal(name),
        _ => Field::quantitative(name),
    }
}

fn column_value_text(v: &FieldValue) -> String {
    match v {
        FieldValue::Numeric(n) => format!("{n}"),
        FieldValue::Text(s) => s.clone(),
        FieldValue::Timestamp(t) => format!("{t}"),
        FieldValue::Bool(b) => b.to_string(),
        FieldValue::Null => String::new(),
    }
}

fn mark_includes_zero(mark: &Mark) -> bool {
    matches!(
        mark,
        Mark::Bar | Mark::Area | Mark::Histogram | Mark::Waterfall
    )
}

/// 单层 y 值域（Bar + color 缺省堆叠时按类目累加包络）
fn layer_y_extent(
    spec: &deneb_component::ChartSpec,
    mark: &Mark,
    y_field: Option<&str>,
    high_field: Option<&str>,
    color_field: Option<&str>,
    data: &DataTable,
) -> Option<(f64, f64)> {
    let y_name = y_field.or_else(|| spec.encoding.y.as_ref().map(|f| f.name.as_str()))?;
    let y_col = data.get_column(y_name)?;
    let color_col = color_field.and_then(|cf| data.get_column(cf));
    let stack = *mark == Mark::Bar
        && color_col.is_some()
        && !matches!(spec.bar_mode, Some(deneb_component::BarMode::Group));
    let (mut lo, mut hi) = if stack {
        let x_name = spec.encoding.x.as_ref().map(|f| f.name.clone());
        let x_col = x_name.as_deref().and_then(|xn| data.get_column(xn));
        let mut pos: std::collections::HashMap<String, f64> = std::collections::HashMap::new();
        let mut neg: std::collections::HashMap<String, f64> = std::collections::HashMap::new();
        for row in 0..data.row_count() {
            let Some(v) = y_col.get(row).and_then(FieldValue::as_numeric) else {
                continue;
            };
            let key = x_col
                .and_then(|c| c.get(row))
                .map(column_value_text)
                .unwrap_or_default();
            if v >= 0.0 {
                *pos.entry(key).or_insert(0.0) += v;
            } else {
                *neg.entry(key).or_insert(0.0) += v;
            }
        }
        let hi = pos.values().fold(0.0f64, |a, &b| a.max(b));
        let lo = neg.values().fold(0.0f64, |a, &b| a.min(b));
        (lo, hi)
    } else {
        let mut lo = f64::INFINITY;
        let mut hi = f64::NEG_INFINITY;
        for v in &y_col.values {
            if let Some(n) = v.as_numeric() {
                if n.is_finite() {
                    lo = lo.min(n);
                    hi = hi.max(n);
                }
            }
        }
        if !lo.is_finite() || !hi.is_finite() {
            return None;
        }
        (lo, hi)
    };
    if let Some(high_name) = high_field {
        if let Some(high_col) = data.get_column(high_name) {
            for v in &high_col.values {
                if let Some(n) = v.as_numeric().filter(|n| n.is_finite()) {
                    lo = lo.min(n);
                    hi = hi.max(n);
                }
            }
        }
    }
    if mark_includes_zero(mark) {
        lo = lo.min(0.0);
        hi = hi.max(0.0);
    }
    Some((lo, hi))
}

/// 共享左轴值域（主层 + 非右轴叠加层并集；无左轴叠加层返回 None）
fn shared_left_domain(spec: &deneb_component::ChartSpec, data: &DataTable) -> Option<(f64, f64)> {
    if !spec.layers.iter().any(|l| !l.is_right_axis()) {
        return None;
    }
    let base_color = spec.encoding.color.as_ref().map(|f| f.name.as_str());
    let mut extents: Vec<(f64, f64)> = Vec::new();
    if spec.mark == Mark::Candlestick {
        // K 线主层无 encoding.y：值域取 OHLC 四通道并集，供均线等叠加层共用。
        let mut lo = f64::INFINITY;
        let mut hi = f64::NEG_INFINITY;
        for field in [
            spec.encoding.open.as_ref(),
            spec.encoding.high.as_ref(),
            spec.encoding.low.as_ref(),
            spec.encoding.close.as_ref(),
        ]
        .into_iter()
        .flatten()
        {
            if let Some(col) = data.get_column(&field.name) {
                for v in &col.values {
                    if let Some(n) = v.as_numeric().filter(|n| n.is_finite()) {
                        lo = lo.min(n);
                        hi = hi.max(n);
                    }
                }
            }
        }
        if lo.is_finite() && hi.is_finite() {
            extents.push((lo, hi));
        }
    } else if let Some(ext) = layer_y_extent(spec, &spec.mark, None, None, base_color, data) {
        extents.push(ext);
    }
    for layer in &spec.layers {
        if layer.is_right_axis() {
            continue;
        }
        if let Some(ext) = layer_y_extent(
            spec,
            &layer.mark,
            layer.y_field.as_deref(),
            layer.y_field_to.as_deref(),
            layer.color_field.as_deref(),
            data,
        ) {
            extents.push(ext);
        }
    }
    if extents.is_empty() {
        return None;
    }
    let lo = extents.iter().map(|e| e.0).fold(f64::INFINITY, f64::min);
    let hi = extents
        .iter()
        .map(|e| e.1)
        .fold(f64::NEG_INFINITY, f64::max);
    let y_style = spec.axis_config.as_ref().and_then(|c| c.y.as_ref());
    let hi = if spec.mark == Mark::Candlestick {
        deneb_component::layout::apply_y_domain_policy_range(y_style, lo, hi)
    } else {
        deneb_component::layout::apply_y_domain_policy(y_style, hi)
    };
    Some((lo, hi))
}

/// 由主 spec + 图层声明构造单层渲染用 spec（提取 Data/Annotation，不递归）
fn build_overlay_spec(
    base: &deneb_component::ChartSpec,
    layer: &deneb_component::OverlayLayer,
    data: &DataTable,
) -> deneb_component::ChartSpec {
    let mut s = base.clone();
    s.mark = layer.mark.clone();
    s.layers = base.layers.clone();
    if matches!(base.mark, Mark::Bar | Mark::Candlestick) {
        if let Some(x_field) = &base.encoding.x {
            if x_field.data_type == DataType::Temporal {
                s.encoding.x = Some(Field::nominal(&x_field.name));
            }
        }
    }
    let y_name = layer
        .y_field
        .clone()
        .or_else(|| base.encoding.y.as_ref().map(|f| f.name.clone()));
    if let Some(name) = y_name {
        s.encoding.y = Some(field_from_table(&name, data));
    }
    s.encoding.color = layer
        .color_field
        .as_ref()
        .map(|name| field_from_table(name, data));
    s.series_style = layer.series_style.clone();
    s.value_labels = layer.value_labels.clone();
    s.interpolate = layer.interpolate.or(base.interpolate);
    s.label_rules = layer.label_rules.clone();
    s.reference_lines.clear();
    s.title = None;
    let mut axis_cfg = base.axis_config.clone().unwrap_or_default();
    if let Some(axis) = &layer.axis {
        axis_cfg.y = Some(axis.clone());
    }
    s.axis_config = Some(axis_cfg);
    s.y_domain_override = None;
    s.preset = None;
    s.transition = None;
    s.zoom = None;
    s.tooltip = None;
    s.legend = Some(false);
    s
}

fn max_layers_command_id(layers: &RenderLayers) -> Option<u32> {
    layers
        .all()
        .iter()
        .flat_map(|l| l.commands.semantic.iter())
        .filter_map(DrawCmd::max_id)
        .max()
}

fn overlay_legend_entries<T: Theme>(
    spec: &deneb_component::ChartSpec,
    theme: &T,
    data: &DataTable,
    hidden_layers: &[String],
) -> Vec<(String, String, bool)> {
    let mut labels: Vec<String> = Vec::new();
    if let Some(color_col) = spec
        .encoding
        .color
        .as_ref()
        .and_then(|f| data.get_column(&f.name))
    {
        for v in &color_col.values {
            if let Some(t) = v.as_text() {
                if !labels.iter().any(|l| l == t) {
                    labels.push(t.to_string());
                }
            }
        }
    }
    if labels.is_empty() {
        let fallback = spec
            .encoding
            .y
            .as_ref()
            .map(|f| f.title.clone().unwrap_or_else(|| f.name.clone()))
            .unwrap_or_default();
        labels.push(fallback);
    }
    let total = labels.len() + spec.layers.len();
    let palette = theme.palette(total.max(1));
    let base_hidden = base_layer_hidden(spec, data, hidden_layers);
    let mut entries = Vec::new();
    for (i, label) in labels.iter().enumerate() {
        let color = spec
            .series_style_for(Some(label))
            .and_then(|s| s.color.clone())
            .or_else(|| palette.get(i).cloned())
            .unwrap_or_else(|| "#888888".into());
        entries.push((label.clone(), color, base_hidden && labels.len() == 1));
    }
    for (i, layer) in spec.layers.iter().enumerate() {
        let name = layer.display_name().to_string();
        let color = layer
            .series_style
            .iter()
            .find_map(|s| {
                (s.field_value == "*" || s.field_value == layer.key || s.field_value == name)
                    .then(|| s.color.clone())
                    .flatten()
            })
            .or_else(|| layer.series_style.iter().find_map(|s| s.color.clone()))
            .or_else(|| palette.get(labels.len() + i).cloned())
            .unwrap_or_else(|| "#888888".into());
        entries.push((name, color, layer_hidden(layer, hidden_layers)));
    }
    entries
}

fn render_composite<T: Theme>(
    spec: &deneb_component::ChartSpec,
    theme: &T,
    data: &DataTable,
    anim: Option<&ChartAnim>,
    hidden_layers: &[String],
) -> Result<ChartOutput, String> {
    let shared_domain = shared_left_domain(spec, data);
    let mut base_spec = spec.clone();
    if let Some(domain) = shared_domain {
        base_spec.y_domain_override = Some(domain);
    }
    let mut out = match anim {
        Some(a) => render_single_anim(&base_spec, theme, data, a)?,
        None => render_single_static(&base_spec, theme, data)?,
    };
    if base_layer_hidden(spec, data, hidden_layers) {
        if let Some(layer) = out.layers.get_layer_mut(LayerKind::Data) {
            layer.commands.clear();
        }
        if let Some(layer) = out.layers.get_layer_mut(LayerKind::Annotation) {
            layer.commands.clear();
        }
        out.hit_regions.clear();
    }

    for layer in &spec.layers {
        if layer_hidden(layer, hidden_layers) {
            continue;
        }
        if layer.band || layer.error_bar {
            let domain = if layer.is_right_axis() {
                None
            } else {
                shared_domain
            };
            let layer_out = if layer.band {
                deneb_component::chart::overlay::render_band(spec, layer, theme, data, domain)
            } else {
                deneb_component::chart::overlay::render_error_bar(spec, layer, theme, data, domain)
            }
            .map_err(|e| e.to_string())?;
            let max_id = max_layers_command_id(&out.layers);
            let delta = max_id.map(|m| m.saturating_add(1)).unwrap_or(0);
            if let Some(src) = layer_out.layers.get_layer(LayerKind::Data) {
                let cmds: Vec<DrawCmd> = src
                    .commands
                    .semantic
                    .iter()
                    .map(|cmd| {
                        let mut c = cmd.clone();
                        c.offset_id(delta);
                        c
                    })
                    .collect();
                if let Some(dst) = out.layers.get_layer_mut(LayerKind::Data) {
                    for cmd in cmds {
                        dst.commands.add_command(cmd);
                    }
                    dst.mark_dirty();
                }
            }
            out.hit_regions.extend(layer_out.hit_regions);
            continue;
        }
        let mut overlay_spec = build_overlay_spec(spec, layer, data);
        if !layer.is_right_axis() {
            if let Some(domain) = shared_domain {
                overlay_spec.y_domain_override = Some(domain);
            }
        }
        let overlay_out = match anim {
            Some(a) => render_single_anim(&overlay_spec, theme, data, a)?,
            None => render_single_static(&overlay_spec, theme, data)?,
        };
        let max_id = max_layers_command_id(&out.layers);
        let delta = max_id.map(|m| m.saturating_add(1)).unwrap_or(0);
        if let Some(src) = overlay_out.layers.get_layer(LayerKind::Data) {
            let cmds: Vec<DrawCmd> = src
                .commands
                .semantic
                .iter()
                .map(|cmd| {
                    let mut c = cmd.clone();
                    c.offset_id(delta);
                    c
                })
                .collect();
            if let Some(dst) = out.layers.get_layer_mut(LayerKind::Data) {
                for cmd in cmds {
                    dst.commands.add_command(cmd);
                }
                dst.mark_dirty();
            }
        }
        if layer.value_labels.is_some() {
            if let Some(src) = overlay_out.layers.get_layer(LayerKind::Annotation) {
                let cmds = src.commands.semantic.clone();
                if let Some(dst) = out.layers.get_layer_mut(LayerKind::Annotation) {
                    for cmd in cmds {
                        dst.commands.add_command(cmd);
                    }
                    dst.mark_dirty();
                }
            }
        }
        out.hit_regions.extend(overlay_out.hit_regions);
    }

    if deneb_component::scene::right_axis_visible(spec) {
        for layer in spec
            .layers
            .iter()
            .filter(|l| l.is_right_axis() && !layer_hidden(l, hidden_layers))
        {
            let mut axis_spec = build_overlay_spec(spec, layer, data);
            let mut cfg = axis_spec.axis_config.clone().unwrap_or_default();
            cfg.x = Some(deneb_component::AxisStyle {
                show: Some(false),
                ..Default::default()
            });
            axis_spec.axis_config = Some(cfg);
            let layout0 = deneb_component::layout::compute_layout(&axis_spec, theme, data);
            let right_gap =
                (axis_spec.width - (layout0.plot_area.x + layout0.plot_area.width)).max(0.0);
            let mut m = deneb_component::layout::effective_margin(&axis_spec, theme);
            m.right = right_gap.max(m.right);
            axis_spec.margin = Some(m);
            let layout = deneb_component::layout::compute_layout(&axis_spec, theme, data);
            let axis_cmds = deneb_component::chart::shared::render_axes(
                &axis_spec,
                theme,
                &layout,
                &layout.plot_area,
                true,
            );
            if let Some(dst) = out.layers.get_layer_mut(LayerKind::Axis) {
                for cmd in axis_cmds.semantic {
                    dst.commands.add_command(cmd);
                }
                dst.mark_dirty();
            }
        }
    }

    if spec.legend != Some(false) {
        let entries = overlay_legend_entries(spec, theme, data, hidden_layers);
        if spec.legend == Some(true) || entries.len() >= 2 {
            let layout = deneb_component::layout::compute_layout(spec, theme, data);
            let legend_out = deneb_component::chart::shared::render_legend_entries(
                spec,
                theme,
                &entries,
                &layout.plot_area,
            );
            out.layers.update_layer(LayerKind::Legend, legend_out);
        }
    }

    Ok(out)
}

fn validate_layers(spec: &deneb_component::ChartSpec, data: &DataTable) -> Result<(), String> {
    let mut right_axes = 0;
    let mut keys: Vec<&str> = Vec::new();
    for layer in &spec.layers {
        if layer.key.trim().is_empty() {
            return Err("layer key must not be empty".into());
        }
        if keys.iter().any(|k| *k == layer.key.as_str()) {
            return Err(format!("duplicate layer key `{}`", layer.key));
        }
        keys.push(&layer.key);
        if layer.is_right_axis() {
            right_axes += 1;
            if right_axes > 1 {
                return Err("at most one right-axis overlay layer is supported".into());
            }
        }
        if !data.columns.is_empty() {
            if let Some(y) = layer.y_field.as_deref().filter(|s| !s.is_empty()) {
                if data.get_column(y).is_none() {
                    return Err(format!(
                        "layer `{}` y field `{y}` not found in data columns",
                        layer.key
                    ));
                }
            }
            if let Some(y2) = layer.y_field_to.as_deref().filter(|s| !s.is_empty()) {
                if data.get_column(y2).is_none() {
                    return Err(format!(
                        "layer `{}` y-field-to `{y2}` not found in data columns",
                        layer.key
                    ));
                }
            }
            if (layer.band || layer.error_bar) && layer.y_field_to.is_none() {
                return Err(format!(
                    "layer `{}` mark band/errorbar requires y-field-to",
                    layer.key
                ));
            }
            if let Some(cf) = layer.color_field.as_deref().filter(|s| !s.is_empty()) {
                if data.get_column(cf).is_none() {
                    return Err(format!(
                        "layer `{}` color field `{cf}` not found in data columns",
                        layer.key
                    ));
                }
            }
        }
    }
    Ok(())
}

fn transition_enabled_of(spec: &deneb_component::ChartSpec) -> bool {
    spec.transition
        .as_ref()
        .map(|t| t.kind != deneb_component::TransitionKind::None)
        .unwrap_or(false)
}

fn validate_key_field(spec: &deneb_component::ChartSpec, table: &DataTable) -> Result<(), String> {
    let Some(kf) = spec.key_field.as_deref().filter(|s| !s.is_empty()) else {
        return Ok(());
    };
    if table.columns.is_empty() {
        return Ok(());
    }
    let col = table
        .get_column(kf)
        .ok_or_else(|| format!("key field `{kf}` not found in data columns"))?;
    if transition_enabled_of(spec) {
        let mut seen: Vec<String> = Vec::new();
        for v in &col.values {
            let key = field_to_key(v);
            if seen.iter().any(|k| k == &key) {
                return Err(format!("duplicate datum key `{key}` in key field `{kf}`"));
            }
            seen.push(key);
        }
    }
    Ok(())
}

/// 按给定 spec 渲染静态/动画数据层（过渡快照用）
fn render_mark_product_anim(
    spec: &deneb_component::ChartSpec,
    theme: &ThemeRecordTheme,
    data: &DataTable,
    anim: &ChartAnim,
    hidden_layers: &[String],
) -> Result<ChartOutput, String> {
    render_mark_anim(spec, theme, data, anim, hidden_layers)
}

/// WIT theme record → 内部 ThemeRecord
pub fn wit_theme_to_record(theme: WitTheme) -> ThemeRecord {
    ThemeRecord {
        palette: theme.palette,
        background: theme.background,
        foreground: theme.foreground,
        grid: theme.grid,
        axis: theme.axis,
        title_color: theme.title_color,
        focus_color: theme.focus_color,
        hover_color: theme.hover_color,
        font_family: theme.font_family,
        base_font_size: theme.base_font_size,
        title_font_size: theme.title_font_size,
        label_font_size: theme.label_font_size,
        tick_font_size: theme.tick_font_size,
        margin: theme.margin,
        grid_dash: theme.grid_dash,
    }
}

#[derive(Clone, Copy, Debug)]
struct AnimConfig {
    enter_duration_ms: f64,
    stagger_ms: f64,
    easing: Easing,
    disable: bool,
}

impl Default for AnimConfig {
    fn default() -> Self {
        Self {
            enter_duration_ms: 500.0,
            stagger_ms: 24.0,
            easing: Easing::CubicOut,
            disable: false,
        }
    }
}

impl AnimConfig {
    fn from_wit(cfg: &Option<WitAnimationConfig>) -> Self {
        match cfg {
            None => Self::default(),
            Some(c) => Self {
                enter_duration_ms: c.enter_duration_ms.map(|v| v as f64).unwrap_or(500.0),
                stagger_ms: c.stagger_ms.unwrap_or(24.0),
                easing: Easing::from_str_opt(c.easing.as_deref().unwrap_or("cubic-out")),
                disable: c.disable,
            },
        }
    }
}

#[derive(Clone)]
struct TransitionFrom {
    output: ChartOutput,
    data: DataTable,
}

/// 图表会话（WIT resource chart 的实现体）
fn data_zoom_initial_viewport(spec: &deneb_component::ChartSpec) -> Option<WitViewport> {
    let mut vp = WitViewport {
        x_min: 0.0,
        x_max: 1.0,
        y_min: 0.0,
        y_max: 1.0,
    };
    let mut changed = false;
    for dz in &spec.data_zoom {
        match dz.axis {
            deneb_component::DataZoomAxis::X => {
                vp.x_min = dz.start.clamp(0.0, 1.0);
                vp.x_max = dz.end.clamp(vp.x_min, 1.0);
                changed = true;
            }
            deneb_component::DataZoomAxis::Y => {
                vp.y_min = dz.start.clamp(0.0, 1.0);
                vp.y_max = dz.end.clamp(vp.y_min, 1.0);
                changed = true;
            }
        }
    }
    let full = vp.x_min <= 0.0 && vp.x_max >= 1.0 && vp.y_min <= 0.0 && vp.y_max >= 1.0;
    (changed && !full).then_some(vp)
}

pub struct ChartSession {
    wit_spec: WitChartSpec,
    spec: deneb_component::ChartSpec,
    theme: ThemeRecordTheme,
    table: DataTable,
    anim_cfg: AnimConfig,

    enter_done: bool,
    transition_active: bool,
    interaction: InteractionState,
    dim_baseline: f64,
    viewport: Option<WitViewport>,
    hidden_series: Vec<String>,
    focused_series: Option<String>,

    transition_from: Option<TransitionFrom>,
    pending_data_merge: bool,
    last_output: Option<ChartOutput>,
    part_regions: Vec<WitPartRegion>,

    steady_layers: Option<RenderLayers>,
    hit_regions: Vec<WitHitRegion>,
    cached: Option<(f64, WitRenderResult)>,
    last_result: Option<WitRenderResult>,
}

impl ChartSession {
    /// 创建会话（constructor）
    pub fn new(mut wit_spec: WitChartSpec, theme: Option<WitTheme>) -> Result<Self, String> {
        apply_preset(&mut wit_spec)?;
        let anim_cfg = AnimConfig::from_wit(&wit_spec.animation);
        let record = theme.map(wit_theme_to_record).unwrap_or_default();
        let mut session = Self {
            wit_spec,
            spec: deneb_component::ChartSpec::builder()
                .mark(Mark::Bar)
                .encoding(
                    Encoding::new()
                        .x(Field::quantitative("x"))
                        .y(Field::quantitative("y")),
                )
                .width(1.0)
                .height(1.0)
                .build()
                .map_err(|e| e.to_string())?,
            theme: ThemeRecordTheme::new(record),
            table: DataTable::new(),
            anim_cfg,
            enter_done: false,
            transition_active: false,
            interaction: InteractionState::default(),
            dim_baseline: 1.0,
            viewport: None,
            hidden_series: Vec::new(),
            focused_series: None,
            transition_from: None,
            pending_data_merge: false,
            last_output: None,
            part_regions: Vec::new(),
            steady_layers: None,
            hit_regions: Vec::new(),
            cached: None,
            last_result: None,
        };
        session.rebuild_spec()?;
        session.apply_spec_state();
        Ok(session)
    }

    fn apply_spec_state(&mut self) {
        self.interaction.hovered = self.spec.hovered;
        self.interaction.selected = self.spec.selected.clone();
        self.viewport = self
            .spec
            .viewport
            .map(|v| WitViewport {
                x_min: v.x_min,
                x_max: v.x_max,
                y_min: v.y_min,
                y_max: v.y_max,
            })
            .or_else(|| data_zoom_initial_viewport(&self.spec));
        self.hidden_series = self.spec.hidden_series.clone();
        self.focused_series = self.spec.focused_series.clone();
    }

    fn current_viewport_spec(&self) -> Option<deneb_component::SpecViewport> {
        self.viewport
            .as_ref()
            .map(|v| deneb_component::SpecViewport {
                x_min: v.x_min,
                x_max: v.x_max,
                y_min: v.y_min,
                y_max: v.y_max,
            })
    }

    fn rebuild_spec(&mut self) -> Result<(), String> {
        self.spec =
            wit_chart_spec_with_table(&self.wit_spec, &self.table).map_err(|e| e.to_string())?;
        validate_layers(&self.spec, &self.table)?;
        Ok(())
    }

    /// 更新数据（预解析表）— 配置 transition.update/morph 时启动过渡；否则旧 enter/live 语义。
    pub fn set_table(&mut self, table: DataTable) -> Result<(), String> {
        let new_spec =
            wit_chart_spec_with_table(&self.wit_spec, &table).map_err(|e| e.to_string())?;
        deneb_component::tooltip_model::validate_tooltip_config(&new_spec, &table)?;
        validate_key_field(&new_spec, &table)?;
        validate_layers(&new_spec, &table)?;
        if table == self.table {
            return Ok(());
        }
        let use_transition = transition_enabled_of(&new_spec);
        let merge_pending =
            use_transition && self.pending_data_merge && self.transition_from.is_some();
        let old_output = if use_transition && !merge_pending {
            Some(self.snapshot_current_output())
        } else {
            None
        };
        let old_data = if use_transition && !merge_pending {
            Some(self.effective_table())
        } else {
            None
        };
        self.table = table;
        self.spec = new_spec;
        self.anim_cfg = AnimConfig::from_wit(&self.wit_spec.animation);
        self.pending_data_merge = false;
        self.invalidate_all();
        if merge_pending {
            self.enter_done = true;
        } else if let (Some(output), Some(data)) = (old_output, old_data) {
            self.transition_from = Some(TransitionFrom { output, data });
            self.enter_done = true;
        } else if !self.spec.live {
            self.transition_from = None;
            self.enter_done = false;
            self.interaction = InteractionState::default();
            self.dim_baseline = 1.0;
        } else {
            self.transition_from = None;
        }
        Ok(())
    }

    /// v6：原地更新 spec（保留数据/视口/隐藏系列；transition 配置触发换图过渡）
    pub fn update_spec(&mut self, mut wit_spec: WitChartSpec) -> Result<(), String> {
        apply_preset(&mut wit_spec)?;
        let new_spec =
            wit_chart_spec_with_table(&wit_spec, &self.table).map_err(|e| e.to_string())?;
        deneb_component::tooltip_model::validate_tooltip_config(&new_spec, &self.table)?;
        validate_key_field(&new_spec, &self.table)?;
        validate_layers(&new_spec, &self.table)?;
        if self.spec.structural_eq(&new_spec) {
            self.wit_spec = wit_spec;
            self.spec = new_spec;
            self.anim_cfg = AnimConfig::from_wit(&self.wit_spec.animation);
            self.invalidate_all();
            self.apply_spec_state();
            return Ok(());
        }
        let use_transition = transition_enabled_of(&new_spec);
        let old_output = if use_transition {
            Some(self.snapshot_current_output())
        } else {
            None
        };
        let old_data = if use_transition {
            Some(self.effective_table())
        } else {
            None
        };
        self.wit_spec = wit_spec;
        self.spec = new_spec;
        self.anim_cfg = AnimConfig::from_wit(&self.wit_spec.animation);
        self.invalidate_all();
        if let (Some(output), Some(data)) = (old_output, old_data) {
            self.transition_from = Some(TransitionFrom { output, data });
            self.enter_done = true;
            self.pending_data_merge = true;
        } else {
            self.transition_from = None;
            self.pending_data_merge = false;
            self.enter_done = false;
            self.interaction = InteractionState::default();
            self.dim_baseline = 1.0;
        }
        self.apply_spec_state();
        Ok(())
    }

    pub fn update_data(&mut self, data: &[u8], format: &str) -> Result<(), String> {
        let wit_table = crate::lib_mode::parse_data(data, format)?;
        let table =
            wit_data_table_to_data_table(wit_table).map_err(|e: ConvertError| e.to_string())?;
        self.set_table(table)
    }

    pub fn resize(&mut self, width: f64, height: f64) {
        if self.wit_spec.width == width && self.wit_spec.height == height {
            return;
        }
        self.wit_spec.width = width;
        self.wit_spec.height = height;
        if self.rebuild_spec().is_err() {
            return;
        }
        self.steady_layers = None;
        self.cached = None;
        self.last_output = None;
        self.refresh_hit_regions();
    }

    pub fn set_state(&mut self, state: WitInteractionState) {
        let selected: Vec<usize> = state.selected.iter().map(|&i| i as usize).collect();
        let hovered = state.hovered.map(|h| h as usize);
        let selected_changed = self.interaction.selected != selected;
        let view_changed = self.viewport != state.viewport
            || self.hidden_series != state.hidden_series
            || self.focused_series != state.focused_series;
        self.interaction.hovered = hovered;
        self.interaction.selected = selected;
        self.viewport = state.viewport;
        self.hidden_series = state.hidden_series;
        self.focused_series = state.focused_series;
        self.spec.hidden_series = self.hidden_series.clone();
        self.spec.focused_series = self.focused_series.clone();
        if selected_changed {
            self.transition_active = true;
        }
        if view_changed {
            self.steady_layers = None;
            self.cached = None;
            self.last_output = None;
            self.refresh_hit_regions();
        }
        self.cached = None;
    }

    pub fn set_theme(&mut self, theme: WitTheme) {
        self.theme = ThemeRecordTheme::new(wit_theme_to_record(theme));
        self.steady_layers = None;
        self.cached = None;
        self.last_output = None;
        self.refresh_hit_regions();
    }

    /// 渲染（t 语义由会话阶段决定：过渡优先，否则 enter / 状态过渡 / 稳态）
    pub fn render(&mut self, t: f64) -> Result<WitRenderResult, String> {
        let mut tt = t.clamp(0.0, 1.0);
        if self.anim_cfg.disable {
            tt = 1.0;
        }
        if self.transition_from.is_some() {
            return self.render_transition(tt);
        }
        if let Some((ct, ref result)) = self.cached {
            if (ct - tt).abs() < f64::EPSILON && !self.transition_active && self.enter_done {
                let mut result = result.clone();
                self.apply_dirty_diff(&mut result);
                return Ok(result);
            }
        }
        let mut result = if !self.enter_done {
            self.render_enter(tt)?
        } else {
            self.render_interaction(tt)?
        };
        self.apply_dirty_diff(&mut result);
        self.cached = Some((tt, result.clone()));
        self.last_result = Some(result.clone());
        Ok(result)
    }

    fn render_transition(&mut self, tt: f64) -> Result<WitRenderResult, String> {
        self.pending_data_merge = false;
        let from = self
            .transition_from
            .clone()
            .ok_or_else(|| "transition snapshot missing".to_string())?;
        let table = self.effective_table();
        let (to_output, parts) = self.render_steady_output_with_table(&table)?;
        let stagger = self
            .spec
            .transition
            .as_ref()
            .map(|tr| {
                let dur = tr.duration_ms.unwrap_or(match tr.kind {
                    deneb_component::TransitionKind::Morph => 600,
                    _ => 300,
                }) as f64;
                (tr.stagger_ms.unwrap_or(0.0) / dur.max(1.0)).clamp(0.0, 0.5)
            })
            .unwrap_or(0.0);
        let blended = blend_outputs(
            &self.spec,
            &from.data,
            &from.output,
            &table,
            &to_output,
            tt,
            stagger,
        );
        let regions = self.build_enriched_hit_regions(&to_output, &table);
        self.hit_regions = regions;
        self.part_regions = parts.clone();

        let finalize = tt >= 1.0;
        if finalize {
            self.transition_from = None;
            self.enter_done = true;
            self.transition_active = false;
            self.steady_layers = Some(to_output.layers.clone());
            self.last_output = Some(to_output);
        } else {
            self.last_output = Some(blended.clone());
        }
        let mut result =
            chart_output_to_wit_render_result(blended, self.theme.default_stroke_width());
        result.part_regions = parts;
        self.attach_peak_emphasis(&mut result);
        self.apply_dirty_diff(&mut result);
        self.cached = Some((tt, result.clone()));
        self.last_result = Some(result.clone());
        Ok(result)
    }

    fn apply_dirty_diff(&self, result: &mut WitRenderResult) {
        if let Some(last) = &self.last_result {
            for layer in &mut result.layers {
                let prev = last.layers.iter().find(|l| l.kind == layer.kind);
                layer.dirty = match prev {
                    Some(p) => p.commands != layer.commands,
                    None => true,
                };
            }
        }
    }

    fn render_enter(&mut self, t: f64) -> Result<WitRenderResult, String> {
        let mut anim = self.make_anim();
        anim.enter_t = t;
        anim.state_t = 1.0;
        anim.dim_from = if anim.state.has_selection() {
            anim.dim_alpha
        } else {
            1.0
        };
        let table = self.effective_table();
        let raw = render_mark_anim(&self.spec, &self.theme, &table, &anim, &self.hidden_series)?;
        let scene = self.build_scene(&self.spec, &table, raw);
        let mut output = scene.output;
        let parts: Vec<WitPartRegion> = scene
            .part_regions
            .iter()
            .map(|r| WitPartRegion {
                kind: r.kind.clone(),
                id: r.id.clone(),
                x: r.x,
                y: r.y,
                w: r.w,
                h: r.h,
            })
            .collect();
        self.part_regions = parts;

        if t < 1.0 {
            let fade = anim.static_fade(t);
            for kind in [LayerKind::Grid, LayerKind::Axis] {
                if let Some(layer) = output.layers.get_layer_mut(kind) {
                    layer.commands.apply_alpha_to_all(fade);
                }
            }
            let slide = (1.0 - anim.title_slide(t)) * ChartAnim::TITLE_SLIDE_PX;
            if let Some(layer) = output.layers.get_layer_mut(LayerKind::Title) {
                for cmd in &mut layer.commands.semantic {
                    if let DrawCmd::Text { y, .. } = cmd {
                        *y += slide;
                    }
                }
                layer.commands.apply_alpha_to_all(anim.title_fade(t));
            }
        }

        if self.hit_regions.is_empty() || t >= 1.0 {
            self.hit_regions = self.build_enriched_hit_regions(&output, &table);
        }
        if t >= 1.0 {
            self.enter_done = true;
            self.transition_active = false;
            self.dim_baseline = if self.interaction.has_selection() {
                0.32
            } else {
                1.0
            };
            self.steady_layers = Some(output.layers.clone());
            self.last_output = Some(output.clone());
        }
        let mut result =
            chart_output_to_wit_render_result(output, self.theme.default_stroke_width());
        result.part_regions = self.part_regions.clone();
        self.attach_peak_emphasis(&mut result);
        Ok(result)
    }

    fn attach_peak_emphasis(&mut self, result: &mut WitRenderResult) {
        if self.anim_cfg.disable {
            return;
        }
        if self.spec.mark != Mark::Bar || !self.spec.layers.is_empty() {
            return;
        }
        if self.spec.encoding.color.is_some() {
            return;
        }
        let y_field = match &self.spec.encoding.y {
            Some(f) => f.name.clone(),
            None => return,
        };
        let table = self.effective_table();
        let y_col = match table.get_column(&y_field) {
            Some(c) => c,
            None => return,
        };
        let mut peak: Option<(usize, f64)> = None;
        for (i, v) in y_col.values.iter().enumerate() {
            if let Some(n) = v.as_numeric() {
                if peak.is_none() || n > peak.unwrap().1 {
                    peak = Some((i, n));
                }
            }
        }
        let (peak_idx, _) = match peak {
            Some(p) => p,
            None => return,
        };
        let anim = WitAnimDesc {
            property: WitAnimProperty::Opacity,
            keyframes: vec![
                WitKeyframe {
                    t: 0.0,
                    value: 1.0,
                    easing: "ease-in-out".to_string(),
                },
                WitKeyframe {
                    t: 0.5,
                    value: 0.85,
                    easing: "ease-in-out".to_string(),
                },
                WitKeyframe {
                    t: 1.0,
                    value: 1.0,
                    easing: "linear".to_string(),
                },
            ],
            duration_ms: 1800,
            delay_ms: 0,
            loop_mode: WitLoopMode::PingPong,
            alt_color: None,
        };
        if let Some(layer) = result.layers.iter_mut().find(|l| l.kind == "data") {
            if let Some(cmd) = layer
                .commands
                .iter_mut()
                .find(|c| c.id == Some(peak_idx as u32))
            {
                cmd.anims = vec![anim];
            }
        }
    }

    fn render_interaction(&mut self, t: f64) -> Result<WitRenderResult, String> {
        let mut anim = self.make_anim();
        anim.enter_t = 1.0;
        if self.transition_active {
            anim.state_t = t;
            anim.dim_from = self.dim_baseline;
        } else {
            anim.state_t = 1.0;
        }
        let table = self.effective_table();
        let need_full = self.steady_layers.is_none();
        if need_full {
            let raw =
                render_mark_anim(&self.spec, &self.theme, &table, &anim, &self.hidden_series)?;
            let scene = self.build_scene(&self.spec, &table, raw);
            let full = scene.output;
            self.part_regions = scene
                .part_regions
                .iter()
                .map(|r| WitPartRegion {
                    kind: r.kind.clone(),
                    id: r.id.clone(),
                    x: r.x,
                    y: r.y,
                    w: r.w,
                    h: r.h,
                })
                .collect();
            self.hit_regions = self.build_enriched_hit_regions(&full, &table);
            let mut static_layers = full.layers.clone();
            if let Some(data_layer) = static_layers.get_layer_mut(LayerKind::Data) {
                data_layer.clear();
            }
            self.steady_layers = Some(static_layers);
            if t >= 1.0 && self.transition_active {
                self.transition_active = false;
                self.dim_baseline = if anim.state.has_selection() {
                    anim.dim_alpha
                } else {
                    1.0
                };
            }
            self.last_output = Some(full.clone());
            let mut result =
                chart_output_to_wit_render_result(full, self.theme.default_stroke_width());
            result.part_regions = self.part_regions.clone();
            self.attach_peak_emphasis(&mut result);
            return Ok(result);
        }

        let (data_output, regions) = match self.spec.mark {
            Mark::Bar if self.spec.layers.is_empty() => {
                BarChart::render_data_layer(&self.spec, &self.theme, &table, &anim)
                    .map_err(|e| e.to_string())?
            }
            _ => {
                let raw =
                    render_mark_anim(&self.spec, &self.theme, &table, &anim, &self.hidden_series)?;
                let scene = self.build_scene(&self.spec, &table, raw);
                let full = scene.output;
                self.part_regions = scene
                    .part_regions
                    .iter()
                    .map(|r| WitPartRegion {
                        kind: r.kind.clone(),
                        id: r.id.clone(),
                        x: r.x,
                        y: r.y,
                        w: r.w,
                        h: r.h,
                    })
                    .collect();
                self.hit_regions = self.build_enriched_hit_regions(&full, &table);
                if t >= 1.0 && self.transition_active {
                    self.transition_active = false;
                    self.dim_baseline = if anim.state.has_selection() {
                        anim.dim_alpha
                    } else {
                        1.0
                    };
                    self.steady_layers = Some(full.layers.clone());
                }
                self.last_output = Some(full.clone());
                let mut result =
                    chart_output_to_wit_render_result(full, self.theme.default_stroke_width());
                result.part_regions = self.part_regions.clone();
                self.attach_peak_emphasis(&mut result);
                return Ok(result);
            }
        };
        if self.hit_regions.is_empty() && !regions.is_empty() {
            let temp = ChartOutput {
                layers: RenderLayers::empty(),
                hit_regions: regions.clone(),
            };
            self.hit_regions = self.build_enriched_hit_regions(&temp, &table);
        }
        if let Some(layer) = self
            .last_output
            .as_mut()
            .and_then(|o| o.layers.get_layer_mut(LayerKind::Data))
        {
            layer.update_commands(data_output.clone());
        }
        if t >= 1.0 && self.transition_active {
            self.transition_active = false;
            self.dim_baseline = if anim.state.has_selection() {
                anim.dim_alpha
            } else {
                1.0
            };
        }
        let stroke_w = self.theme.default_stroke_width();
        let mut layers: Vec<WitLayer> = Vec::new();
        if let Some(cached) = &self.steady_layers {
            for layer in cached.all() {
                layers.push(layer_to_wit_layer(layer.clone(), false, stroke_w));
            }
        }
        if let Some(layer) = layers.iter_mut().find(|l| l.kind == "data") {
            layer.commands = data_output
                .semantic
                .into_iter()
                .flat_map(|c| crate::convert::draw_cmd_to_wit_draw_cmd_flat(c, 0, stroke_w))
                .collect();
            layer.dirty = true;
        } else {
            layers.push(layer_to_wit_layer(
                deneb_core::Layer::with_commands(LayerKind::Data, data_output),
                true,
                stroke_w,
            ));
        }
        layers.sort_by_key(|l| l.z_index);
        let mut result = WitRenderResult {
            layers,
            part_regions: self.part_regions.clone(),
        };
        self.attach_peak_emphasis(&mut result);
        Ok(result)
    }

    pub fn hit_regions(&self) -> Vec<WitHitRegion> {
        self.hit_regions.clone()
    }

    fn make_anim(&self) -> ChartAnim {
        let record = self.theme.record();
        ChartAnim {
            enter_t: 1.0,
            stagger_ms: self.anim_cfg.stagger_ms,
            enter_duration_ms: self.anim_cfg.enter_duration_ms,
            easing: self.anim_cfg.easing,
            disable: self.anim_cfg.disable,
            state: self.interaction.clone(),
            state_t: 1.0,
            dim_from: 1.0,
            dim_alpha: 0.32,
            outline_color: record
                .focus_color
                .clone()
                .unwrap_or_else(|| record.foreground.clone()),
            outline_width: 1.5,
            hover_boost: 0.08,
            hover_color: record.hover_color.clone(),
        }
    }

    fn invalidate_all(&mut self) {
        self.steady_layers = None;
        self.hit_regions.clear();
        self.cached = None;
        self.last_output = None;
    }

    fn refresh_hit_regions(&mut self) {
        let table = self.effective_table();
        let anim = self.make_anim();
        let mut raw = match self.spec.mark {
            Mark::Bar if self.spec.layers.is_empty() => {
                match BarChart::render_data_layer(&self.spec, &self.theme, &table, &anim) {
                    Ok((_, regions)) => ChartOutput {
                        layers: RenderLayers::empty(),
                        hit_regions: regions,
                    },
                    Err(_) => return,
                }
            }
            _ => match render_mark_static_hidden(
                &self.spec,
                &self.theme,
                &table,
                &self.hidden_series,
            ) {
                Ok(output) => output,
                Err(_) => return,
            },
        };
        let layout = deneb_component::layout::compute_layout(&self.spec, &self.theme, &table);
        self.apply_standard_legend(&self.spec, &self.theme, &layout.plot_area, &mut raw);
        self.hit_regions = self.build_enriched_hit_regions(&raw, &table);
    }

    fn render_steady_output_with_table(
        &self,
        table: &DataTable,
    ) -> Result<(ChartOutput, Vec<WitPartRegion>), String> {
        self.render_steady_output_with_spec(&self.spec, table)
    }

    fn snapshot_current_output(&self) -> ChartOutput {
        if let Some(out) = &self.last_output {
            return out.clone();
        }
        let table = self.effective_table();
        self.render_steady_output_with_spec(&self.spec, &table)
            .map(|(out, _)| out)
            .unwrap_or_default()
    }

    fn render_steady_output_with_spec(
        &self,
        spec: &deneb_component::ChartSpec,
        table: &DataTable,
    ) -> Result<(ChartOutput, Vec<WitPartRegion>), String> {
        let mut anim = self.make_anim();
        anim.enter_t = 1.0;
        anim.state_t = 1.0;
        let raw = render_mark_product_anim(spec, &self.theme, table, &anim, &self.hidden_series)?;
        let scene = self.build_scene(spec, table, raw);
        let parts = scene
            .part_regions
            .iter()
            .map(|r| WitPartRegion {
                kind: r.kind.clone(),
                id: r.id.clone(),
                x: r.x,
                y: r.y,
                w: r.w,
                h: r.h,
            })
            .collect();
        Ok((scene.output, parts))
    }

    fn standard_legend_entries<T: Theme>(
        &self,
        spec: &deneb_component::ChartSpec,
        theme: &T,
    ) -> Vec<(String, String, bool)> {
        if !spec.layers.is_empty()
            || !matches!(spec.mark, Mark::Line | Mark::Area | Mark::Scatter)
            || self.hidden_series.is_empty()
        {
            return Vec::new();
        }
        let Some(color_field) = spec.encoding.color.as_ref() else {
            return Vec::new();
        };
        let Some(col) = self.table.get_column(&color_field.name) else {
            return Vec::new();
        };
        let mut labels: Vec<String> = Vec::new();
        for value in &col.values {
            if let Some(text) = value.as_text() {
                if !labels.iter().any(|label| label == text) {
                    labels.push(text.to_string());
                }
            }
        }
        labels.sort();
        if labels.is_empty() {
            return Vec::new();
        }
        let palette = theme.palette(labels.len());
        labels
            .into_iter()
            .enumerate()
            .map(|(index, label)| {
                let color = spec
                    .series_style_for(Some(&label))
                    .and_then(|style| style.color.clone())
                    .or_else(|| palette.get(index).cloned())
                    .unwrap_or_else(|| "#888888".into());
                let dimmed = self.hidden_series.iter().any(|h| h == &label);
                (label, color, dimmed)
            })
            .collect()
    }

    fn apply_standard_legend<T: Theme>(
        &self,
        spec: &deneb_component::ChartSpec,
        theme: &T,
        plot_area: &deneb_component::layout::PlotArea,
        output: &mut ChartOutput,
    ) {
        if spec.legend == Some(false) {
            return;
        }
        let parts_ok = spec
            .parts
            .as_ref()
            .and_then(|parts| parts.legend.as_ref())
            .and_then(|legend| legend.show)
            .unwrap_or(true);
        if !parts_ok {
            return;
        }
        let entries = self.standard_legend_entries(spec, theme);
        if entries.is_empty() {
            return;
        }
        let show = spec.legend == Some(true) || entries.len() >= 2;
        if !show {
            return;
        }
        let legend =
            deneb_component::chart::shared::render_legend_entries(spec, theme, &entries, plot_area);
        output.layers.update_layer(LayerKind::Legend, legend);
    }

    fn build_scene(
        &self,
        spec: &deneb_component::ChartSpec,
        table: &DataTable,
        raw: ChartOutput,
    ) -> deneb_component::scene::ChartScene {
        let mut scene = build_scene_with_overview(
            spec,
            &self.theme,
            table,
            &self.table,
            raw,
            self.current_viewport_spec(),
        );
        self.apply_standard_legend(spec, &self.theme, &scene.plot_area, &mut scene.output);
        scene
    }

    fn effective_table(&self) -> DataTable {
        let has_hidden = !self.hidden_series.is_empty() || self.focused_series.is_some();
        let vp = self.viewport.as_ref();
        let full_x = vp.map(|v| v.x_min <= 0.0 && v.x_max >= 1.0).unwrap_or(true);
        let full_y = vp.map(|v| v.y_min <= 0.0 && v.y_max >= 1.0).unwrap_or(true);
        if !has_hidden && full_x && full_y {
            return self.table.clone();
        }
        let row_count = self.table.row_count();
        let color_col = self
            .spec
            .encoding
            .color
            .as_ref()
            .and_then(|f| self.table.get_column(&f.name));
        let x_col = self
            .spec
            .encoding
            .x
            .as_ref()
            .and_then(|f| self.table.get_column(&f.name));
        let y_col = self
            .spec
            .encoding
            .y
            .as_ref()
            .and_then(|f| self.table.get_column(&f.name));

        let base_key = base_series_key(&self.spec, &self.table);
        let mut keep = vec![true; row_count];
        if has_hidden {
            if let Some(col) = color_col {
                for row in 0..row_count {
                    if let Some(text) = col.get(row).and_then(FieldValue::as_text) {
                        if self.hidden_series.iter().any(|s| s == text)
                            && base_key.as_deref() != Some(text)
                        {
                            keep[row] = false;
                        }
                        if let Some(focus) = self.focused_series.as_deref() {
                            if text != focus {
                                keep[row] = false;
                            }
                        }
                    }
                }
            }
        }
        if let Some(vp) = vp {
            if let Some(col) = x_col {
                if !full_x {
                    let categorical = matches!(self.spec.mark, Mark::Bar | Mark::Candlestick)
                        && col.data_type == DataType::Temporal;
                    apply_viewport_filter(col, vp.x_min, vp.x_max, &mut keep, categorical);
                }
            }
            if let Some(col) = y_col {
                if !full_y {
                    apply_viewport_filter(col, vp.y_min, vp.y_max, &mut keep, false);
                }
            }
        }
        if keep.iter().all(|k| *k) {
            return self.table.clone();
        }
        let columns = self
            .table
            .columns
            .iter()
            .map(|col| {
                let vals: Vec<FieldValue> = col
                    .values
                    .iter()
                    .enumerate()
                    .filter(|(i, _)| keep.get(*i).copied().unwrap_or(false))
                    .map(|(_, v)| v.clone())
                    .collect();
                Column::new(col.name.clone(), col.data_type, vals)
            })
            .collect();
        DataTable::with_columns(columns)
    }

    fn legend_series_count(&self) -> usize {
        let base = self
            .spec
            .encoding
            .color
            .as_ref()
            .and_then(|f| self.table.get_column(&f.name).cloned())
            .map(|c| {
                let mut labels: Vec<String> = Vec::new();
                for v in &c.values {
                    if let Some(t) = v.as_text() {
                        if !labels.iter().any(|l| l == t) {
                            labels.push(t.to_string());
                        }
                    }
                }
                labels.len()
            })
            .unwrap_or(0);
        let base = if base == 0 && !self.spec.layers.is_empty() {
            1
        } else {
            base
        };
        base + self.spec.layers.len()
    }

    fn build_enriched_hit_regions(
        &self,
        output: &ChartOutput,
        table: &DataTable,
    ) -> Vec<WitHitRegion> {
        let tooltip_cfg = self.spec.tooltip.clone().unwrap_or_default();
        let trigger = tooltip_cfg.trigger;
        let color_field = self.spec.encoding.color.as_ref().map(|f| f.name.clone());
        let mut regions: Vec<WitHitRegion> = Vec::new();
        // 语义部件命中区（annotation/mark_point/mark_line/datazoom 等）拿独立 index，
        // 避免与 mark 命中区共享索引导致宿主按 index 反查时命中错区域。
        let mut next_extra = output
            .hit_regions
            .iter()
            .map(|r| r.index as u32)
            .max()
            .map(|m| m.saturating_add(1))
            .unwrap_or(0);
        let mut seen_base = std::collections::HashSet::new();
        for region in &output.hit_regions {
            let mut w = hit_region_to_wit_hit_region(region.clone());
            let base_index = region.index as u32;
            if region.part.is_some() {
                w.index = next_extra;
                next_extra = next_extra.saturating_add(1);
            } else if !seen_base.insert(base_index) {
                w.index = next_extra;
                next_extra = next_extra.saturating_add(1);
            }
            if let Some(part) = region.part.as_deref() {
                w.part = part.to_string();
                w.datum_fields = region
                    .meta
                    .iter()
                    .map(|(name, value)| WitDatumField {
                        name: name.clone(),
                        value: crate::convert::field_value_to_wit_field_value(value.clone()),
                        data_type: "nominal".into(),
                    })
                    .collect();
                w.datum = region
                    .meta
                    .iter()
                    .map(|(_, v)| crate::convert::field_value_to_wit_field_value(v.clone()))
                    .collect();
                w.datum_key = region
                    .meta
                    .iter()
                    .find(|(k, _)| k == "annotation_id" || k == "mark_id" || k == "id")
                    .map(|(_, v)| field_to_key(v));
                w.series_key = None;
                w.tooltip = None;
                regions.push(w);
                continue;
            }
            w.part = "mark".into();
            w.datum_fields = table
                .columns
                .iter()
                .enumerate()
                .filter_map(|(i, col)| {
                    region.data.get(i).map(|v| WitDatumField {
                        name: col.name.clone(),
                        value: crate::convert::field_value_to_wit_field_value(v.clone()),
                        data_type: crate::convert::data_type_to_str(col.data_type),
                    })
                })
                .collect();
            if let Some(kf) = self.spec.key_field.as_ref() {
                if let Some(idx) = table.columns.iter().position(|c| &c.name == kf) {
                    if let Some(v) = region.data.get(idx) {
                        w.datum_key = Some(field_to_key(v));
                    }
                }
            }
            if w.datum_key.is_none() {
                let joined: Vec<String> = region.data.iter().map(field_to_key).collect();
                w.datum_key = Some(joined.join("|"));
            }
            if let Some(cf) = &color_field {
                if let Some(idx) = table.columns.iter().position(|c| &c.name == cf) {
                    w.series_key = region
                        .data
                        .get(idx)
                        .and_then(FieldValue::as_text)
                        .map(|s| s.to_string());
                }
            }
            let row = find_row(table, &region.data).unwrap_or(region.index);
            w.tooltip = if trigger == deneb_component::TooltipTrigger::None
                || trigger == deneb_component::TooltipTrigger::Axis
                || table.row_count() == 0
            {
                None
            } else {
                build_item_tooltip(
                    &self.spec,
                    &self.theme,
                    table,
                    row.min(table.row_count() - 1),
                )
                .map(tooltip_to_wit)
            };
            regions.push(w);
        }
        // legend part 命中区（图例点击 → hidden-series）；从图例层绘制指令提取
        if self.spec.legend_visible(self.legend_series_count()) {
            if let Some(layer) = output.layers.get_layer(LayerKind::Legend) {
                let mut rects: Vec<(f64, f64, f64, f64)> = Vec::new();
                let mut texts: Vec<(f64, f64, String)> = Vec::new();
                for cmd in &layer.commands.semantic {
                    match cmd {
                        DrawCmd::Rect {
                            x,
                            y,
                            width,
                            height,
                            ..
                        } => {
                            rects.push((*x, *y, *width, *height));
                        }
                        DrawCmd::Text { x, y, content, .. } => {
                            texts.push((*x, *y, content.clone()));
                        }
                        _ => {}
                    }
                }
                let mut next_index = regions.iter().map(|r| r.index + 1).max().unwrap_or(0);
                let series_values = self
                    .spec
                    .encoding
                    .color
                    .as_ref()
                    .and_then(|f| self.table.get_column(&f.name))
                    .map(|c| {
                        let mut labels: Vec<String> = Vec::new();
                        for v in &c.values {
                            if let Some(t) = v.as_text() {
                                if !labels.iter().any(|l| l == t) {
                                    labels.push(t.to_string());
                                }
                            }
                        }
                        labels
                    })
                    .unwrap_or_default();
                let base_key = base_series_key(&self.spec, &self.table);
                let mut legend_labels: Vec<(String, Option<String>)> = Vec::new();
                if !self.spec.layers.is_empty() {
                    if series_values.is_empty() {
                        let fallback = self
                            .spec
                            .encoding
                            .y
                            .as_ref()
                            .map(|f| f.title.clone().unwrap_or_else(|| f.name.clone()))
                            .unwrap_or_default();
                        legend_labels.push((fallback, base_key.clone()));
                    } else {
                        for label in &series_values {
                            let key = base_key
                                .clone()
                                .filter(|_| series_values.len() == 1)
                                .unwrap_or_else(|| label.clone());
                            legend_labels.push((label.clone(), Some(key)));
                        }
                    }
                    for layer in &self.spec.layers {
                        legend_labels
                            .push((layer.display_name().to_string(), Some(layer.key.clone())));
                    }
                } else if series_values.is_empty() {
                    legend_labels.push((String::new(), None));
                } else {
                    for label in &series_values {
                        legend_labels.push((label.clone(), Some(label.clone())));
                    }
                }
                for (i, text) in texts.iter().enumerate() {
                    let series_key = legend_labels
                        .iter()
                        .find(|(label, _)| label == &text.2)
                        .map(|(_, key)| key.clone())
                        .or_else(|| legend_labels.get(i).map(|(_, key)| key.clone()))
                        .flatten();
                    let (rx, ry, rw, rh) =
                        rects
                            .get(i)
                            .copied()
                            .unwrap_or((text.0 - 12.0, text.1 - 5.0, 10.0, 10.0));
                    let text_w = text.2.chars().count() as f64 * 7.0 + 8.0;
                    let x = rx.min(text.0) - 3.0;
                    let y = ry.min(text.1) - 5.0;
                    let right = text.0 + text_w;
                    regions.push(WitHitRegion {
                        index: next_index,
                        series: Some(i as u32),
                        bounds_x: x,
                        bounds_y: y,
                        bounds_w: (right - x).max(rw + 8.0),
                        bounds_h: rh.max(14.0) + 10.0,
                        datum: Vec::new(),
                        hover: None,
                        datum_key: None,
                        series_key,
                        part: "legend".into(),
                        datum_fields: Vec::new(),
                        tooltip: None,
                    });
                    next_index += 1;
                }
            }
        }

        if trigger == deneb_component::TooltipTrigger::Axis && table.row_count() > 0 {
            if let Some(x_field) = self.spec.encoding.x.as_ref() {
                let mut groups: Vec<(String, Vec<usize>)> = Vec::new();
                for row in 0..table.row_count() {
                    let key = table
                        .get_column(&x_field.name)
                        .and_then(|c| c.get(row))
                        .map(value_text)
                        .unwrap_or_default();
                    if let Some((_, rows)) = groups.iter_mut().find(|(k, _)| k == &key) {
                        rows.push(row);
                    } else {
                        groups.push((key, vec![row]));
                    }
                }
                let plot = deneb_component::layout::compute_layout(&self.spec, &self.theme, table)
                    .plot_area;
                let band_w = (plot.width / groups.len().max(1) as f64).max(1.0);
                let mut next_index = regions.iter().map(|r| r.index + 1).max().unwrap_or(0);
                for (gi, (x_key, rows)) in groups.iter().enumerate() {
                    let tooltip = build_axis_tooltip(&self.spec, &self.theme, table, rows)
                        .map(tooltip_to_wit);
                    regions.push(WitHitRegion {
                        index: next_index,
                        series: None,
                        bounds_x: plot.x + gi as f64 * band_w,
                        bounds_y: plot.y,
                        bounds_w: band_w,
                        bounds_h: plot.height.max(1.0),
                        datum: Vec::new(),
                        hover: None,
                        datum_key: None,
                        series_key: None,
                        part: "axis".into(),
                        datum_fields: vec![WitDatumField {
                            name: x_field.name.clone(),
                            value: WitFieldValue::Text(x_key.clone()),
                            data_type: "nominal".into(),
                        }],
                        tooltip,
                    });
                    next_index += 1;
                }
            }
        }
        regions
    }
}

fn value_text(v: &FieldValue) -> String {
    match v {
        FieldValue::Numeric(n) => format!("{n}"),
        FieldValue::Text(s) => s.clone(),
        FieldValue::Timestamp(t) => format!("{t}"),
        FieldValue::Bool(b) => b.to_string(),
        FieldValue::Null => String::new(),
    }
}

fn field_to_key(v: &FieldValue) -> String {
    match v {
        FieldValue::Numeric(n) => format!("n:{n:.6}"),
        FieldValue::Text(s) => format!("s:{s}"),
        FieldValue::Timestamp(t) => format!("t:{t:.6}"),
        FieldValue::Bool(b) => format!("b:{b}"),
        FieldValue::Null => "null".into(),
    }
}

fn find_row(table: &DataTable, data: &[FieldValue]) -> Option<usize> {
    for row in 0..table.row_count() {
        let matches = table
            .columns
            .iter()
            .enumerate()
            .all(|(i, c)| c.get(row) == data.get(i));
        if matches && !data.is_empty() {
            return Some(row);
        }
    }
    None
}

fn tooltip_to_wit(m: deneb_component::tooltip_model::TooltipModel) -> WitTooltipModel {
    WitTooltipModel {
        title: m.title,
        rows: m
            .rows
            .into_iter()
            .map(|r| WitTooltipRow {
                label: r.label,
                value: r.value,
                color: r.color,
                swatch: r.swatch,
            })
            .collect(),
        footer: m.footer,
    }
}

fn apply_viewport_filter(
    col: &Column,
    min_frac: f64,
    max_frac: f64,
    keep: &mut [bool],
    categorical_temporal: bool,
) {
    let min_frac = min_frac.clamp(0.0, 1.0);
    let max_frac = max_frac.clamp(min_frac, 1.0);
    match col.data_type {
        deneb_core::DataType::Temporal if categorical_temporal => {
            let mut cats: Vec<String> = Vec::new();
            for v in &col.values {
                let key = value_text(v);
                if !key.is_empty() && !cats.iter().any(|c| c == &key) {
                    cats.push(key);
                }
            }
            if cats.is_empty() {
                return;
            }
            let start = ((cats.len() as f64) * min_frac).floor() as usize;
            let mut end = ((cats.len() as f64) * max_frac).ceil() as usize;
            end = end.max(start + 1).min(cats.len());
            let start = start.min(cats.len() - 1);
            let allowed = &cats[start..end];
            for (i, v) in col.values.iter().enumerate() {
                let key = value_text(v);
                if !key.is_empty() && !allowed.iter().any(|c| c == &key) {
                    keep[i] = false;
                }
            }
        }
        deneb_core::DataType::Quantitative | deneb_core::DataType::Temporal => {
            let vals: Vec<Option<f64>> = col
                .values
                .iter()
                .map(|v| v.as_numeric().or_else(|| v.as_timestamp()))
                .collect();
            let mut lo = f64::INFINITY;
            let mut hi = f64::NEG_INFINITY;
            for v in vals.iter().flatten() {
                if v.is_finite() {
                    lo = lo.min(*v);
                    hi = hi.max(*v);
                }
            }
            if !lo.is_finite() || !hi.is_finite() || (hi - lo).abs() < 1e-12 {
                return;
            }
            let range = hi - lo;
            let min_v = lo + range * min_frac;
            let max_v = lo + range * max_frac;
            for (i, v) in vals.iter().enumerate() {
                if let Some(v) = v {
                    if *v < min_v - 1e-9 || *v > max_v + 1e-9 {
                        keep[i] = false;
                    }
                }
            }
        }
        _ => {
            let mut cats: Vec<String> = Vec::new();
            for v in &col.values {
                if let Some(s) = v.as_text() {
                    if !cats.iter().any(|c| c == s) {
                        cats.push(s.to_string());
                    }
                }
            }
            if cats.is_empty() {
                return;
            }
            let start = ((cats.len() as f64) * min_frac).floor() as usize;
            let mut end = ((cats.len() as f64) * max_frac).ceil() as usize;
            end = end.max(start + 1).min(cats.len());
            let start = start.min(cats.len() - 1);
            let allowed = &cats[start..end];
            for (i, v) in col.values.iter().enumerate() {
                if let Some(s) = v.as_text() {
                    if !allowed.iter().any(|c| c == s) {
                        keep[i] = false;
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bar_spec(width: f64, height: f64) -> WitChartSpec {
        WitChartSpec {
            mark: "bar".to_string(),
            x_field: "category".to_string(),
            y_field: "value".to_string(),
            color_field: None,
            open_field: None,
            high_field: None,
            low_field: None,
            close_field: None,
            theta_field: None,
            size_field: None,
            width,
            height,
            title: Some("Test".to_string()),
            animation: None,
            series_style: Vec::new(),
            reference_lines: Vec::new(),
            axis_config: None,
            value_labels: None,
            bar_radius: None,
            margin: None,
            legend: None,
            font_size: None,
            live: None,
            interpolate: None,
            bar_mode: None,
            ..Default::default()
        }
    }

    fn session_with_data() -> ChartSession {
        let mut s = ChartSession::new(bar_spec(400.0, 300.0), None).unwrap();
        s.update_data(b"category,value\nA,10\nB,20\nC,15", "csv")
            .unwrap();
        s
    }

    #[test]
    fn test_enter_animation_grows_bars() {
        let mut s = session_with_data();
        let early = s.render(0.15).unwrap();
        let late = s.render(1.0).unwrap();

        let data_layer =
            |r: &WitRenderResult| r.layers.iter().find(|l| l.kind == "data").unwrap().clone();
        let height_of =
            |layer: &WitLayer| -> f64 { layer.commands.iter().map(|c| c.params[3]).sum::<f64>() };
        let (e, l) = (
            height_of(&data_layer(&early)),
            height_of(&data_layer(&late)),
        );
        assert!(e < l, "early={} late={}", e, l);
        assert!(e > 0.0, "部分柱已开始生长");
    }

    #[test]
    fn test_steady_render_cached() {
        let mut s = session_with_data();
        s.render(1.0).unwrap(); // 入场完成
        let r1 = s.render(1.0).unwrap();
        let r2 = s.render(1.0).unwrap();
        // 稳态重复请求:层 dirty 全 false
        assert!(r1.layers.iter().all(|l| !l.dirty));
        assert_eq!(r1, r2);
    }

    #[test]
    fn test_resize_relayouts_geometry_within_new_width() {
        // 宿主实际布局尺寸 < spec 尺寸(容器约束):resize 后标题锚点/柱子
        // 必须按新宽度重排,不得溢出新边界(echodawn 侧标题偏右 bug 的会话层判据)
        let mut s = ChartSession::new(bar_spec(640.0, 360.0), None).unwrap();
        s.update_data(b"category,value\nA,10\nB,20\nC,15\nD,8", "csv")
            .unwrap();
        s.render(1.0).unwrap();

        let title_anchor = |r: &WitRenderResult| -> f64 {
            r.layers
                .iter()
                .flat_map(|l| l.commands.iter())
                .find_map(|c| {
                    (c.cmd_type == "text" && c.text_content.as_deref() == Some("Test"))
                        .then_some(c.params[0])
                })
                .unwrap()
        };
        let max_data_right = |r: &WitRenderResult| -> f64 {
            r.layers
                .iter()
                .filter(|l| l.kind == "data")
                .flat_map(|l| l.commands.iter())
                .filter(|c| c.cmd_type == "rect")
                .map(|c| c.params[0] + c.params[2])
                .fold(0.0, f64::max)
        };

        let before = s.render(1.0).unwrap();
        let before_title = title_anchor(&before);
        let before_right = max_data_right(&before);

        s.resize(560.0, 360.0);
        let after = s.render(1.0).unwrap();
        let after_title = title_anchor(&after);
        let after_right = max_data_right(&after);

        // 标题锚点随新宽度的 plot 中心移动(左移)
        assert!(
            after_title < before_title - 30.0,
            "title anchor should recenter to narrower plot: {before_title} → {after_title}"
        );
        // 柱子几何收敛到新宽度内(560 - margin.right 24 ≈ 536,留容差)
        assert!(
            after_right <= 560.0 - 20.0,
            "bars must fit new width: right={after_right}"
        );
        assert!(
            before_right > 560.0 - 20.0,
            "640 布局理应溢出 560 宽(前置自检)"
        );
    }

    #[test]
    fn test_selection_transition_dims_data_layer() {
        let mut s = session_with_data();
        s.render(1.0).unwrap();

        s.set_state(WitInteractionState {
            hovered: None,
            selected: vec![1],
            ..Default::default()
        });
        let mid = s.render(0.5).unwrap();
        let done = s.render(1.0).unwrap();

        let alpha_of = |r: &WitRenderResult| -> Vec<f64> {
            let layer = r.layers.iter().find(|l| l.kind == "data").unwrap();
            layer
                .commands
                .iter()
                .map(|c| match &c.fill {
                    Some(WitPaint::Solid(col)) => {
                        deneb_core::Rgba::parse(col).map(|p| p.a).unwrap_or(1.0)
                    }
                    _ => 1.0,
                })
                .collect()
        };
        let mid_a = alpha_of(&mid);
        let done_a = alpha_of(&done);
        // 中点:非选中项介于 1.0 与 0.32 之间;完成:非选中 = 0.32,选中 = 1.0
        assert!(
            mid_a.iter().any(|&a| a < 0.999 && a > 0.33),
            "mid={:?}",
            mid_a
        );
        assert!(done_a.contains(&1.0), "选中项保持满色: {:?}", done_a);
        assert!(
            done_a.iter().any(|&a| (a - 0.32).abs() < 0.01),
            "置灰 0.32: {:?}",
            done_a
        );
    }

    #[test]
    fn test_deselect_recovers() {
        let mut s = session_with_data();
        s.render(1.0).unwrap();
        s.set_state(WitInteractionState {
            hovered: None,
            selected: vec![0],
            ..Default::default()
        });
        s.render(1.0).unwrap();
        // 取消选择 → 从 0.32 恢复到 1.0
        s.set_state(WitInteractionState {
            hovered: None,
            selected: vec![],
            ..Default::default()
        });
        let r = s.render(1.0).unwrap();
        let layer = r.layers.iter().find(|l| l.kind == "data").unwrap();
        for c in &layer.commands {
            if let Some(WitPaint::Solid(col)) = &c.fill {
                let a = deneb_core::Rgba::parse(col).map(|p| p.a).unwrap_or(1.0);
                assert!((a - 1.0).abs() < 0.01, "恢复满色: {}", col);
            }
        }
    }

    #[test]
    fn test_hover_lightens() {
        let mut s = session_with_data();
        s.render(1.0).unwrap();
        s.set_state(WitInteractionState {
            hovered: Some(0),
            selected: vec![],
            ..Default::default()
        });
        let r = s.render(1.0).unwrap();
        let layer = r.layers.iter().find(|l| l.kind == "data").unwrap();
        // hover 提亮:被 hover 的柱(index 0)颜色为 rgba(...) 形式(lighten 输出)
        assert!(
            matches!(&layer.commands[0].fill, Some(WitPaint::Solid(col)) if col.starts_with("rgba")),
            "commands[0] fill = {:?}",
            layer.commands[0].fill
        );
        // 未 hover 的柱保持 hex 原色
        assert!(
            matches!(&layer.commands[1].fill, Some(WitPaint::Solid(col)) if col.starts_with('#'))
        );
    }

    #[test]
    fn test_hit_regions_carry_datum() {
        let mut s = session_with_data();
        s.render(1.0).unwrap();
        let regions = s.hit_regions();
        assert_eq!(regions.len(), 3);
        assert!(!regions[0].datum.is_empty(), "datum 数据必须过 ABI");
        // datum: [Text("A"), Numeric(10)]
        assert_eq!(regions[0].datum[0], WitFieldValue::Text("A".to_string()));
    }

    #[test]
    fn test_update_data_replays_enter() {
        let mut s = session_with_data();
        s.render(1.0).unwrap();
        s.update_data(b"category,value\nA,5\nB,8\nC,12\nD,20", "csv")
            .unwrap();
        let r = s.render(0.2).unwrap();
        // 入场重播:变化的层 dirty(grid/axis/title 淡入、data 生长);
        // background/legend(空)与上一稳态相同 → clean(宿主可跳过重翻译)
        for l in &r.layers {
            match l.kind.as_str() {
                "data" | "grid" | "axis" | "title" => assert!(l.dirty, "{} 应 dirty", l.kind),
                _ => assert!(!l.dirty, "{} 未变化", l.kind),
            }
        }
        assert_eq!(s.hit_regions().len(), 4);
    }

    #[test]
    fn test_resize_invalidates() {
        let mut s = session_with_data();
        s.render(1.0).unwrap();
        let before = s.hit_regions();
        s.resize(600.0, 400.0);
        let after = s.hit_regions();
        assert!(!after.is_empty());
        // 尺寸变化后命中区宽度应变化(band 变宽)
        let w_before: f64 = before.iter().map(|r| r.bounds_w).sum();
        let w_after: f64 = after.iter().map(|r| r.bounds_w).sum();
        assert!(w_after > w_before, "before={} after={}", w_before, w_after);
    }

    #[test]
    fn test_theme_injection() {
        let theme = WitTheme {
            palette: vec!["#ff0000".to_string()],
            background: "#000000".to_string(),
            foreground: "#eeeeee".to_string(),
            grid: "#222222".to_string(),
            axis: "#444444".to_string(),
            title_color: "#ffffff".to_string(),
            focus_color: Some("#00ff00".to_string()),
            hover_color: None,
            font_family: "TestFont".to_string(),
            base_font_size: 14.0,
            title_font_size: 18.0,
            label_font_size: 12.0,
            tick_font_size: 11.0,
            margin: (20.0, 20.0, 30.0, 40.0),
            grid_dash: None,
        };
        let mut s = ChartSession::new(bar_spec(400.0, 300.0), Some(theme)).unwrap();
        s.update_data(b"category,value\nA,10\nB,20", "csv").unwrap();
        let r = s.render(1.0).unwrap();
        // 背景层用注入色
        let bg = r.layers.iter().find(|l| l.kind == "background").unwrap();
        assert!(bg
            .commands
            .iter()
            .any(|c| matches!(&c.fill, Some(WitPaint::Solid(col)) if col == "#000000")));

        // set-theme 运行时更新
        let theme2 = WitTheme {
            palette: vec!["#0000ff".to_string()],
            background: "#111111".to_string(),
            foreground: "#eeeeee".to_string(),
            grid: "#222222".to_string(),
            axis: "#444444".to_string(),
            title_color: "#ffffff".to_string(),
            focus_color: None,
            hover_color: None,
            font_family: "TestFont".to_string(),
            base_font_size: 14.0,
            title_font_size: 18.0,
            label_font_size: 12.0,
            tick_font_size: 11.0,
            margin: (20.0, 20.0, 30.0, 40.0),
            grid_dash: None,
        };
        s.set_theme(theme2);
        let r2 = s.render(1.0).unwrap();
        let bg2 = r2.layers.iter().find(|l| l.kind == "background").unwrap();
        assert!(bg2
            .commands
            .iter()
            .any(|c| matches!(&c.fill, Some(WitPaint::Solid(col)) if col == "#111111")));
    }

    #[test]
    fn test_title_fade_slide_phase_window() {
        // title 独立相位窗 [0,0.35]:早期 alpha 更低;y 自下方 8px 上移,
        // t≥0.35 归零与稳态一致(grid/axis 仍走 [0,0.3] 纯淡入)
        let mut s = session_with_data();
        let title_cmd = |r: &WitRenderResult| {
            r.layers
                .iter()
                .flat_map(|l| l.commands.iter())
                .find(|c| c.cmd_type == "text" && c.text_content.as_deref() == Some("Test"))
                .unwrap()
                .clone()
        };
        let alpha_of = |c: &WitDrawCmd| match &c.fill {
            Some(WitPaint::Solid(col)) => deneb_core::Rgba::parse(col).map(|p| p.a).unwrap_or(1.0),
            _ => 1.0,
        };

        let early = title_cmd(&s.render(0.1).unwrap());
        let settled_at_window = title_cmd(&s.render(0.35).unwrap());

        // alpha:窗内早期更低
        assert!(
            alpha_of(&early) < alpha_of(&settled_at_window),
            "alpha early={} settled={}",
            alpha_of(&early),
            alpha_of(&settled_at_window)
        );
        // slide:t<0.35 相比 t≥0.35 有正(向下)偏移
        assert!(
            early.params[1] > settled_at_window.params[1],
            "y early={} settled={}",
            early.params[1],
            settled_at_window.params[1]
        );
        // 窗口结束后与稳态 y 一致(偏移归零)
        let steady = title_cmd(&s.render(1.0).unwrap());
        assert!((settled_at_window.params[1] - steady.params[1]).abs() < 1e-9);
    }

    #[test]
    fn test_selected_outline_stroke() {
        let mut s = session_with_data();
        s.render(1.0).unwrap();
        s.set_state(WitInteractionState {
            hovered: None,
            selected: vec![2],
            ..Default::default()
        });
        let r = s.render(1.0).unwrap();
        let layer = r.layers.iter().find(|l| l.kind == "data").unwrap();
        // 选中柱应有 stroke(focus 色),且线宽真实消费 outline_width(1.5),
        // 而非主题默认 1.0
        let stroked: Vec<&WitDrawCmd> = layer
            .commands
            .iter()
            .filter(|c| c.stroke.is_some())
            .collect();
        assert_eq!(stroked.len(), 1, "恰好选中项一条 outline");
        assert_eq!(
            stroked[0].stroke_width,
            Some(1.5),
            "outline 线宽 = outline_width"
        );
    }

    #[test]
    fn test_peak_emphasis_tier2_attached() {
        let mut s = session_with_data(); // A=10 B=20 C=15 → 峰值 B(index 1)
        s.render(1.0).unwrap();
        let r = s.render(1.0).unwrap();
        let layer = r.layers.iter().find(|l| l.kind == "data").unwrap();
        let peak = &layer.commands[1];
        let anim = peak.anims.first().expect("峰值柱应携带 Tier 2 anim");
        assert_eq!(anim.property, WitAnimProperty::Opacity);
        assert_eq!(anim.loop_mode, WitLoopMode::PingPong);
        assert!(layer
            .commands
            .iter()
            .enumerate()
            .all(|(i, c)| i == 1 || c.anims.is_empty()));
    }

    #[test]
    fn test_disable_animation() {
        let spec = WitChartSpec {
            animation: Some(WitAnimationConfig {
                disable: true,
                ..Default::default()
            }),
            ..bar_spec(400.0, 300.0)
        };
        let mut s = ChartSession::new(spec, None).unwrap();
        s.update_data(b"category,value\nA,10\nB,20", "csv").unwrap();
        let r = s.render(0.0).unwrap();
        // disable:t=0 也渲染最终态
        let layer = r.layers.iter().find(|l| l.kind == "data").unwrap();
        assert!(!layer.commands.is_empty());
        // disable:不附着 Tier 2 循环(帧内零 anim-desc,宿主判 Done 零持续重绘)
        assert!(
            !r.layers
                .iter()
                .any(|l| l.commands.iter().any(|c| !c.anims.is_empty())),
            "disabled chart must carry no anim-desc"
        );
    }

    // ---- mark 级动画泛化(非 Bar mark 的入场 + 状态过渡) ----

    /// 数值 x 的 mark(line/scatter/histogram)用 x 列,类别 mark 用 category 列
    fn spec_with_mark(mark: &str) -> WitChartSpec {
        let numeric_x = matches!(mark, "line" | "scatter" | "histogram" | "area" | "contour");
        WitChartSpec {
            mark: mark.to_string(),
            x_field: if numeric_x {
                "x".to_string()
            } else {
                "category".to_string()
            },
            y_field: "value".to_string(),
            color_field: None,
            open_field: None,
            high_field: None,
            low_field: None,
            close_field: None,
            theta_field: None,
            size_field: None,
            width: 400.0,
            height: 300.0,
            title: Some("Test".to_string()),
            animation: None,
            series_style: Vec::new(),
            reference_lines: Vec::new(),
            axis_config: None,
            value_labels: None,
            bar_radius: None,
            margin: None,
            legend: None,
            font_size: None,
            live: None,
            interpolate: None,
            bar_mode: None,
            ..Default::default()
        }
    }

    fn session_mark(mark: &str) -> ChartSession {
        let numeric_x = matches!(mark, "line" | "scatter" | "histogram" | "area" | "contour");
        let csv = if numeric_x {
            b"x,value\n0,10\n1,20\n2,15\n3,8".as_slice()
        } else {
            b"category,value\nA,10\nB,20\nC,15\nD,8".as_slice()
        };
        let mut s = ChartSession::new(spec_with_mark(mark), None).unwrap();
        s.update_data(csv, "csv").unwrap();
        s
    }

    fn data_layer(r: &WitRenderResult) -> &WitLayer {
        r.layers.iter().find(|l| l.kind == "data").unwrap()
    }

    #[test]
    fn test_pie_enter_sweep_grows_end_angle() {
        // pie sweep:t=0 全部扇形压成零角(end == start);入场中角度更小;
        // 声明式 hover:扇形 = scale 0.02
        let mut s = session_mark("pie");
        let zero = s.render(0.0).unwrap();
        let arcs: Vec<&WitDrawCmd> = data_layer(&zero)
            .commands
            .iter()
            .filter(|c| c.cmd_type == "arc")
            .collect();
        assert!(!arcs.is_empty());
        for arc in &arcs {
            assert!(
                (arc.params[4] - arc.params[3]).abs() < 1e-9,
                "t=0 扇形应为零角: start={} end={}",
                arc.params[3],
                arc.params[4]
            );
        }
        let mid = s.render(0.5).unwrap();
        let full = s.render(1.0).unwrap();
        let mid_span: f64 = data_layer(&mid)
            .commands
            .iter()
            .filter(|c| c.cmd_type == "arc")
            .map(|c| c.params[4] - c.params[3])
            .sum();
        let full_span: f64 = data_layer(&full)
            .commands
            .iter()
            .filter(|c| c.cmd_type == "arc")
            .map(|c| c.params[4] - c.params[3])
            .sum();
        assert!(
            mid_span < full_span,
            "sweep 应随 t 生长: {mid_span} vs {full_span}"
        );

        // hit-region 声明式 hover:扇形 scale 0.02
        let hover = s.hit_regions();
        assert!(
            hover
                .iter()
                .all(|r| matches!(&r.hover, Some(h) if h.kind == "scale")),
            "pie hover = scale"
        );
    }

    #[test]
    fn test_scatter_enter_drop_in_scales_radius() {
        let mut s = session_mark("scatter");
        let early = s.render(0.2).unwrap();
        let steady = s.render(1.0).unwrap();
        let radius_of = |r: &WitRenderResult| -> Vec<f64> {
            data_layer(r)
                .commands
                .iter()
                .filter(|c| c.cmd_type == "circle")
                .map(|c| c.params[2])
                .collect()
        };
        let (e, f) = (radius_of(&early), radius_of(&steady));
        assert!(!f.is_empty());
        assert!(
            e.iter().zip(&f).all(|(a, b)| a < b),
            "drop-in 半径应小于稳态: {:?} vs {:?}",
            e,
            f
        );
        // 命令身份:id = hit-region index
        assert!(
            data_layer(&steady).commands.iter().all(|c| c.id.is_some()),
            "scatter 点 id 全接线"
        );
    }

    #[test]
    fn test_line_enter_draw_on_truncates_path() {
        let mut s = session_mark("line");
        let early = s.render(0.3).unwrap();
        // 淡入相位在 [0, 0.15] — 采样点必须落在窗口内才有半透明
        let fade_phase = s.render(0.05).unwrap();
        let steady = s.render(1.0).unwrap();
        let seg_count = |r: &WitRenderResult| -> usize {
            data_layer(r)
                .commands
                .iter()
                .filter(|c| c.cmd_type == "path")
                .map(|c| c.params.len() / 3) // MoveTo/LineTo = 3 参数/段
                .sum()
        };
        assert!(seg_count(&early) < seg_count(&steady), "draw-on 应截断折线");
        // 入场中 stroke 带 alpha(淡入相位)
        let stroke_alpha = |r: &WitRenderResult| {
            data_layer(r)
                .commands
                .iter()
                .find(|c| c.cmd_type == "path")
                .and_then(|c| c.stroke.as_ref())
                .and_then(|p| match p {
                    WitPaint::Solid(c) => deneb_core::Rgba::parse(c).map(|x| x.a),
                    _ => None,
                })
                .unwrap_or(1.0)
        };
        assert!(stroke_alpha(&fade_phase) < 0.999, "淡入窗口内折线半透明");
        assert!(
            (stroke_alpha(&early) - 1.0).abs() < 1e-9,
            "淡出窗口后(draw-on 中段)满色"
        );
        assert!((stroke_alpha(&steady) - 1.0).abs() < 1e-9, "稳态满色");
    }

    #[test]
    fn test_non_bar_state_hover_and_dim() {
        // apply_state 推广:pie hover 提亮 + 选中置灰/outline
        let mut s = session_mark("pie");
        s.render(1.0).unwrap();
        s.set_state(WitInteractionState {
            hovered: Some(0),
            selected: vec![1],
            ..Default::default()
        });
        let r = s.render(1.0).unwrap();
        let arcs: Vec<&WitDrawCmd> = data_layer(&r)
            .commands
            .iter()
            .filter(|c| c.cmd_type == "arc")
            .collect();
        assert!(arcs.len() >= 2);
        // hover(index 0):提亮输出 rgba
        assert!(
            matches!(&arcs[0].fill, Some(WitPaint::Solid(c)) if c.starts_with("rgba")),
            "hover 扇形提亮: {:?}",
            arcs[0].fill
        );
        // 选中(index 1):outline stroke
        assert!(arcs[1].stroke.is_some(), "选中扇形 outline");
        // 非选中(index 2):置灰 0.32
        if let Some(untouched) = arcs.get(2) {
            assert!(
                matches!(&untouched.fill, Some(WitPaint::Solid(c)) if deneb_core::Rgba::parse(c).map(|p| (p.a - 0.32).abs() < 0.01).unwrap_or(false)),
                "非选中扇形置灰: {:?}",
                untouched.fill
            );
        }
    }

    #[test]
    fn test_histogram_enter_grows_from_baseline() {
        let mut s = session_mark("histogram");
        let early = s.render(0.2).unwrap();
        let steady = s.render(1.0).unwrap();
        let bottom_of = |r: &WitRenderResult| -> Vec<f64> {
            data_layer(r)
                .commands
                .iter()
                .filter(|c| c.cmd_type == "rect")
                .map(|c| c.params[1] + c.params[3]) // y + h
                .collect()
        };
        let (e, f) = (bottom_of(&early), bottom_of(&steady));
        assert_eq!(e.len(), f.len());
        // 底边锚定:y+h 恒定
        for (a, b) in e.iter().zip(&f) {
            assert!((a - b).abs() < 1e-6, "柱底边锚定: {a} vs {b}");
        }
        // 早期高度更小
        let h_of = |r: &WitRenderResult| -> f64 {
            data_layer(r)
                .commands
                .iter()
                .filter(|c| c.cmd_type == "rect")
                .map(|c| c.params[3])
                .sum()
        };
        assert!(h_of(&early) < h_of(&steady));
    }

    #[test]
    fn test_enabled_animation_attaches_tier2_loop() {
        // 对照:未禁用的单系列 bar 附着峰值呼吸(宿主 Continue 的依据)
        let mut s = session_with_data();
        let r = s.render(1.0).unwrap();
        assert!(
            r.layers
                .iter()
                .any(|l| l.commands.iter().any(|c| !c.anims.is_empty())),
            "single-series bar should carry peak-emphasis anim-desc"
        );
    }

    // ---- v5 样式面:会话端到端 ----

    #[test]
    fn test_v5_grid_dash_from_theme_reaches_grid_layer() {
        let theme = WitTheme {
            palette: vec!["#ff0000".to_string()],
            background: "#ffffff".to_string(),
            foreground: "#333333".to_string(),
            grid: "#e0e0e0".to_string(),
            axis: "#333333".to_string(),
            title_color: "#333333".to_string(),
            focus_color: None,
            hover_color: None,
            font_family: "TestFont".to_string(),
            base_font_size: 14.0,
            title_font_size: 18.0,
            label_font_size: 12.0,
            tick_font_size: 11.0,
            margin: (20.0, 20.0, 30.0, 40.0),
            grid_dash: Some(vec![6.0, 4.0]),
        };
        let mut s = ChartSession::new(bar_spec(400.0, 300.0), Some(theme)).unwrap();
        s.update_data(b"category,value\nA,10\nB,20\nC,15", "csv")
            .unwrap();
        let r = s.render(1.0).unwrap();
        let grid = r.layers.iter().find(|l| l.kind == "grid").unwrap();
        assert!(!grid.commands.is_empty(), "grid 层应有指令");
        assert!(
            grid.commands
                .iter()
                .all(|c| c.dash.as_deref() == Some(&[6.0, 4.0][..])),
            "主题 grid-dash 应传导至全部网格线"
        );
    }

    #[test]
    fn test_v5_series_style_and_reference_lines_end_to_end() {
        let spec = WitChartSpec {
            mark: "bar".to_string(),
            x_field: "category".to_string(),
            y_field: "value".to_string(),
            color_field: None,
            open_field: None,
            high_field: None,
            low_field: None,
            close_field: None,
            theta_field: None,
            size_field: None,
            width: 400.0,
            height: 300.0,
            title: None,
            animation: Some(WitAnimationConfig {
                disable: true,
                ..Default::default()
            }),
            series_style: vec![WitSeriesStyle {
                field_value: "*".to_string(),
                color: Some("#aa0000".to_string()),
                stroke_width: None,
                dash: None,
                pattern: Some(WitFillPattern::Hatch),
                fill_opacity: None,
                pattern_cap: None,
                point: None,
                pattern_color: None,
                pattern_spacing: None,
                fill_gradient: None,
            }],
            reference_lines: vec![WitReferenceLine {
                axis: WitReferenceAxis::Y,
                value: WitReferenceValue::Number(15.0),
                style: WitReferenceLineStyle::Dashed,
                color: None,
                label: Some("target".to_string()),
            }],
            axis_config: None,
            value_labels: None,
            bar_radius: None,
            margin: None,
            legend: None,
            font_size: None,
            live: None,
            interpolate: None,
            bar_mode: None,
            ..Default::default()
        };
        let mut s = ChartSession::new(spec, None).unwrap();
        s.update_data(b"category,value\nA,10\nB,20\nC,15", "csv")
            .unwrap();
        let r = s.render(1.0).unwrap();

        // 数据层:每柱 hatch path + 淡底 rect,id 锚定 rect
        let data = r.layers.iter().find(|l| l.kind == "data").unwrap();
        let hatch_paths = data
            .commands
            .iter()
            .filter(|c| c.cmd_type == "path")
            .count();
        let rects = data
            .commands
            .iter()
            .filter(|c| c.cmd_type == "rect")
            .count();
        assert_eq!(hatch_paths, 3, "每柱一条 hatch path");
        assert_eq!(rects, 3, "每柱一个淡底 rect");
        assert!(
            data.commands
                .iter()
                .all(|c| c.id.is_some() == (c.cmd_type == "rect")),
            "命令身份只锚定 rect(id = 命中区索引),hatch path id=None"
        );

        // Annotation 层:dashed 参考线 + label
        let annotation = r.layers.iter().find(|l| l.kind == "annotation").unwrap();
        assert_eq!(annotation.commands.len(), 2, "横线 + label");
        assert!(annotation
            .commands
            .iter()
            .any(|c| c.dash.as_deref() == Some(&[6.0, 4.0][..])));

        // hit-regions 只含柱体(参考线非交互件)
        assert_eq!(s.hit_regions().len(), 3);
    }

    #[test]
    fn test_v5_axis_config_y_right_and_format() {
        let spec = WitChartSpec {
            mark: "bar".to_string(),
            x_field: "category".to_string(),
            y_field: "value".to_string(),
            color_field: None,
            open_field: None,
            high_field: None,
            low_field: None,
            close_field: None,
            theta_field: None,
            size_field: None,
            width: 400.0,
            height: 300.0,
            title: None,
            animation: Some(WitAnimationConfig {
                disable: true,
                ..Default::default()
            }),
            series_style: Vec::new(),
            reference_lines: Vec::new(),
            axis_config: Some(WitAxisConfig {
                x: None,
                y: Some(WitAxisStyle {
                    show: None,
                    position: Some(WitAxisPosition::Right),
                    format: Some("{} KPA".to_string()),
                    max: None,
                    nice: None,
                    number_format: None,
                    title: None,
                    band_padding: None,
                    values: None,
                    group_padding: None,
                    tick_count: None,
                    label_rotate: None,
                    time_format: None,
                    unit: None,
                }),
                grid: None,
            }),
            value_labels: None,
            bar_radius: None,
            margin: None,
            legend: None,
            font_size: None,
            live: None,
            interpolate: None,
            bar_mode: None,
            ..Default::default()
        };
        let mut s = ChartSession::new(spec, None).unwrap();
        s.update_data(b"category,value\nA,10\nB,20", "csv").unwrap();
        let r = s.render(1.0).unwrap();

        // 右轴:轴标签出现在 plot 右缘附近(x > 宽度中点),模板后缀生效
        let axis = r.layers.iter().find(|l| l.kind == "axis").unwrap();
        let labels: Vec<&WitDrawCmd> = axis
            .commands
            .iter()
            .filter(|c| {
                c.text_content
                    .as_deref()
                    .map(|t| t.ends_with(" KPA"))
                    .unwrap_or(false)
            })
            .collect();
        assert!(!labels.is_empty(), "format 模板应生效");
        assert!(
            labels.iter().all(|c| c.params[0] > 200.0),
            "右轴标签在右半区: {:?}",
            labels.iter().map(|c| c.params[0]).collect::<Vec<_>>()
        );
    }

    // ---- v5 标注/布局面 ----

    #[test]
    fn test_v5_value_labels_bubble_in_annotation_not_hit_regions() {
        let mut spec = bar_spec(400.0, 300.0);
        spec.animation = Some(WitAnimationConfig {
            disable: true,
            ..Default::default()
        });
        spec.value_labels = Some(WitValueLabelsConfig {
            bubble: true,
            color: Some("#aa0000".to_string()),
            format: Some("${}".to_string()),
            font_size: Some(11.0),
            padding: None,
            only: None,
        });
        let mut s = ChartSession::new(spec, None).unwrap();
        s.update_data(b"category,value\nA,10\nB,20\nC,15", "csv")
            .unwrap();
        let r = s.render(1.0).unwrap();

        // Annotation 层:每柱 气泡 rect + 文字(共 6 条)
        let annotation = r.layers.iter().find(|l| l.kind == "annotation").unwrap();
        let rects = annotation
            .commands
            .iter()
            .filter(|c| c.cmd_type == "rect")
            .count();
        let texts: Vec<&WitDrawCmd> = annotation
            .commands
            .iter()
            .filter(|c| c.cmd_type == "text")
            .collect();
        assert_eq!(rects, 3, "每柱一个气泡底");
        assert_eq!(texts.len(), 3, "每柱一条数值标注");
        assert!(
            texts.iter().all(|c| matches!(
                c.text_content.as_deref(),
                Some("$10") | Some("$20") | Some("$15")
            )),
            "format 模板应生效: {:?}",
            texts
                .iter()
                .map(|c| c.text_content.clone())
                .collect::<Vec<_>>()
        );
        // 气泡命令不携带命令身份(非交互件)
        assert!(annotation.commands.iter().all(|c| c.id.is_none()));
        // hit-regions 只含柱体(标注不入命中区)
        assert_eq!(s.hit_regions().len(), 3);
    }

    #[test]
    fn test_v5_bar_radius_override() {
        let mut spec = bar_spec(400.0, 300.0);
        spec.animation = Some(WitAnimationConfig {
            disable: true,
            ..Default::default()
        });
        spec.bar_radius = Some(9.0);
        let mut s = ChartSession::new(spec, None).unwrap();
        s.update_data(b"category,value\nA,10\nB,20\nC,15", "csv")
            .unwrap();
        let r = s.render(1.0).unwrap();
        let data = r.layers.iter().find(|l| l.kind == "data").unwrap();
        let radii: Vec<f64> = data
            .commands
            .iter()
            .filter(|c| c.cmd_type == "rect")
            .filter_map(|c| c.corner_radius)
            .collect();
        assert_eq!(radii.len(), 3);
        assert!(
            radii.iter().all(|r| (*r - 9.0).abs() < 1e-9),
            "柱圆角覆盖生效: {:?}",
            radii
        );
    }

    #[test]
    fn test_v5_margin_override_shrinks_plot_area() {
        let mut spec = bar_spec(400.0, 300.0);
        spec.animation = Some(WitAnimationConfig {
            disable: true,
            ..Default::default()
        });
        spec.margin = Some((2.0, 2.0, 2.0, 2.0));
        let mut s = ChartSession::new(spec, None).unwrap();
        s.update_data(b"category,value\nA,10\nB,20\nC,15", "csv")
            .unwrap();
        let r = s.render(1.0).unwrap();
        let data = r.layers.iter().find(|l| l.kind == "data").unwrap();
        // 主题默认 margin.left = 50 → 覆盖 2 后 plot 左缘 ≈ 2(band scale
        // 内部留 ~20px 类目内边距,首柱起点 ≈ 22);默认 margin 下首柱 ≥ 60
        let min_x = data
            .commands
            .iter()
            .filter(|c| c.cmd_type == "rect")
            .map(|c| c.params[0])
            .fold(f64::INFINITY, f64::min);
        assert!(
            min_x < 32.0,
            "极小 margin 不被主题默认吃掉: first bar x = {min_x}"
        );
    }

    #[test]
    fn test_v5_font_size_override_reaches_axis_labels() {
        let mut spec = bar_spec(400.0, 300.0);
        spec.animation = Some(WitAnimationConfig {
            disable: true,
            ..Default::default()
        });
        spec.font_size = Some(7.0);
        let mut s = ChartSession::new(spec, None).unwrap();
        s.update_data(b"category,value\nA,10\nB,20\nC,15", "csv")
            .unwrap();
        let r = s.render(1.0).unwrap();
        let axis = r.layers.iter().find(|l| l.kind == "axis").unwrap();
        let tick_fonts: Vec<f64> = axis
            .commands
            .iter()
            .filter(|c| c.cmd_type == "text")
            .map(|c| c.params[2])
            .collect();
        assert!(!tick_fonts.is_empty());
        assert!(
            tick_fonts.iter().all(|f| (*f - 7.0).abs() < 1e-9),
            "轴刻度字号覆盖生效: {:?}",
            tick_fonts
        );
    }

    #[test]
    fn test_v5_live_update_data_does_not_replay_enter() {
        let mut spec = bar_spec(400.0, 300.0);
        spec.live = Some(true);
        let mut s = ChartSession::new(spec, None).unwrap();
        s.update_data(b"category,value\nA,10\nB,20\nC,15", "csv")
            .unwrap();
        s.render(1.0).unwrap(); // 入场完成 → 稳态

        // 实时推送:同类别同值域只换数值(静态层逐字节不变 → dirty=false)
        s.update_data(b"category,value\nA,5\nB,20\nC,12", "csv")
            .unwrap();
        let mid = s.render(0.2).unwrap();
        let full = s.render(1.0).unwrap();

        let layer_height = |r: &WitRenderResult| -> f64 {
            r.layers
                .iter()
                .find(|l| l.kind == "data")
                .unwrap()
                .commands
                .iter()
                .map(|c| c.params[3])
                .sum()
        };
        assert!(
            (layer_height(&mid) - layer_height(&full)).abs() < 1e-6,
            "live 更新不重播入场:t=0.2 即稳态几何 ({} vs {})",
            layer_height(&mid),
            layer_height(&full)
        );
        // 静态层未变化 → dirty=false(无 grid/axis/title 淡入重放)
        for l in &mid.layers {
            if matches!(l.kind.as_str(), "grid" | "axis" | "title" | "background") {
                assert!(!l.dirty, "{} live 更新不应翻脏", l.kind);
            }
        }
        // 命中区随新数值刷新(行数不变)
        assert_eq!(s.hit_regions().len(), 3);
    }

    #[test]
    fn test_v5_grid_show_false_hides_grid_layer() {
        let mut spec = bar_spec(400.0, 300.0);
        spec.animation = Some(WitAnimationConfig {
            disable: true,
            ..Default::default()
        });
        spec.axis_config = Some(WitAxisConfig {
            x: None,
            y: None,
            grid: Some(WitGridStyle {
                show: Some(false),
                ..Default::default()
            }),
        });
        let mut s = ChartSession::new(spec, None).unwrap();
        s.update_data(b"category,value\nA,10\nB,20\nC,15", "csv")
            .unwrap();
        let r = s.render(1.0).unwrap();
        let grid = r.layers.iter().find(|l| l.kind == "grid").unwrap();
        assert!(grid.commands.is_empty(), "grid.show=false 应全隐网格线");
        // 轴件照常(显隐独立)
        let axis = r.layers.iter().find(|l| l.kind == "axis").unwrap();
        assert!(!axis.commands.is_empty());
    }

    /// 每轴网格词表(grid-style.x/y):轴显式声明恒胜全局 show——
    /// `show:false + y:true` = 只留 y 横线(参考「只留水平网格」场景面的
    /// 正道表达);x:true + y:false = 只留竖线(line 双向图)。
    #[test]
    fn test_grid_per_axis_visibility_matrix() {
        let data = b"category,value\nA,10\nB,20\nC,15";
        let spec_with_grid = |grid: WitGridStyle| {
            let mut spec = bar_spec(400.0, 300.0);
            spec.animation = Some(WitAnimationConfig {
                disable: true,
                ..Default::default()
            });
            spec.axis_config = Some(WitAxisConfig {
                x: None,
                y: None,
                grid: Some(grid),
            });
            let mut s = ChartSession::new(spec, None).unwrap();
            s.update_data(data, "csv").unwrap();
            s.render(1.0).unwrap()
        };
        // path params 编码:[0, x, y, 1, x, y](MoveTo+LineTo;lib.rs 逐段拼接)。
        let lines_of = |r: &crate::wit_types::WitRenderResult| -> Vec<(f64, f64, f64, f64)> {
            r.layers
                .iter()
                .find(|l| l.kind == "grid")
                .unwrap()
                .commands
                .iter()
                .filter_map(|c| {
                    if c.cmd_type != "path" || c.params.len() != 6 {
                        return None;
                    }
                    let p = &c.params;
                    let (x0, y0, x1, y1) = (p[1], p[2], p[4], p[5]);
                    Some((x0, y0, x1, y1))
                })
                .collect()
        };
        let count_h = |r: &crate::wit_types::WitRenderResult| {
            lines_of(r).iter().filter(|(_, y0, _, y1)| y0 == y1).count()
        };
        let count_v = |r: &crate::wit_types::WitRenderResult| {
            lines_of(r).iter().filter(|(x0, _, x1, _)| x0 == x1).count()
        };

        // 基线:缺省(bar 直角图)只有 y 横线、零竖线。
        let base = spec_with_grid(WitGridStyle::default());
        assert!(count_h(&base) > 0, "缺省网格必有 y 横线");
        assert_eq!(count_v(&base), 0, "bar 缺省无 x 竖线");

        // show:false + y:true → 只留 y 横线(全局关、y 轴声明恒胜)。
        let keep_y = spec_with_grid(WitGridStyle {
            show: Some(false),
            y: Some(true),
            ..Default::default()
        });
        assert!(count_h(&keep_y) > 0, "y 轴显式 true 必须胜全局 false");
        // show:false 全关(对照——轴未声明随全局)。
        let all_off = spec_with_grid(WitGridStyle {
            show: Some(false),
            ..Default::default()
        });
        assert_eq!(count_h(&all_off), 0, "全局 false 且轴未声明 = 全隐横线");

        // line 双向图:x:true + y:false = 只留竖线(x 轴声明胜全局缺省档)。
        let mut line_spec = bar_spec(400.0, 300.0);
        line_spec.mark = "line".to_string();
        line_spec.x_field = "value".to_string();
        line_spec.title = Some("line".to_string());
        line_spec.animation = Some(WitAnimationConfig {
            disable: true,
            ..Default::default()
        });
        line_spec.axis_config = Some(WitAxisConfig {
            x: None,
            y: None,
            grid: Some(WitGridStyle {
                x: Some(true),
                y: Some(false),
                ..Default::default()
            }),
        });
        let mut s = ChartSession::new(line_spec, None).unwrap();
        s.update_data(b"category,value\nA,10\nB,20\nC,15", "csv")
            .unwrap();
        let line_r = s.render(1.0).unwrap();
        assert!(count_v(&line_r) > 0, "x 轴网格竖线必须在场");
        assert_eq!(count_h(&line_r), 0, "y:false 必须隐横线");
    }

    #[test]
    fn test_v5_legend_override_matrix() {
        // legend: Some(false) → 多系列也恒隐;Some(true) → 单系列恒显(line 消费)
        let data = b"x,value,series\n0,10,X\n0,15,Y\n1,20,X\n1,25,Y";
        let base = |legend: Option<bool>| WitChartSpec {
            mark: "line".to_string(),
            x_field: "x".to_string(),
            y_field: "value".to_string(),
            color_field: Some("series".to_string()),
            open_field: None,
            high_field: None,
            low_field: None,
            close_field: None,
            theta_field: None,
            size_field: None,
            width: 400.0,
            height: 300.0,
            title: None,
            animation: Some(WitAnimationConfig {
                disable: true,
                ..Default::default()
            }),
            series_style: Vec::new(),
            reference_lines: Vec::new(),
            axis_config: None,
            value_labels: None,
            bar_radius: None,
            margin: None,
            legend,
            font_size: None,
            live: None,
            interpolate: None,
            bar_mode: None,
            ..Default::default()
        };

        let mut s = ChartSession::new(base(Some(false)), None).unwrap();
        s.update_data(data, "csv").unwrap();
        let r = s.render(1.0).unwrap();
        assert!(
            !r.layers
                .iter()
                .any(|l| l.kind == "legend" && !l.commands.is_empty()),
            "legend=Some(false) 恒隐"
        );

        let mut single = base(None);
        single.color_field = None;
        single.legend = Some(true);
        let mut s2 = ChartSession::new(single, None).unwrap();
        s2.update_data(b"x,value\n0,10\n1,20", "csv").unwrap();
        let r2 = s2.render(1.0).unwrap();
        assert!(
            r2.layers
                .iter()
                .any(|l| l.kind == "legend" && !l.commands.is_empty()),
            "legend=Some(true) 单系列恒显"
        );

        // 缺省(None):多系列自动显示(既有语义回归)
        let mut s3 = ChartSession::new(base(None), None).unwrap();
        s3.update_data(data, "csv").unwrap();
        let r3 = s3.render(1.0).unwrap();
        assert!(r3
            .layers
            .iter()
            .any(|l| l.kind == "legend" && !l.commands.is_empty()));
    }
    #[test]
    fn test_update_spec_transition_blends_old_and_new_marks() {
        let mut spec = bar_spec(400.0, 300.0);
        spec.key_field = Some("category".into());
        spec.transition = Some(WitTransitionConfig {
            kind: WitTransitionKind::Morph,
            duration_ms: Some(300),
            easing: Some("linear".into()),
            stagger_ms: Some(0.0),
            match_kind: Some(WitMatchKind::Key),
        });
        let mut s = ChartSession::new(spec.clone(), None).unwrap();
        s.update_data(b"category,value\nA,10\nB,20\nC,15", "csv")
            .unwrap();
        let start = s.render(1.0).unwrap();
        let data_types = |r: &WitRenderResult| -> Vec<String> {
            r.layers
                .iter()
                .filter(|l| l.kind == "data")
                .flat_map(|l| l.commands.iter())
                .map(|c| c.cmd_type.clone())
                .collect()
        };
        assert!(data_types(&start).iter().any(|t| t == "rect"));

        let mut scatter = spec.clone();
        scatter.mark = "scatter".into();
        s.update_spec(scatter).unwrap();
        let at0 = s.render(0.0).unwrap();
        let mid = s.render(0.5).unwrap();
        let at1 = s.render(1.0).unwrap();
        assert!(
            data_types(&at0).iter().any(|t| t == "rect"),
            "{:?}",
            data_types(&at0)
        );
        assert!(
            data_types(&mid)
                .iter()
                .any(|t| t == "path" || t == "circle" || t == "rect"),
            "{:?}",
            data_types(&mid)
        );
        assert!(
            data_types(&at1).iter().any(|t| t == "circle"),
            "{:?}",
            data_types(&at1)
        );
        assert!(
            at1.part_regions.iter().any(|p| p.kind == "axis-x"),
            "part regions carried on render"
        );

        // update_spec + update_data in same beat preserves the old chart snapshot
        let mut s2 = ChartSession::new(spec.clone(), None).unwrap();
        s2.update_data(b"category,value\nA,10\nB,20\nC,15", "csv")
            .unwrap();
        s2.render(1.0).unwrap();
        let mut pie = spec.clone();
        pie.mark = "pie".into();
        pie.theta_field = Some("value".into());
        s2.update_spec(pie).unwrap();
        s2.update_data(b"category,value\nA,30\nB,10\nC,20", "csv")
            .unwrap();
        let p0 = s2.render(0.0).unwrap();
        let p1 = s2.render(1.0).unwrap();
        assert!(
            data_types(&p0).iter().any(|t| t == "rect"),
            "from old bar: {:?}",
            data_types(&p0)
        );
        assert!(
            data_types(&p1).iter().any(|t| t == "arc"),
            "to new pie: {:?}",
            data_types(&p1)
        );
    }

    #[test]
    fn test_parts_tooltip_viewport_and_preset_session() {
        let mut spec = bar_spec(400.0, 300.0);
        spec.preset = Some("rung-bars".into());
        spec.mark = String::new();
        spec.tooltip = Some(WitTooltipConfig {
            trigger: WitTooltipTrigger::Axis,
            title: Some("{x}".into()),
            rows: Vec::new(),
            value_format: Some(",.0f".into()),
            share: true,
            path: None,
        });
        spec.parts = Some(WitChartParts {
            title: Some(WitPartToggle { show: false }),
            grid: Some(WitGridStyle {
                show: Some(false),
                ..Default::default()
            }),
            ..Default::default()
        });
        let mut s = ChartSession::new(spec, None).unwrap();
        s.update_data(b"category,value\nA,1000\nB,2000", "csv")
            .unwrap();
        let r = s.render(1.0).unwrap();
        assert!(r
            .part_regions
            .iter()
            .all(|p| p.kind != "title" && p.kind != "grid"));
        assert!(r
            .layers
            .iter()
            .all(|l| (l.kind != "title" && l.kind != "grid") || l.commands.is_empty()));
        let regions = s.hit_regions();
        let axis = regions
            .iter()
            .find(|x| x.part == "axis")
            .expect("axis band region");
        let tip = axis.tooltip.as_ref().expect("axis tooltip");
        assert_eq!(tip.title.as_deref(), Some("A"));
        assert_eq!(tip.rows.len(), 1);
        assert!(tip.rows[0].value.contains("1,000"), "{:?}", tip.rows);
        assert!(axis.bounds_h > 100.0);

        // hidden series + viewport filter rows through effective_table
        let mut s2 = ChartSession::new(
            {
                let mut b = bar_spec(400.0, 300.0);
                b.color_field = Some("series".into());
                b
            },
            None,
        )
        .unwrap();
        s2.update_data(
            b"category,value,series\nA,10,x\nB,20,y\nC,15,x\nD,25,y",
            "csv",
        )
        .unwrap();
        s2.render(1.0).unwrap();
        s2.set_state(WitInteractionState {
            hidden_series: vec!["y".into()],
            ..Default::default()
        });
        s2.render(1.0).unwrap();
        let hidden_hits = s2.hit_regions();
        assert!(hidden_hits.iter().all(|h| h
            .datum_fields
            .iter()
            .all(|f| f.value != WitFieldValue::Text("y".into()))));

        s2.set_state(WitInteractionState {
            viewport: Some(WitViewport {
                x_min: 0.0,
                x_max: 0.5,
                y_min: 0.0,
                y_max: 1.0,
            }),
            ..Default::default()
        });
        s2.render(1.0).unwrap();
        let vp_hits = s2.hit_regions();
        assert!(vp_hits.len() < regions.len() + hidden_hits.len() + 5);
    }

    #[test]
    fn test_tooltip_validation_rejects_unknown_field_and_format() {
        let mut spec = bar_spec(400.0, 300.0);
        spec.tooltip = Some(WitTooltipConfig {
            trigger: WitTooltipTrigger::Item,
            title: Some("{missing}".into()),
            rows: Vec::new(),
            value_format: None,
            share: false,
            path: None,
        });
        let mut s = ChartSession::new(spec, None).unwrap();
        let err = s.update_data(b"category,value\nA,1", "csv").unwrap_err();
        assert!(err.contains("missing"), "{err}");

        let mut spec2 = bar_spec(400.0, 300.0);
        spec2.tooltip = Some(WitTooltipConfig {
            trigger: WitTooltipTrigger::Item,
            title: None,
            rows: Vec::new(),
            value_format: Some("%%f".into()),
            share: false,
            path: None,
        });
        let mut s2 = ChartSession::new(spec2, None).unwrap();
        let err = s2.update_data(b"category,value\nA,1", "csv").unwrap_err();
        assert!(err.contains("format"), "{err}");
    }

    #[test]
    fn test_preset_unknown_is_structured_error() {
        let mut spec = bar_spec(400.0, 300.0);
        spec.preset = Some("nope".into());
        let err = match ChartSession::new(spec, None) {
            Ok(_) => panic!("unknown preset must fail"),
            Err(e) => e,
        };
        assert!(err.contains("rung-bars"), "{err}");
    }

    #[test]
    fn test_composite_bar_line_layers_and_right_axis() {
        let mut spec = bar_spec(400.0, 300.0);
        spec.tooltip = Some(WitTooltipConfig {
            trigger: WitTooltipTrigger::Axis,
            title: Some("{x}".into()),
            rows: Vec::new(),
            value_format: None,
            share: false,
            path: None,
        });
        spec.layers = vec![WitChartLayer {
            key: "margin".into(),
            mark: "line".into(),
            y_field: Some("margin".into()),
            color_field: None,
            series_style: vec![WitSeriesStyle {
                field_value: "*".into(),
                color: Some("#d9480f".into()),
                stroke_width: Some(2.5),
                dash: None,
                pattern: None,
                fill_opacity: None,
                pattern_cap: None,
                point: Some(true),
                pattern_color: None,
                pattern_spacing: None,
                fill_gradient: None,
            }],
            axis: Some(WitAxisStyle {
                position: Some(WitAxisPosition::Right),
                title: Some("Margin".into()),
                ..Default::default()
            }),
            value_labels: None,
            interpolate: None,
            tooltip_label: Some("Margin".into()),
            ..Default::default()
        }];
        let mut s = ChartSession::new(spec, None).unwrap();
        s.update_data(
            b"category,value,margin\nA,100,0.12\nB,180,0.18\nC,140,0.15",
            "csv",
        )
        .unwrap();
        let r = s.render(1.0).unwrap();
        let data_types: Vec<String> = r
            .layers
            .iter()
            .filter(|l| l.kind == "data")
            .flat_map(|l| l.commands.iter())
            .map(|c| c.cmd_type.clone())
            .collect();
        assert!(data_types.iter().any(|t| t == "rect"), "{data_types:?}");
        assert!(
            data_types.iter().any(|t| t == "path" || t == "circle"),
            "{data_types:?}"
        );
        assert!(
            r.part_regions.iter().any(|p| p.kind == "axis-y-right"),
            "{:?}",
            r.part_regions.iter().map(|p| &p.kind).collect::<Vec<_>>()
        );
        let axis_layer = r.layers.iter().find(|l| l.kind == "axis").unwrap();
        let has_right_title = axis_layer.commands.iter().any(|c| {
            c.cmd_type == "text"
                && c.text_content
                    .as_deref()
                    .is_some_and(|t| t.contains("Margin"))
        });
        assert!(has_right_title, "right axis title drawn");
        let legend_layer = r.layers.iter().find(|l| l.kind == "legend").unwrap();
        assert!(
            legend_layer
                .commands
                .iter()
                .any(|c| { c.cmd_type == "text" && c.text_content.as_deref() == Some("Margin") }),
            "combined legend includes layer label"
        );
        let axis = s
            .hit_regions()
            .into_iter()
            .find(|h| h.part == "axis")
            .expect("axis band");
        let tip = axis.tooltip.expect("axis tooltip");
        assert!(
            tip.rows.iter().any(|row| row.label == "Margin"),
            "{:?}",
            tip.rows
        );

        // 多个右轴层与不支持叠加的 mark 明确拒绝
        let mut dup = bar_spec(400.0, 300.0);
        let layer = WitChartLayer {
            key: "l".into(),
            mark: "line".into(),
            axis: Some(WitAxisStyle {
                position: Some(WitAxisPosition::Right),
                ..Default::default()
            }),
            ..Default::default()
        };
        dup.layers = vec![
            layer.clone(),
            WitChartLayer {
                key: "l2".into(),
                ..layer
            },
        ];
        match ChartSession::new(dup, None) {
            Ok(_) => panic!("duplicate right-axis layers must be rejected"),
            Err(err) => assert!(err.contains("right-axis"), "{err}"),
        }

        let mut bad_mark = bar_spec(400.0, 300.0);
        bad_mark.layers = vec![WitChartLayer {
            key: "pie".into(),
            mark: "pie".into(),
            ..Default::default()
        }];
        assert!(ChartSession::new(bad_mark, None).is_err());
    }

    #[test]
    fn test_composite_left_axis_shares_domain_and_animates() {
        let mut spec = bar_spec(400.0, 300.0);
        spec.layers = vec![WitChartLayer {
            key: "target".into(),
            mark: "line".into(),
            y_field: Some("target".into()),
            tooltip_label: Some("Target".into()),
            ..Default::default()
        }];
        let mut s = ChartSession::new(spec, None).unwrap();
        s.update_data(b"category,value,target\nA,10,15\nB,25,20\nC,15,22", "csv")
            .unwrap();
        let r0 = s.render(0.0).unwrap();
        let r1 = s.render(1.0).unwrap();
        let axis = r1.layers.iter().find(|l| l.kind == "axis").unwrap();
        let labels: Vec<String> = axis
            .commands
            .iter()
            .filter(|c| c.cmd_type == "text")
            .filter_map(|c| c.text_content.clone())
            .collect();
        assert!(
            labels.iter().any(|l| l == "25" || l == "30"),
            "shared domain covers line max 25: {labels:?}"
        );
        let data_count = |r: &WitRenderResult| {
            r.layers
                .iter()
                .filter(|l| l.kind == "data")
                .map(|l| l.commands.len())
                .sum::<usize>()
        };
        assert!(data_count(&r1) > 0);
        assert!(data_count(&r0) > 0);
        assert!(r1.part_regions.iter().all(|p| p.kind != "axis-y-right"));
    }

    #[test]
    fn test_palette_extends_adaptively_beyond_declared_anchors() {
        let theme = WitTheme {
            palette: vec!["#111111".into(), "#222222".into(), "#333333".into()],
            background: "#ffffff".into(),
            foreground: "#333333".into(),
            grid: "#e0e0e0".into(),
            axis: "#333333".into(),
            title_color: "#333333".into(),
            focus_color: None,
            hover_color: None,
            font_family: "sans-serif".into(),
            base_font_size: 14.0,
            title_font_size: 16.0,
            label_font_size: 12.0,
            tick_font_size: 12.0,
            margin: (30.0, 20.0, 40.0, 50.0),
            grid_dash: None,
        };
        let mut s = ChartSession::new(bar_spec(400.0, 300.0), Some(theme)).unwrap();
        s.update_data(
            b"category,value
A,10
B,20
C,15
D,25
E,18",
            "csv",
        )
        .unwrap();
        let r = s.render(1.0).unwrap();
        let data = r.layers.iter().find(|l| l.kind == "data").unwrap();
        let fills: Vec<String> = data
            .commands
            .iter()
            .filter(|c| c.cmd_type == "rect")
            .filter_map(|c| match &c.fill {
                Some(WitPaint::Solid(col)) => Some(col.clone()),
                _ => None,
            })
            .collect();
        assert!(fills.len() >= 5, "{fills:?}");
        assert_eq!(fills[0], "#111111");
        assert_eq!(fills[1], "#222222");
        assert_eq!(fills[2], "#333333");
        assert_ne!(fills[3], fills[0], "第四项不得回绕同色: {fills:?}");
        assert_ne!(fills[4], fills[1], "第五项不得回绕同色: {fills:?}");
        let mut uniq = fills[..5].to_vec();
        uniq.sort();
        uniq.dedup();
        assert_eq!(uniq.len(), 5, "5 个类别应有 5 个互异颜色: {fills:?}");
    }

    #[test]
    fn test_annotations_render_and_annotation_hits_carry_metadata() {
        let mut spec = bar_spec(400.0, 300.0);
        spec.annotations = vec![
            WitChartAnnotation {
                kind: "line".into(),
                axis: Some("y".into()),
                value: Some(15.0),
                text: Some("SLA".into()),
                id: Some("sla".into()),
                ..Default::default()
            },
            WitChartAnnotation {
                kind: "band".into(),
                axis: Some("y".into()),
                value: Some(5.0),
                value_to: Some(18.0),
                text: Some("zone".into()),
                ..Default::default()
            },
            WitChartAnnotation {
                kind: "line".into(),
                axis: Some("x".into()),
                category: Some("B".into()),
                text: Some("Focus".into()),
                id: Some("focus-line".into()),
                ..Default::default()
            },
            WitChartAnnotation {
                kind: "callout".into(),
                category: Some("C".into()),
                y: Some(15.0),
                text: Some("Peak".into()),
                ..Default::default()
            },
        ];
        let mut s = ChartSession::new(spec, None).unwrap();
        s.update_data(b"category,value\nA,10\nB,20\nC,15", "csv")
            .unwrap();
        let r = s.render(1.0).unwrap();
        let ann = r
            .layers
            .iter()
            .find(|l| l.kind == "annotation")
            .expect("annotation layer");
        let texts: Vec<String> = ann
            .commands
            .iter()
            .filter_map(|c| c.text_content.clone())
            .collect();
        for expected in ["SLA", "zone", "Focus", "Peak"] {
            assert!(
                texts.iter().any(|t| t == expected),
                "{expected} missing in {texts:?}"
            );
        }
        assert!(ann.commands.iter().any(|c| c.cmd_type == "path"));
        assert!(ann.commands.iter().any(|c| c.cmd_type == "rect"));
        assert!(r.part_regions.iter().any(|p| p.kind == "annotations"));

        let hits = s.hit_regions();
        let sla = hits
            .iter()
            .find(|h| h.part == "annotation" && h.datum_key.as_deref() == Some("s:sla"))
            .expect("waterline hit region");
        assert!(sla
            .datum_fields
            .iter()
            .any(|f| f.name == "annotation_kind" && f.value == WitFieldValue::Text("line".into())));
        assert!(sla
            .datum_fields
            .iter()
            .any(|f| f.name == "annotation_text" && f.value == WitFieldValue::Text("SLA".into())));
        assert!(hits.iter().any(|h| h.part == "annotation"
            && h.datum_fields
                .iter()
                .any(|f| f.name == "annotation_text"
                    && f.value == WitFieldValue::Text("Peak".into()))));
    }

    #[test]
    fn test_heatmap_color_scale_threshold_and_missing_flow_through_wit() {
        let mut spec = WitChartSpec {
            mark: "heatmap".into(),
            x_field: "x".into(),
            y_field: "y".into(),
            color_field: Some("v".into()),
            width: 400.0,
            height: 300.0,
            ..Default::default()
        };
        spec.color_scale = Some(WitColorScaleConfig {
            kind: "threshold".into(),
            thresholds: vec![25.0, 50.0, 75.0],
            colors: vec![
                "#111111".into(),
                "#222222".into(),
                "#333333".into(),
                "#444444".into(),
            ],
            missing_color: Some("#eeeeee".into()),
            ..Default::default()
        });
        let mut s = ChartSession::new(spec, None).unwrap();
        s.update_data(
            br#"[{"x":"A","y":"R","v":10},{"x":"B","y":"R","v":30},{"x":"C","y":"R","v":55},{"x":"D","y":"R","v":80},{"x":"E","y":"R","v":null}]"#,
            "json",
        )
        .unwrap();
        let r = s.render(1.0).unwrap();
        let data = r.layers.iter().find(|l| l.kind == "data").unwrap();
        let fills: Vec<String> = data
            .commands
            .iter()
            .filter(|c| c.cmd_type == "rect")
            .filter_map(|c| match &c.fill {
                Some(WitPaint::Solid(color)) => Some(color.to_lowercase()),
                _ => None,
            })
            .collect();
        assert_eq!(
            fills,
            vec![
                "#111111".to_string(),
                "#222222".to_string(),
                "#333333".to_string(),
                "#444444".to_string(),
                "#eeeeee".to_string()
            ]
        );
    }

    #[test]
    fn test_band_and_errorbar_layers_composite_through_wit() {
        let mut spec = bar_spec(400.0, 300.0);
        spec.x_field = "week".into();
        spec.y_field = "value".into();
        spec.layers = vec![
            WitChartLayer {
                key: "band".into(),
                mark: "band".into(),
                y_field: Some("low".into()),
                y_field_to: Some("high".into()),
                ..Default::default()
            },
            WitChartLayer {
                key: "ci".into(),
                mark: "errorbar".into(),
                y_field: Some("low".into()),
                y_field_to: Some("high".into()),
                ..Default::default()
            },
        ];
        let mut s = ChartSession::new(spec, None).unwrap();
        s.update_data(b"week,value,low,high\nW1,2,1.5,2.5\nW2,3,2,4", "csv")
            .unwrap();
        let r = s.render(1.0).unwrap();
        let data = r.layers.iter().find(|l| l.kind == "data").unwrap();
        let rects = data
            .commands
            .iter()
            .filter(|c| c.cmd_type == "rect")
            .count();
        let paths = data
            .commands
            .iter()
            .filter(|c| c.cmd_type == "path")
            .count();
        assert_eq!(rects, 2, "base bars preserved");
        assert_eq!(paths, 7, "band ribbon + 2 rows × (whisker + 2 caps)");
        let hits = s.hit_regions();
        assert_eq!(
            hits.iter().filter(|h| h.part == "legend").count(),
            3,
            "base + band + errorbar legend items"
        );
        assert_eq!(
            hits.iter().filter(|h| h.part != "legend").count(),
            6,
            "2 bars + 2 band cells + 2 errorbar cells"
        );
    }

    #[test]
    fn test_external_state_filters_and_state_only_update_preserves_enter() {
        let mut s = ChartSession::new(
            WitChartSpec {
                color_field: Some("series".into()),
                ..bar_spec(400.0, 300.0)
            },
            None,
        )
        .unwrap();
        s.update_data(
            b"category,value,series\nA,10,x\nB,20,y\nC,15,x\nD,25,y",
            "csv",
        )
        .unwrap();
        let full = s.render(1.0).unwrap();
        let total_height = |r: &WitRenderResult| -> f64 {
            r.layers
                .iter()
                .find(|l| l.kind == "data")
                .unwrap()
                .commands
                .iter()
                .filter(|c| c.cmd_type == "rect")
                .map(|c| c.params[3])
                .sum()
        };
        let full_height = total_height(&full);
        assert!(full_height > 0.0);

        // state-only spec update (same structure, full-range viewport) must not
        // restart the enter animation.
        let mut spec2 = bar_spec(400.0, 300.0);
        spec2.color_field = Some("series".into());
        spec2.viewport = Some(WitViewport {
            x_min: 0.0,
            x_max: 1.0,
            y_min: 0.0,
            y_max: 1.0,
        });
        s.update_spec(spec2.clone()).unwrap();
        let after = s.render(0.25).unwrap();
        assert!(
            (total_height(&after) - full_height).abs() < 1e-6,
            "state-only update replayed enter: {} vs {}",
            total_height(&after),
            full_height
        );

        // focused series filters rows to a single series.
        let mut focused = spec2;
        focused.focused_series = Some("x".into());
        s.update_spec(focused.clone()).unwrap();
        let focused_r = s.render(1.0).unwrap();
        let focused_hits = s.hit_regions();
        assert_eq!(focused_hits.len(), 2, "only series x rows remain");
        assert!(focused_hits.iter().all(|h| {
            h.datum_fields
                .iter()
                .any(|f| f.name == "series" && f.value == WitFieldValue::Text("x".into()))
        }));
        assert!(total_height(&focused_r) > 0.0);

        // external viewport update narrows categorical rows.
        let mut vp = focused;
        vp.focused_series = None;
        vp.viewport = Some(WitViewport {
            x_min: 0.0,
            x_max: 0.5,
            y_min: 0.0,
            y_max: 1.0,
        });
        s.update_spec(vp).unwrap();
        s.render(1.0).unwrap();
        assert_eq!(s.hit_regions().len(), 2, "first two categories retained");
    }

    #[test]
    fn test_conditions_and_label_rules_flow_through_wit() {
        let mut spec = bar_spec(400.0, 300.0);
        spec.value_labels = Some(WitValueLabelsConfig {
            bubble: false,
            color: None,
            format: Some("{}".into()),
            font_size: None,
            padding: None,
            only: None,
        });
        spec.label_rules = vec![WitLabelRule {
            mode: "max".into(),
            position: Some("above".into()),
            ..Default::default()
        }];
        spec.conditions = vec![WitConditionRule {
            operator: "gte".into(),
            value: 15.0,
            color: Some("#00aa00".into()),
            ..Default::default()
        }];
        let mut s = ChartSession::new(spec, None).unwrap();
        s.update_data(b"category,value\nA,10\nB,20\nC,15", "csv")
            .unwrap();
        let r = s.render(1.0).unwrap();
        let ann = r.layers.iter().find(|l| l.kind == "annotation").unwrap();
        let texts: Vec<String> = ann
            .commands
            .iter()
            .filter_map(|c| c.text_content.clone())
            .collect();
        assert_eq!(texts, vec!["20".to_string()], "only max label retained");
        let data = r.layers.iter().find(|l| l.kind == "data").unwrap();
        let fills: Vec<String> = data
            .commands
            .iter()
            .filter(|c| c.cmd_type == "rect")
            .filter_map(|c| match &c.fill {
                Some(WitPaint::Solid(color)) => Some(color.clone()),
                _ => None,
            })
            .collect();
        assert_ne!(fills[0], "#00aa00");
        assert_eq!(fills[1], "#00aa00");
        assert_eq!(fills[2], "#00aa00");
    }

    #[test]
    fn test_candlestick_ma_overlay_shared_domain_tooltip_and_date_viewport() {
        let spec = WitChartSpec {
            mark: "candlestick".into(),
            x_field: "date".into(),
            y_field: String::new(),
            color_field: Some("name".into()),
            open_field: Some("open".into()),
            high_field: Some("high".into()),
            low_field: Some("low".into()),
            close_field: Some("close".into()),
            width: 600.0,
            height: 360.0,
            tooltip: Some(WitTooltipConfig {
                trigger: WitTooltipTrigger::Axis,
                title: Some("{x}".into()),
                rows: vec![
                    WitTooltipRowTemplate {
                        label: Some("Volume".into()),
                        value: Some("{volume}".into()),
                        format: Some(",.0f".into()),
                    },
                    WitTooltipRowTemplate {
                        label: Some("Dow-Jones index".into()),
                        value: Some(String::new()),
                        format: None,
                    },
                    WitTooltipRowTemplate {
                        label: Some("open".into()),
                        value: Some("{open}".into()),
                        format: Some(",.2f".into()),
                    },
                    WitTooltipRowTemplate {
                        label: Some("close".into()),
                        value: Some("{close}".into()),
                        format: Some(",.2f".into()),
                    },
                    WitTooltipRowTemplate {
                        label: Some("lowest".into()),
                        value: Some("{low}".into()),
                        format: Some(",.2f".into()),
                    },
                    WitTooltipRowTemplate {
                        label: Some("highest".into()),
                        value: Some("{high}".into()),
                        format: Some(",.2f".into()),
                    },
                ],
                value_format: Some(".3f".into()),
                share: false,
                path: None,
            }),
            layers: vec![WitChartLayer {
                key: "ma5".into(),
                mark: "line".into(),
                y_field: Some("ma5".into()),
                tooltip_label: Some("MA5".into()),
                series_style: vec![WitSeriesStyle {
                    field_value: "*".into(),
                    color: Some("#4E79A7".into()),
                    stroke_width: Some(1.6),
                    dash: None,
                    pattern: None,
                    fill_opacity: None,
                    pattern_cap: None,
                    point: None,
                    pattern_color: None,
                    pattern_spacing: None,
                    fill_gradient: None,
                }],
                ..Default::default()
            }],
            data_zoom: vec![WitDataZoomConfig {
                axis: WitDataZoomAxis::X,
                show: Some(true),
                start: Some(0.0),
                end: Some(1.0),
                size: Some(32.0),
                mini_chart: Some(true),
                color: None,
                background: None,
            }],
            ..Default::default()
        };
        let mut s = ChartSession::new(spec, None).unwrap();
        s.update_data(
            b"date,name,open,high,low,close,volume,ma5
2016-03-30,Dow-Jones index,100,112,95,110,71870000,105.500
2016-03-31,Dow-Jones index,110,118,104,115,68000000,108.250
2016-04-01,Dow-Jones index,115,119,108,112,75000000,110.000
2016-04-04,Dow-Jones index,112,116,106,114,64000000,111.500
2016-04-05,Dow-Jones index,114,121,111,120,81000000,113.200",
            "csv",
        )
        .unwrap();
        // 主层 OHLC 值域纳入共享域（MA 本身只到 113.2）。
        let (lo, hi) = shared_left_domain(&s.spec, &s.table).expect("shared domain");
        assert_eq!(lo, 95.0, "candlestick low included");
        assert!(hi >= 121.0, "candlestick high included, got {hi}");

        let r = s.render(1.0).unwrap();
        let ticks: Vec<String> = r
            .part_regions
            .iter()
            .filter(|p| p.kind == "tick-x")
            .filter_map(|p| p.id.clone())
            .collect();
        assert!(
            ticks.contains(&"2016-03-30".to_string()),
            "ticks: {ticks:?}"
        );
        assert!(ticks.len() <= 10, "sampled date ticks: {ticks:?}");
        assert!(
            r.layers
                .iter()
                .any(|l| l.kind == "annotation" && !l.commands.is_empty()),
            "dataZoom overview renders on candlestick without y field"
        );

        let hits = s.hit_regions();
        let axis_hit = hits
            .iter()
            .find(|h| h.part == "axis" && h.tooltip.is_some())
            .expect("axis tooltip hit");
        let model = axis_hit.tooltip.as_ref().unwrap();
        assert_eq!(model.title.as_deref(), Some("2016-03-30"));
        let rows: Vec<(String, String)> = model
            .rows
            .iter()
            .map(|r| (r.label.clone(), r.value.clone()))
            .collect();
        assert_eq!(
            rows,
            vec![
                ("Volume".into(), "71,870,000".into()),
                ("Dow-Jones index".into(), String::new()),
                ("open".into(), "100.00".into()),
                ("close".into(), "110.00".into()),
                ("lowest".into(), "95.00".into()),
                ("highest".into(), "112.00".into()),
                ("MA5".into(), "105.500".into()),
            ]
        );

        // 时间戳 X 的类别视口切片按类别下标过滤，K 线体剩 3 根。
        s.set_state(WitInteractionState {
            viewport: Some(WitViewport {
                x_min: 0.4,
                x_max: 1.0,
                y_min: 0.0,
                y_max: 1.0,
            }),
            ..Default::default()
        });
        let filtered = s.render(1.0).unwrap();
        let bodies = filtered
            .layers
            .iter()
            .find(|l| l.kind == "data")
            .unwrap()
            .commands
            .iter()
            .filter(|c| c.cmd_type == "rect")
            .count();
        assert_eq!(
            bodies, 3,
            "timestamp categorical viewport keeps 3 of 5 candles"
        );
        let path_count = |r: &WitRenderResult| -> usize {
            r.layers
                .iter()
                .filter(|l| l.kind == "data")
                .flat_map(|l| l.commands.iter())
                .filter(|c| c.cmd_type == "path")
                .count()
        };
        let with_layer_paths = path_count(&filtered);
        assert_eq!(with_layer_paths, 4, "3 candle wicks + MA5 line");
        let legend_hit = s
            .hit_regions()
            .into_iter()
            .find(|h| h.part == "legend" && h.series_key.as_deref() == Some("ma5"))
            .expect("MA5 overlay legend hit region maps to layer key");
        assert_eq!(legend_hit.part, "legend");

        // 隐藏组合图层：点击 MA5 图例写入 hidden_series 后只移除 MA5 线。
        s.set_state(WitInteractionState {
            viewport: Some(WitViewport {
                x_min: 0.4,
                x_max: 1.0,
                y_min: 0.0,
                y_max: 1.0,
            }),
            hidden_series: vec!["ma5".into()],
            ..Default::default()
        });
        let hidden = s.render(1.0).unwrap();
        assert_eq!(
            path_count(&hidden),
            3,
            "MA5 hidden leaves 3 candle wick paths"
        );

        // 基系列（单色复合图）图例键映射到 color 标签；隐藏基图层保留叠加层。
        let base_hit = s
            .hit_regions()
            .into_iter()
            .find(|h| h.part == "legend" && h.series_key.as_deref() == Some("Dow-Jones index"))
            .expect("base legend hit region maps base label");
        assert_eq!(base_hit.part, "legend");
        s.set_state(WitInteractionState {
            viewport: Some(WitViewport {
                x_min: 0.4,
                x_max: 1.0,
                y_min: 0.0,
                y_max: 1.0,
            }),
            hidden_series: vec!["Dow-Jones index".into()],
            ..Default::default()
        });
        let base_hidden = s.render(1.0).unwrap();
        let data_layer = base_hidden
            .layers
            .iter()
            .find(|l| l.kind == "data")
            .unwrap();
        assert_eq!(
            data_layer
                .commands
                .iter()
                .filter(|c| c.cmd_type == "rect")
                .count(),
            0,
            "base candlesticks hidden"
        );
        assert_eq!(path_count(&base_hidden), 1, "MA5 overlay line remains");
    }

    #[test]
    fn test_standard_hidden_series_keeps_dimmed_legend_and_color_slots() {
        let mut spec = WitChartSpec {
            mark: "line".to_string(),
            x_field: "x".to_string(),
            y_field: "value".to_string(),
            color_field: Some("series".to_string()),
            width: 400.0,
            height: 300.0,
            animation: Some(WitAnimationConfig {
                disable: true,
                ..Default::default()
            }),
            ..Default::default()
        };
        spec.live = Some(true);
        let mut s = ChartSession::new(spec, None).unwrap();
        s.update_data(
            b"x,value,series
0,10,Cloud
0,15,Edge
1,20,Cloud
1,25,Edge",
            "csv",
        )
        .unwrap();
        let full = s.render(1.0).unwrap();
        let legend_texts = |r: &WitRenderResult| -> Vec<String> {
            r.layers
                .iter()
                .find(|l| l.kind == "legend")
                .map(|l| {
                    l.commands
                        .iter()
                        .filter(|c| c.cmd_type == "text")
                        .filter_map(|c| c.text_content.clone())
                        .collect()
                })
                .unwrap_or_default()
        };
        let mut full_legend = legend_texts(&full);
        full_legend.sort();
        assert_eq!(full_legend, vec!["Cloud".to_string(), "Edge".to_string()]);
        let path_colors = |r: &WitRenderResult| -> Vec<WitPaint> {
            r.layers
                .iter()
                .find(|l| l.kind == "data")
                .map(|l| {
                    l.commands
                        .iter()
                        .filter(|c| c.cmd_type == "path")
                        .filter_map(|c| c.stroke.clone())
                        .collect()
                })
                .unwrap_or_default()
        };
        let full_paths = path_colors(&full);
        assert_eq!(full_paths.len(), 2);
        let edge_color = full_paths[1].clone();

        s.set_state(WitInteractionState {
            hidden_series: vec!["Cloud".into()],
            ..Default::default()
        });
        let hidden = s.render(1.0).unwrap();
        let mut hidden_legend = legend_texts(&hidden);
        hidden_legend.sort();
        assert_eq!(
            hidden_legend,
            vec!["Cloud".to_string(), "Edge".to_string()],
            "hidden series remains as dimmed legend entry"
        );
        let hidden_paths = path_colors(&hidden);
        assert_eq!(hidden_paths.len(), 1, "only Edge line renders");
        assert_eq!(
            hidden_paths[0], edge_color,
            "visible series keeps its original palette slot"
        );
        let legend_layer = hidden
            .layers
            .iter()
            .find(|l| l.kind == "legend")
            .expect("legend layer");
        let cloud_text = legend_layer
            .commands
            .iter()
            .find(|c| c.cmd_type == "text" && c.text_content.as_deref() == Some("Cloud"))
            .expect("dimmed Cloud label");
        let edge_text = legend_layer
            .commands
            .iter()
            .find(|c| c.cmd_type == "text" && c.text_content.as_deref() == Some("Edge"))
            .expect("Edge label");
        let alpha_of = |cmd: &WitDrawCmd| -> f64 {
            match &cmd.fill {
                Some(WitPaint::Solid(css)) => deneb_core::Rgba::parse(css)
                    .map(|rgba| rgba.a)
                    .unwrap_or(1.0),
                _ => 1.0,
            }
        };
        assert!(
            alpha_of(cloud_text) < alpha_of(edge_text),
            "hidden legend text dims: {} vs {}",
            alpha_of(cloud_text),
            alpha_of(edge_text)
        );
        let hits = s.hit_regions();
        for key in ["Cloud", "Edge"] {
            assert!(
                hits.iter()
                    .any(|h| h.part == "legend" && h.series_key.as_deref() == Some(key)),
                "legend hit region retained for {key}"
            );
        }
        assert!(
            hits.iter()
                .filter(|h| h.part != "legend")
                .all(|h| h.series_key.as_deref() != Some("Cloud")),
            "hidden series data hits filtered"
        );
        // Restore path: clearing hidden_series returns both data lines.
        s.set_state(WitInteractionState::default());
        let restored = s.render(1.0).unwrap();
        assert_eq!(path_colors(&restored).len(), 2);
    }
}
