//! guest 侧类型转换 — wit-bindgen 类型 ↔ deneb-wit Wit* 类型 ↔ limpuai:data 类型

use crate::limpuai::data::types::{DataTable as LimpuDataTable, FieldValue as LimpuFieldValue};
use deneb_wit::wit_types::*;

use crate::echodawn::canvas::draw as cw;
use crate::exports::deneb::viz::chart_renderer as cr;
use crate::exports::deneb::viz::data_parser as dp;

// ---------- data-parser:WitDataTable ↔ bindgen / limpuai → Wit ----------

pub fn wit_data_table_to_bindgen(t: WitDataTable) -> dp::DataTable {
    dp::DataTable {
        columns: t
            .columns
            .into_iter()
            .map(|c| dp::SchemaField {
                name: c.name,
                data_type: c.data_type,
            })
            .collect(),
        rows: t
            .rows
            .into_iter()
            .map(|row| row.into_iter().map(wit_field_to_bindgen).collect())
            .collect(),
    }
}

fn wit_field_to_bindgen(v: WitFieldValue) -> dp::FieldValue {
    match v {
        WitFieldValue::Numeric(f) => dp::FieldValue::Numeric(f),
        WitFieldValue::Text(s) => dp::FieldValue::Text(s),
        WitFieldValue::Timestamp(f) => dp::FieldValue::Timestamp(f),
        WitFieldValue::Boolean(b) => dp::FieldValue::Boolean(b),
        WitFieldValue::Null => dp::FieldValue::Null,
    }
}

/// Arrow 物理类型 / Parquet 物理类型 → deneb 语义类型
///
/// 两个 limpuai 解析器的 data_type 词汇不同:arrow-parser 用 Arrow 类型名
/// ("Int64"),parquet-parser 用 parquet PhysicalType 的 Debug 输出("INT64")
/// —— 两侧词汇都映射到同一语义空间。
pub fn arrow_type_to_semantic(ty: &str) -> &'static str {
    match ty {
        // Arrow 数值类型
        "Int8" | "Int16" | "Int32" | "Int64" | "UInt8" | "UInt16" | "UInt32" | "UInt64"
        | "Float16" | "Float32" | "Float64" | "Decimal128" | "Decimal256"
        // Parquet 物理数值类型(Debug 形式大写)
        | "INT32" | "INT64" | "INT96" | "FLOAT" | "DOUBLE" => "quantitative",
        "Date32" | "Date64" | "Timestamp" | "Time32" | "Time64" | "Duration" => "temporal",
        "Utf8" | "LargeUtf8" | "Binary" | "LargeBinary" | "BOOLEAN" | "BYTE_ARRAY"
        | "FIXED_LEN_BYTE_ARRAY" => "nominal",
        _ => "nominal",
    }
}

pub fn limpuai_dt_to_bindgen(dt: LimpuDataTable) -> dp::DataTable {
    dp::DataTable {
        columns: dt
            .columns
            .into_iter()
            .map(|c| dp::SchemaField {
                name: c.name,
                data_type: arrow_type_to_semantic(&c.data_type).to_string(),
            })
            .collect(),
        rows: dt
            .rows
            .into_iter()
            .map(|row| row.into_iter().map(limpuai_field_to_bindgen).collect())
            .collect(),
    }
}

fn limpuai_field_to_bindgen(v: LimpuFieldValue) -> dp::FieldValue {
    match v {
        LimpuFieldValue::Numeric(f) => dp::FieldValue::Numeric(f),
        LimpuFieldValue::Text(s) => dp::FieldValue::Text(s),
        LimpuFieldValue::Timestamp(f) => dp::FieldValue::Timestamp(f),
        LimpuFieldValue::Boolean(b) => dp::FieldValue::Boolean(b),
        LimpuFieldValue::Null => dp::FieldValue::Null,
    }
}

pub fn limpuai_dt_to_wit(dt: LimpuDataTable) -> WitDataTable {
    WitDataTable {
        columns: dt
            .columns
            .into_iter()
            .map(|c| WitSchemaField {
                name: c.name,
                data_type: arrow_type_to_semantic(&c.data_type).to_string(),
            })
            .collect(),
        rows: dt
            .rows
            .into_iter()
            .map(|row| row.into_iter().map(limpuai_field_to_wit).collect())
            .collect(),
    }
}

