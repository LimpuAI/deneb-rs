//! 富注解渲染 — 水位线 / 对齐线 / 区间带 / 点标注 / 文本标注。
//!
//! 注解由 `ChartSpec::annotations` 声明，在 `build_scene` 末尾追加到
//! `LayerKind::Annotation` 并可按需产出带 `part = "annotation"` 的命中区。

use crate::layout::{LayoutResult, PlotArea};
use crate::spec::ChartSpec;
use crate::theme::Theme;
use deneb_core::{
    with_alpha, BandScale, Column, DataTable, DataType, DrawCmd, FieldValue, FillStyle, HitRegion,
    LinearScale, PathSegment, RenderOutput, Scale, StrokeStyle, TextAnchor, TextBaseline,
    TextStyle, TimeScale,
};

pub(crate) enum XMap {
    Band(BandScale),
    Linear(LinearScale),
    Time(TimeScale),
    None,
}

impl XMap {
    pub(crate) fn map_category(&self, category: &str) -> Option<f64> {
        match self {
            XMap::Band(s) => s.band_center(category),
            _ => None,
        }
    }

    pub(crate) fn map_number(&self, value: f64) -> Option<f64> {
        match self {
            XMap::Linear(s) => Some(s.map(value)),
            XMap::Time(s) => Some(s.map(value)),
            XMap::Band(s) => s.band_center(&format!("{}", value as i64)),
            XMap::None => None,
        }
    }
}

pub(crate) fn build_x_map(spec: &ChartSpec, data: &DataTable, plot: &PlotArea) -> XMap {
    let Some(field) = spec.encoding.x.as_ref() else {
        return XMap::None;
    };
    let Some(column) = data.get_column(&field.name) else {
        return XMap::None;
    };
    let range = (plot.x, plot.x + plot.width);
    let data_type = column.data_type;
    match data_type {
        DataType::Nominal | DataType::Ordinal => {
            let mut cats: Vec<String> = Vec::new();
            for value in &column.values {
                if let Some(text) = value.as_text() {
                    if !cats.iter().any(|c| c == text) {
                        cats.push(text.to_string());
                    }
                }
            }
            let padding = spec
                .axis_config
                .as_ref()
                .and_then(|cfg| cfg.x.as_ref())
                .and_then(|s| s.band_padding)
                .map(|p| p.clamp(0.0, 0.6))
                .unwrap_or(0.3);
            XMap::Band(BandScale::new(cats, range.0, range.1, padding))
        }
        DataType::Temporal => match numeric_range(column) {
            Some((min, max)) => XMap::Time(TimeScale::new(min, max, range.0, range.1)),
            None => XMap::None,
        },
        DataType::Quantitative => match numeric_range(column) {
            Some((min, max)) => XMap::Linear(LinearScale::new(min, max, range.0, range.1)),
            None => XMap::None,
        },
    }
}

pub(crate) fn numeric_range(column: &Column) -> Option<(f64, f64)> {
    let mut min = f64::INFINITY;
    let mut max = f64::NEG_INFINITY;
    for value in &column.values {
        let n = value.as_numeric().or_else(|| value.as_timestamp());
        if let Some(n) = n.filter(|n| n.is_finite()) {
            min = min.min(n);
            max = max.max(n);
        }
    }
    if min.is_finite() && max.is_finite() {
        Some((min, max))
    } else {
        None
    }
}

pub(crate) fn build_y_map(
    spec: &ChartSpec,
    data: &DataTable,
    plot: &PlotArea,
) -> Option<LinearScale> {
    if let Some((min, max)) = spec.y_domain_override {
        return Some(LinearScale::new(min, max, plot.y + plot.height, plot.y));
    }
    let field = spec.encoding.y.as_ref()?;
    let column = data.get_column(&field.name)?;
    let (mut min, mut max) = numeric_range(column)?;
    if matches!(
        spec.mark,
        crate::spec::Mark::Bar
            | crate::spec::Mark::Area
            | crate::spec::Mark::Histogram
            | crate::spec::Mark::Waterfall
    ) {
        min = min.min(0.0);
        max = max.max(0.0);
    }
    let max = crate::layout::resolve_y_domain_max(spec, max);
    Some(LinearScale::new(min, max, plot.y + plot.height, plot.y))
}

fn position_anchor(position: Option<&str>, default_horizontal: bool) -> (TextAnchor, TextBaseline) {
    match position.unwrap_or(if default_horizontal { "end" } else { "top" }) {
        "start" | "left" => (TextAnchor::Start, TextBaseline::Bottom),
        "center" => (TextAnchor::Middle, TextBaseline::Bottom),
        "bottom" => (TextAnchor::Middle, TextBaseline::Top),
        "top" => (TextAnchor::Middle, TextBaseline::Bottom),
        "right" | "end" => (TextAnchor::End, TextBaseline::Bottom),
        _ => (TextAnchor::End, TextBaseline::Bottom),
    }
}

fn annotation_hit(
    region_bounds: (f64, f64, f64, f64),
    id: &str,
    kind: &str,
    text: Option<&str>,
) -> HitRegion {
    HitRegion::new(
        0,
        None,
        deneb_core::BoundingBox::new(
            region_bounds.0,
            region_bounds.1,
            region_bounds.2,
            region_bounds.3,
        ),
        Vec::new(),
    )
    .with_part("annotation")
    .with_meta("annotation_id", FieldValue::Text(id.to_string()))
    .with_meta("annotation_kind", FieldValue::Text(kind.to_string()))
    .with_meta(
        "annotation_text",
        FieldValue::Text(text.unwrap_or_default().to_string()),
    )
}