fn limpuai_field_to_wit(v: LimpuFieldValue) -> WitFieldValue {
    match v {
        LimpuFieldValue::Numeric(f) => WitFieldValue::Numeric(f),
        LimpuFieldValue::Text(s) => WitFieldValue::Text(s),
        LimpuFieldValue::Timestamp(f) => WitFieldValue::Timestamp(f),
        LimpuFieldValue::Boolean(b) => WitFieldValue::Boolean(b),
        LimpuFieldValue::Null => WitFieldValue::Null,
    }
}

// ---------- chart-renderer:bindgen → Wit(输入方向) ----------

pub fn bindgen_to_wit_chart_spec(spec: cr::ChartSpec) -> WitChartSpec {
    WitChartSpec {
        mark: spec.mark,
        x_field: spec.x_field,
        y_field: spec.y_field,
        color_field: spec.color_field,
        open_field: spec.open_field,
        high_field: spec.high_field,
        low_field: spec.low_field,
        close_field: spec.close_field,
        theta_field: spec.theta_field,
        size_field: spec.size_field,
        width: spec.width,
        height: spec.height,
        title: spec.title,
        animation: spec.animation.map(|a| WitAnimationConfig {
            enter_duration_ms: a.enter_duration_ms,
            stagger_ms: a.stagger_ms,
            easing: a.easing,
            disable: a.disable,
        }),
        // v5 样式面
        series_style: spec
            .series_style
            .into_iter()
            .map(|s| WitSeriesStyle {
                field_value: s.field_value,
                color: s.color,
                stroke_width: s.stroke_width,
                dash: s.dash,
                pattern: s.pattern.map(|p| match p {
                    cr::FillPattern::Solid => WitFillPattern::Solid,
                    cr::FillPattern::Hatch => WitFillPattern::Hatch,
                }),
                fill_opacity: s.fill_opacity,
                pattern_cap: s.pattern_cap,
                point: s.point,
                pattern_color: s.pattern_color.clone(),
                pattern_spacing: s.pattern_spacing,
                fill_gradient: s.fill_gradient.map(bindgen_series_gradient_to_wit),
            })
            .collect(),
        reference_lines: spec
            .reference_lines
            .into_iter()
            .map(|rl| WitReferenceLine {
                axis: match rl.axis {
                    cr::ReferenceAxis::X => WitReferenceAxis::X,
                    cr::ReferenceAxis::Y => WitReferenceAxis::Y,
                },
                value: match rl.value {
                    cr::ReferenceValue::Number(n) => WitReferenceValue::Number(n),
                    cr::ReferenceValue::Now => WitReferenceValue::Now,
                },
                style: match rl.style {
                    cr::ReferenceLineStyle::Dashed => WitReferenceLineStyle::Dashed,
                    cr::ReferenceLineStyle::Solid => WitReferenceLineStyle::Solid,
                },
                color: rl.color,
                label: rl.label,
            })
            .collect(),
        axis_config: spec.axis_config.map(|cfg| WitAxisConfig {
            x: cfg.x.map(|s| bindgen_axis_style_to_wit(s)),
            y: cfg.y.map(|s| bindgen_axis_style_to_wit(s)),
            grid: cfg.grid.map(|g| WitGridStyle {
                show: g.show,
                x: g.x,
                y: g.y,
            }),
        }),
        // v5 标注/布局面
        value_labels: spec.value_labels.map(|vl| WitValueLabelsConfig {
            bubble: vl.bubble,
            color: vl.color,
            format: vl.format,
            font_size: vl.font_size,
            padding: vl.padding,
            only: vl.only,
        }),
        bar_radius: spec.bar_radius,
        margin: spec.margin.map(|m| (m.top, m.right, m.bottom, m.left)),
        legend: spec.legend,
        font_size: spec.font_size,
        live: spec.live,
        interpolate: spec.interpolate.map(|m| match m {
            cr::InterpolateMethod::Linear => WitInterpolateMethod::Linear,
            cr::InterpolateMethod::Monotone => WitInterpolateMethod::Monotone,
            cr::InterpolateMethod::Step => WitInterpolateMethod::Step,
            cr::InterpolateMethod::Basis => WitInterpolateMethod::Basis,
        }),
        bar_mode: spec.bar_mode.map(|m| match m {
            cr::BarMode::Stack => WitBarMode::Stack,
            cr::BarMode::Group => WitBarMode::Group,
        }),
        key_field: spec.key_field,
        dimensions: spec.dimensions,
        network_layout: spec.network_layout,
        parts: spec.parts.map(|p| WitChartParts {
            axis_x: p.axis_x.map(bindgen_axis_style_to_wit),
            axis_y: p.axis_y.map(bindgen_axis_style_to_wit),
            grid: p.grid.map(|g| WitGridStyle {
                show: g.show,
                x: g.x,
                y: g.y,
            }),
            legend: p.legend.map(|l| WitLegendStyle {
                show: l.show,
                position: l.position,
                max_rows: l.max_rows,
                click_toggle: l.click_toggle,
            }),
            title: p.title.map(|t| WitPartToggle { show: t.show }),
            annotations: p.annotations.map(|a| WitPartToggle { show: a.show }),
        }),
        transition: spec.transition.map(|t| WitTransitionConfig {
            kind: match t.kind {
                cr::TransitionKind::None => WitTransitionKind::None,
                cr::TransitionKind::Update => WitTransitionKind::Update,
                cr::TransitionKind::Morph => WitTransitionKind::Morph,
            },
            duration_ms: t.duration_ms,
            easing: t.easing,
            stagger_ms: t.stagger_ms,
            match_kind: t.match_.map(|m| match m {
                cr::MatchKind::Key => WitMatchKind::Key,
                cr::MatchKind::Index => WitMatchKind::Index,
            }),
        }),
        tooltip: spec.tooltip.map(|t| WitTooltipConfig {
            trigger: match t.trigger {
                cr::TooltipTrigger::None => WitTooltipTrigger::None,
                cr::TooltipTrigger::Item => WitTooltipTrigger::Item,
                cr::TooltipTrigger::Axis => WitTooltipTrigger::Axis,
            },
            title: t.title,
            rows: t
                .rows
                .into_iter()
                .map(|r| WitTooltipRowTemplate {
                    label: r.label,
                    value: r.value,
                    format: r.format,
                })
                .collect(),
            value_format: t.value_format,
            share: t.share,
            path: t.path,
        }),
        zoom: spec.zoom.map(|z| WitZoomConfig {
            enabled: z.enabled,
            x: z.x,
            y: z.y,
            pinch: z.pinch,
            pan: z.pan,
            min_span: z.min_span,
            reset_on_double_click: z.reset_on_double_click,
        }),
        preset: spec.preset,
        annotations: spec
            .annotations
            .into_iter()
            .map(bindgen_annotation_to_wit)
            .collect(),
        color_scale: spec.color_scale.map(bindgen_color_scale_to_wit),
        label_rules: spec
            .label_rules
            .into_iter()
            .map(bindgen_label_rule_to_wit)
            .collect(),
        conditions: spec
            .conditions
            .into_iter()
            .map(bindgen_condition_to_wit)
            .collect(),
        viewport: spec.viewport.map(|v| WitViewport {
            x_min: v.x_min,
            x_max: v.x_max,
            y_min: v.y_min,
            y_max: v.y_max,
        }),
        hovered: spec.hovered,
        selected: spec.selected,
        hidden_series: spec.hidden_series,
        focused_series: spec.focused_series,
        layers: spec
            .layers
            .into_iter()
            .map(|l| WitChartLayer {
                key: l.key,
                mark: l.mark,
                y_field: l.y_field,
                color_field: l.color_field,
                series_style: l
                    .series_style
                    .into_iter()
                    .map(|s| WitSeriesStyle {
                        field_value: s.field_value,
                        color: s.color,
                        stroke_width: s.stroke_width,
                        dash: s.dash,
                        pattern: s.pattern.map(|p| match p {
                            cr::FillPattern::Solid => WitFillPattern::Solid,
                            cr::FillPattern::Hatch => WitFillPattern::Hatch,
                        }),
                        fill_opacity: s.fill_opacity,
                        pattern_cap: s.pattern_cap,
                        point: s.point,
                        pattern_color: s.pattern_color,
                        pattern_spacing: s.pattern_spacing,
                        fill_gradient: s.fill_gradient.map(bindgen_series_gradient_to_wit),
                    })
                    .collect(),
                axis: l.axis.map(bindgen_axis_style_to_wit),
                value_labels: l.value_labels.map(|vl| WitValueLabelsConfig {
                    bubble: vl.bubble,
                    color: vl.color,
                    format: vl.format,
                    font_size: vl.font_size,
                    padding: vl.padding,
                    only: vl.only,
                }),
                interpolate: l.interpolate.map(|m| match m {
                    cr::InterpolateMethod::Linear => WitInterpolateMethod::Linear,
                    cr::InterpolateMethod::Monotone => WitInterpolateMethod::Monotone,
                    cr::InterpolateMethod::Step => WitInterpolateMethod::Step,
                    cr::InterpolateMethod::Basis => WitInterpolateMethod::Basis,
                }),
                tooltip_label: l.tooltip_label,
                y_field_to: l.y_field_to,
                label_rules: l
                    .label_rules
                    .into_iter()
                    .map(bindgen_label_rule_to_wit)
                    .collect(),
            })
            .collect(),
        mark_points: spec
            .mark_points
            .into_iter()
            .map(bindgen_mark_point_to_wit)
            .collect(),
        mark_lines: spec
            .mark_lines
            .into_iter()
            .map(bindgen_mark_line_to_wit)
            .collect(),
        data_zoom: spec
            .data_zoom
            .into_iter()
            .map(bindgen_data_zoom_to_wit)
            .collect(),
        ..Default::default()
    }
}