/// 渲染全部注解（调用方仅在 `parts.annotations_visible()` 时追加）。
pub fn render_annotations<T: Theme>(
    spec: &ChartSpec,
    theme: &T,
    data: &DataTable,
    layout: &LayoutResult,
) -> (RenderOutput, Vec<HitRegion>) {
    let mut output = RenderOutput::new();
    let mut hits: Vec<HitRegion> = Vec::new();
    if spec.annotations.is_empty() {
        return (output, hits);
    }
    let plot = &layout.plot_area;
    let x_map = build_x_map(spec, data, plot);
    let y_map = build_y_map(spec, data, plot);
    let fg = theme.foreground_color().to_string();
    let tick_font = theme.tick_font_size();

    for a in &spec.annotations {
        let color = a.color.clone().unwrap_or_else(|| fg.clone());
        let stroke_width = a.stroke_width.unwrap_or(1.5).clamp(0.5, 8.0);
        let text_style = TextStyle::new()
            .with_font_size(tick_font)
            .with_font_family(theme.font_family())
            .with_fill(FillStyle::Color(color.clone()));
        let kind = a.kind.as_str();
        match kind {
            "line" => {
                let axis = a.axis.as_deref().unwrap_or("y");
                let dash = a.dash.clone().or(Some(vec![6.0, 4.0]));
                if axis == "y" {
                    let Some(value) = a.value else { continue };
                    let Some(scale) = y_map.as_ref() else {
                        continue;
                    };
                    let y = scale.map(value);
                    output.add_command(DrawCmd::Path {
                        segments: vec![
                            PathSegment::MoveTo(plot.x, y),
                            PathSegment::LineTo(plot.x + plot.width, y),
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
                    if let Some(text) = a.text.as_deref().filter(|t| !t.is_empty()) {
                        let (anchor, baseline) = position_anchor(a.position.as_deref(), true);
                        let x = match anchor {
                            TextAnchor::Start => plot.x + 4.0,
                            TextAnchor::Middle => plot.x + plot.width / 2.0,
                            TextAnchor::End => plot.x + plot.width - 4.0,
                        };
                        output.add_command(DrawCmd::Text {
                            x,
                            y: (y - 4.0).max(plot.y + tick_font),
                            content: text.to_string(),
                            style: text_style.clone(),
                            anchor,
                            baseline: if baseline == TextBaseline::Top {
                                TextBaseline::Top
                            } else {
                                TextBaseline::Bottom
                            },
                        });
                    }
                    if a.id.is_some() {
                        hits.push(annotation_hit(
                            (plot.x, y - 4.0, plot.width, 8.0),
                            &a.stable_id(),
                            kind,
                            a.text.as_deref(),
                        ));
                    }
                } else {
                    let x = a
                        .category
                        .as_deref()
                        .and_then(|c| x_map.map_category(c))
                        .or_else(|| a.x.or(a.value).and_then(|v| x_map.map_number(v)));
                    let Some(x) = x else { continue };
                    output.add_command(DrawCmd::Path {
                        segments: vec![
                            PathSegment::MoveTo(x, plot.y),
                            PathSegment::LineTo(x, plot.y + plot.height),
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
                    if let Some(text) = a.text.as_deref().filter(|t| !t.is_empty()) {
                        let top = a.position.as_deref() != Some("bottom");
                        output.add_command(DrawCmd::Text {
                            x: x + 4.0,
                            y: if top {
                                plot.y + tick_font + 2.0
                            } else {
                                plot.y + plot.height - 4.0
                            },
                            content: text.to_string(),
                            style: text_style.clone(),
                            anchor: TextAnchor::Start,
                            baseline: if top {
                                TextBaseline::Top
                            } else {
                                TextBaseline::Bottom
                            },
                        });
                    }
                    if a.id.is_some() {
                        hits.push(annotation_hit(
                            (x - 4.0, plot.y, 8.0, plot.height),
                            &a.stable_id(),
                            kind,
                            a.text.as_deref(),
                        ));
                    }
                }
            }
            "band" | "region" => {
                let axis = a.axis.as_deref().unwrap_or("y");
                let Some(v1) = a.value else { continue };
                let Some(v2) = a.value_to else { continue };
                let opacity = a.fill_opacity.unwrap_or(0.12).clamp(0.0, 1.0);
                let fill = FillStyle::Color(with_alpha(&color, opacity));
                let (x, y, width, height) = if axis == "y" {
                    let Some(scale) = y_map.as_ref() else {
                        continue;
                    };
                    let p1 = scale.map(v1);
                    let p2 = scale.map(v2);
                    let top = p1.min(p2);
                    (plot.x, top, plot.width, (p1 - p2).abs().max(1.0))
                } else {
                    let Some(p1) = x_map.map_number(v1) else {
                        continue;
                    };
                    let Some(p2) = x_map.map_number(v2) else {
                        continue;
                    };
                    let left = p1.min(p2);
                    (left, plot.y, (p1 - p2).abs().max(1.0), plot.height)
                };
                output.add_command(DrawCmd::Rect {
                    x,
                    y,
                    width,
                    height,
                    fill: Some(fill),
                    stroke: a.stroke_width.map(|w| StrokeStyle::WithWidth {
                        color: color.clone(),
                        width: w.clamp(0.5, 4.0),
                    }),
                    corner_radius: None,
                    corner_radii: None,
                    id: None,
                });
                if let Some(text) = a.text.as_deref().filter(|t| !t.is_empty()) {
                    output.add_command(DrawCmd::Text {
                        x: plot.x + plot.width - 4.0,
                        y: y + tick_font + 2.0,
                        content: text.to_string(),
                        style: text_style.clone(),
                        anchor: TextAnchor::End,
                        baseline: TextBaseline::Top,
                    });
                }
                if a.id.is_some() {
                    hits.push(annotation_hit(
                        (x, y, width, height),
                        &a.stable_id(),
                        kind,
                        a.text.as_deref(),
                    ));
                }
            }
            "point" | "label" | "callout" | "pin" => {
                let px = a
                    .category
                    .as_deref()
                    .and_then(|c| x_map.map_category(c))
                    .or_else(|| a.x.or(a.value).and_then(|v| x_map.map_number(v)));
                let py =
                    a.y.or_else(|| a.value.filter(|_| a.x.is_none() && a.category.is_none()))
                        .and_then(|v| y_map.as_ref().map(|s| s.map(v)));
                let (Some(px), Some(py)) = (px, py) else {
                    continue;
                };
                let radius = 4.0;
                if kind == "point" || kind == "pin" {
                    output.add_command(DrawCmd::Circle {
                        cx: px,
                        cy: py,
                        r: radius,
                        fill: Some(FillStyle::Color(color.clone())),
                        stroke: Some(StrokeStyle::Color(theme.background_color().to_string())),
                        id: None,
                    });
                }
                if let Some(text) = a.text.as_deref().filter(|t| !t.is_empty()) {
                    let position = a.position.as_deref().unwrap_or("right");
                    let (tx, ty, anchor, baseline) = match position {
                        "left" => (px - 8.0, py, TextAnchor::End, TextBaseline::Middle),
                        "top" => (px, py - 8.0, TextAnchor::Middle, TextBaseline::Bottom),
                        "bottom" => (px, py + 8.0, TextAnchor::Middle, TextBaseline::Top),
                        _ => (px + 8.0, py, TextAnchor::Start, TextBaseline::Middle),
                    };
                    output.add_command(DrawCmd::Text {
                        x: tx,
                        y: ty,
                        content: text.to_string(),
                        style: text_style.clone(),
                        anchor,
                        baseline,
                    });
                }
                hits.push(annotation_hit(
                    (px - 7.0, py - 7.0, 14.0, 14.0),
                    &a.stable_id(),
                    kind,
                    a.text.as_deref(),
                ));
            }
            _ => {}
        }
    }
    (output, hits)
}