fn bindgen_series_gradient_to_wit(g: cr::SeriesGradient) -> WitSeriesGradient {
    WitSeriesGradient {
        direction: g.direction,
        stops: g
            .stops
            .into_iter()
            .map(|s| WitGradientStop {
                pos: s.pos,
                color: s.color,
            })
            .collect(),
    }
}

fn bindgen_mark_label_to_wit(l: cr::ChartMarkLabel) -> WitMarkLabel {
    WitMarkLabel {
        text: l.text,
        format: l.format,
        position: l.position,
        color: l.color,
        background: l.background,
        font_size: l.font_size,
        padding: l.padding,
    }
}

fn bindgen_mark_point_to_wit(p: cr::ChartMarkPoint) -> WitMarkPoint {
    WitMarkPoint {
        id: p.id,
        kind: p.kind,
        field: p.field,
        series: p.series,
        value: p.value,
        x: p.x,
        category: p.category,
        symbol: p.symbol,
        color: p.color,
        size: p.size,
        label: p.label.map(bindgen_mark_label_to_wit),
    }
}

fn bindgen_mark_line_to_wit(l: cr::ChartMarkLine) -> WitMarkLine {
    WitMarkLine {
        id: l.id,
        kind: l.kind,
        field: l.field,
        series: l.series,
        value: l.value,
        axis: l.axis,
        color: l.color,
        dash: l.dash,
        stroke_width: l.stroke_width,
        start_dot: l.start_dot,
        end_arrow: l.end_arrow,
        label_position: l.label_position,
        label: l.label.map(bindgen_mark_label_to_wit),
    }
}

fn bindgen_data_zoom_to_wit(d: cr::DataZoomConfig) -> WitDataZoomConfig {
    WitDataZoomConfig {
        axis: match d.axis {
            cr::DataZoomAxis::X => WitDataZoomAxis::X,
            cr::DataZoomAxis::Y => WitDataZoomAxis::Y,
        },
        show: d.show,
        start: d.start,
        end: d.end,
        size: d.size,
        mini_chart: d.mini_chart,
        color: d.color,
        background: d.background,
    }
}

fn bindgen_label_rule_to_wit(r: cr::LabelRule) -> WitLabelRule {
    WitLabelRule {
        mode: r.mode,
        count: r.count,
        field: r.field,
        position: r.position,
        format: r.format,
        threshold: r.threshold,
        operator: r.operator,
        color: r.color,
    }
}

fn bindgen_condition_to_wit(c: cr::ConditionRule) -> WitConditionRule {
    WitConditionRule {
        field: c.field,
        operator: c.operator,
        value: c.value,
        value_to: c.value_to,
        color: c.color,
        opacity: c.opacity,
        series: c.series,
    }
}

fn bindgen_annotation_to_wit(a: cr::ChartAnnotation) -> WitChartAnnotation {
    WitChartAnnotation {
        kind: a.kind,
        axis: a.axis,
        value: a.value,
        value_to: a.value_to,
        x: a.x,
        y: a.y,
        category: a.category,
        text: a.text,
        color: a.color,
        fill_opacity: a.fill_opacity,
        stroke_width: a.stroke_width,
        dash: a.dash,
        position: a.position,
        id: a.id,
    }
}

fn bindgen_color_scale_to_wit(c: cr::ColorScaleConfig) -> WitColorScaleConfig {
    WitColorScaleConfig {
        kind: c.kind,
        domain_min: c.domain_min,
        domain_max: c.domain_max,
        steps: c.steps,
        thresholds: c.thresholds,
        colors: c.colors,
        missing_color: c.missing_color,
    }
}

pub fn bindgen_to_wit_chart_renderer_state(state: cr::InteractionState) -> WitInteractionState {
    WitInteractionState {
        hovered: state.hovered,
        selected: state.selected,
        viewport: state.viewport.map(|v| WitViewport {
            x_min: v.x_min,
            x_max: v.x_max,
            y_min: v.y_min,
            y_max: v.y_max,
        }),
        hidden_series: state.hidden_series,
        focused_series: state.focused_series,
    }
}

/// bindgen axis-style → WIT axis-style(v5)
fn bindgen_axis_style_to_wit(s: cr::AxisStyle) -> WitAxisStyle {
    WitAxisStyle {
        show: s.show,
        position: s.position.map(|p| match p {
            cr::AxisPosition::Left => WitAxisPosition::Left,
            cr::AxisPosition::Right => WitAxisPosition::Right,
            cr::AxisPosition::Top => WitAxisPosition::Top,
            cr::AxisPosition::Bottom => WitAxisPosition::Bottom,
        }),
        format: s.format,
        // nice-domain 面
        max: s.max,
        nice: s.nice,
        // v5 轴面扩:数值格式符 / 标题 / band 内边距 / 显式刻度值 / group 子带内边距
        number_format: s.number_format,
        title: s.title,
        band_padding: s.band_padding,
        values: s.values,
        group_padding: s.group_padding,
        tick_count: s.tick_count,
        label_rotate: s.label_rotate,
        time_format: s.time_format,
        unit: s.unit,
    }
}

pub fn bindgen_to_wit_theme(theme: cr::Theme) -> WitTheme {
    WitTheme {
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
        margin: (
            theme.margin.top,
            theme.margin.right,
            theme.margin.bottom,
            theme.margin.left,
        ),
        grid_dash: theme.grid_dash,
    }
}

// ---------- chart-renderer:Wit → bindgen(输出方向) ----------

pub fn wit_render_result_to_bindgen(r: WitRenderResult) -> cr::RenderResult {
    cr::RenderResult {
        layers: r.layers.into_iter().map(wit_layer_to_bindgen).collect(),
        part_regions: r
            .part_regions
            .into_iter()
            .map(|p| cr::PartRegion {
                kind: p.kind,
                id: p.id,
                x: p.x,
                y: p.y,
                w: p.w,
                h: p.h,
            })
            .collect(),
    }
}

fn wit_layer_to_bindgen(l: WitLayer) -> cr::Layer {
    cr::Layer {
        kind: l.kind,
        dirty: l.dirty,
        z_index: l.z_index,
        commands: l
            .commands
            .into_iter()
            .map(wit_draw_cmd_to_bindgen)
            .collect(),
        opts: l.opts.map(wit_layer_opts_to_bindgen),
    }
}

fn wit_layer_opts_to_bindgen(o: WitLayerOpts) -> cw::LayerOpts {
    cw::LayerOpts {
        opacity: o.opacity,
        blend: o.blend.map(|b| match b.as_str() {
            "normal" => cw::BlendMode::Normal,
            "screen" => cw::BlendMode::Screen,
            "lighter" => cw::BlendMode::Lighter,
            "multiply" => cw::BlendMode::Multiply,
            "overlay" => cw::BlendMode::Overlay,
            "soft-light" => cw::BlendMode::SoftLight,
            other => panic!("未知混合模式 `{other}`（canvas@2.1.0 闭集漂移）"),
        }),
        clip: o.clip,
    }
}

fn wit_paint_to_bindgen(p: WitPaint) -> cw::Paint {
    match p {
        WitPaint::Solid(c) => cw::Paint::Solid(c),
        WitPaint::Gradient(g) => cw::Paint::Gradient(cw::LinearGradient {
            x0: g.x0,
            y0: g.y0,
            x1: g.x1,
            y1: g.y1,
            stops: g
                .stops
                .into_iter()
                .map(|s| cw::GradientStop {
                    pos: s.pos,
                    color: s.color,
                })
                .collect(),
        }),
    }
}

fn wit_anim_to_bindgen(a: WitAnimDesc) -> cr::AnimDesc {
    cr::AnimDesc {
        property: match a.property {
            WitAnimProperty::Opacity => cw::AnimProperty::Opacity,
            WitAnimProperty::TranslateX => cw::AnimProperty::TranslateX,
            WitAnimProperty::TranslateY => cw::AnimProperty::TranslateY,
            WitAnimProperty::Scale => cw::AnimProperty::Scale,
            WitAnimProperty::Rotate => cw::AnimProperty::Rotate,
            WitAnimProperty::StrokeWidth => cw::AnimProperty::StrokeWidth,
            WitAnimProperty::Color => cw::AnimProperty::Color,
        },
        keyframes: a
            .keyframes
            .into_iter()
            .map(|k| cw::Keyframe {
                t: k.t,
                value: k.value,
                easing: k.easing,
            })
            .collect(),
        duration_ms: a.duration_ms,
        delay_ms: a.delay_ms,
        loop_: match a.loop_mode {
            WitLoopMode::Once => cw::LoopMode::Once,
            WitLoopMode::Loop => cw::LoopMode::Loop,
            WitLoopMode::PingPong => cw::LoopMode::PingPong,
        },
        alt_color: a.alt_color,
    }
}

fn wit_draw_cmd_to_bindgen(c: WitDrawCmd) -> cr::DrawCmd {
    cr::DrawCmd {
        cmd_type: c.cmd_type,
        params: c.params,
        fill: c.fill.map(wit_paint_to_bindgen),
        stroke: c.stroke.map(wit_paint_to_bindgen),
        stroke_width: c.stroke_width,
        corner_radius: c.corner_radius,
        corner_radii: c.corner_radii.map(|(tl, tr, br, bl)| (tl, tr, br, bl)),
        dash: c.dash,
        line_cap: c.line_cap,
        shadow: c.shadow.map(|s| cw::ShadowDesc {
            offset_x: s.offset_x,
            offset_y: s.offset_y,
            blur: s.blur,
            spread: s.spread,
            color: s.color,
            alpha: s.alpha,
            width: s.width,
            height: s.height,
            rotation: s.rotation,
        }),
        text_content: c.text_content,
        font: c.font.map(|f| cw::FontDesc {
            family: f.family,
            weight: f.weight,
            italic: f.italic,
            features: f.features,
        }),
        group_depth: c.group_depth,
        id: c.id,
        anims: c.anims.into_iter().map(wit_anim_to_bindgen).collect(),
        fill_gradient_along: c.fill_gradient_along.map(|stops| {
            stops
                .into_iter()
                .map(|g| cw::GradientStop {
                    pos: g.pos,
                    color: g.color,
                })
                .collect()
        }),
    }
}

pub fn wit_hit_region_to_bindgen(r: WitHitRegion) -> cr::HitRegion {
    cr::HitRegion {
        index: r.index,
        series: r.series,
        bounds_x: r.bounds_x,
        bounds_y: r.bounds_y,
        bounds_w: r.bounds_w,
        bounds_h: r.bounds_h,
        datum: r.datum.into_iter().map(wit_field_to_bindgen).collect(),
        hover: r.hover.map(|h| cw::HoverEffect {
            kind: h.kind,
            params: h.params,
        }),
        datum_key: r.datum_key,
        series_key: r.series_key,
        part: r.part,
        datum_fields: r
            .datum_fields
            .into_iter()
            .map(|d| cr::DatumField {
                name: d.name,
                value: wit_field_to_bindgen(d.value),
                data_type: d.data_type,
            })
            .collect(),
        tooltip: r.tooltip.map(|t| cr::TooltipModel {
            title: t.title,
            rows: t
                .rows
                .into_iter()
                .map(|row| cr::TooltipRow {
                    label: row.label,
                    value: row.value,
                    color: row.color,
                    swatch: row.swatch,
                })
                .collect(),
            footer: t.footer,
        }),
    }
}
