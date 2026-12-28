//! 复合图层扩展：区间带（band）与误差棒（errorbar）图层渲染。

use crate::chart::ChartOutput;
use crate::error::ComponentError;
use crate::layout::{compute_layout, PlotArea};
use crate::spec::{ChartSpec, OverlayLayer};
use crate::theme::Theme;
use deneb_core::{
    with_alpha, BandScale, Column, DataTable, DataType, DrawCmd, FieldValue, FillStyle, HitRegion,
    LinearScale, PathSegment, RenderLayers, RenderOutput, Scale, StrokeStyle, TimeScale,
};

enum XMap {
    Band(BandScale),
    Linear(LinearScale),
    Time(TimeScale),
    None,
}

impl XMap {
    fn map_row(&self, column: &Column, row: usize) -> Option<f64> {
        let value = column.get(row)?;
        match self {
            XMap::Band(scale) => {
                let text = value.as_text()?.to_string();
                scale.band_center(&text)
            }
            XMap::Linear(scale) => value.as_numeric().map(|v| scale.map(v)),
            XMap::Time(scale) => value
                .as_numeric()
                .or_else(|| value.as_timestamp())
                .map(|v| scale.map(v)),
            XMap::None => None,
        }
    }

    fn band_width(&self, plot: &PlotArea, count: usize) -> f64 {
        match self {
            XMap::Band(scale) => scale.band_width().max(4.0),
            _ => (plot.width / count.max(1) as f64 * 0.5).max(4.0),
        }
    }
}

fn numeric_range(column: &Column) -> Option<(f64, f64)> {
    let mut min = f64::INFINITY;
    let mut max = f64::NEG_INFINITY;
    for v in &column.values {
        let n = v.as_numeric().or_else(|| v.as_timestamp());
        if let Some(n) = n.filter(|n| n.is_finite()) {
            min = min.min(n);
            max = max.max(n);
        }
    }
    (min.is_finite() && max.is_finite()).then_some((min, max))
}

fn x_map_of(spec: &ChartSpec, data: &DataTable, plot: &PlotArea) -> Option<(XMap, Column)> {
    let field = spec.encoding.x.as_ref()?;
    let column = data.get_column(&field.name)?.clone();
    let range = (plot.x, plot.x + plot.width);
    let map = match column.data_type {
        DataType::Nominal | DataType::Ordinal => {
            let mut cats: Vec<String> = Vec::new();
            for v in &column.values {
                if let Some(t) = v.as_text() {
                    if !cats.iter().any(|c| c == t) {
                        cats.push(t.to_string());
                    }
                }
            }
            let padding = spec
                .axis_config
                .as_ref()
                .and_then(|c| c.x.as_ref())
                .and_then(|s| s.band_padding)
                .map(|p| p.clamp(0.0, 0.6))
                .unwrap_or(0.3);
            XMap::Band(BandScale::new(cats, range.0, range.1, padding))
        }
        DataType::Temporal => {
            let (min, max) = numeric_range(&column)?;
            XMap::Time(TimeScale::new(min, max, range.0, range.1))
        }
        _ => {
            let (min, max) = numeric_range(&column)?;
            XMap::Linear(LinearScale::new(min, max, range.0, range.1))
        }
    };
    Some((map, column))
}

fn y_scale_for(
    spec: &ChartSpec,
    data: &DataTable,
    low_field: &str,
    high_field: &str,
    plot: &PlotArea,
    shared: Option<(f64, f64)>,
) -> Option<LinearScale> {
    let (min, hi) = if let Some((lo, hi)) = shared {
        (lo, hi)
    } else {
        let low = data.get_column(low_field).and_then(numeric_range);
        let high = data.get_column(high_field).and_then(numeric_range);
        let lo = low
            .map(|v| v.0)
            .unwrap_or(0.0)
            .min(high.map(|v| v.0).unwrap_or(0.0));
        let hi = low
            .map(|v| v.1)
            .unwrap_or(1.0)
            .max(high.map(|v| v.1).unwrap_or(1.0));
        let hi = crate::layout::resolve_y_domain_max(spec, hi);
        (lo, hi)
    };
    let hi = if hi > min { hi } else { min + 1.0 };
    Some(LinearScale::new(min, hi, plot.y + plot.height, plot.y))
}

fn layer_color<T: Theme>(layer: &OverlayLayer, theme: &T) -> String {
    layer
        .series_style
        .iter()
        .find_map(|s| s.color.clone())
        .unwrap_or_else(|| theme.series_color(1).to_string())
}

fn layer_opacity(layer: &OverlayLayer, default: f64) -> f64 {
    layer
        .series_style
        .iter()
        .find_map(|s| s.fill_opacity)
        .unwrap_or(default)
        .clamp(0.0, 1.0)
}

/// 渲染区间带图层（上下界填充带）。
pub fn render_band<T: Theme>(
    base: &ChartSpec,
    layer: &OverlayLayer,
    theme: &T,
    data: &DataTable,
    shared_domain: Option<(f64, f64)>,
) -> Result<ChartOutput, ComponentError> {
    let layout = compute_layout(base, theme, data);
    let plot = &layout.plot_area;
    let low_name = layer
        .y_field
        .clone()
        .or_else(|| base.encoding.y.as_ref().map(|f| f.name.clone()))
        .unwrap_or_default();
    let high_name = layer.y_field_to.clone().unwrap_or_else(|| low_name.clone());
    let (Some((xmap, xcol)), Some(lowcol), Some(highcol), Some(ys)) = (
        x_map_of(base, data, plot),
        data.get_column(&low_name),
        data.get_column(&high_name),
        y_scale_for(base, data, &low_name, &high_name, plot, shared_domain),
    ) else {
        return Ok(ChartOutput::new());
    };
    let color = layer_color(layer, theme);
    let opacity = layer_opacity(layer, 0.22);
    let mut output = RenderOutput::new();
    let mut hits = Vec::new();
    let mut pairs: Vec<(f64, f64, f64, f64, usize)> = Vec::new();
    for row in 0..data.row_count() {
        let Some(x) = xmap.map_row(&xcol, row) else {
            continue;
        };
        let (Some(low), Some(high)) = (
            lowcol
                .get(row)
                .and_then(|v| v.as_numeric().or_else(|| v.as_timestamp())),
            highcol
                .get(row)
                .and_then(|v| v.as_numeric().or_else(|| v.as_timestamp())),
        ) else {
            continue;
        };
        let y_low = ys.map(low);
        let y_high = ys.map(high);
        pairs.push((x, y_low, y_high, (low - high).abs(), row));
    }
    if pairs.is_empty() {
        return Ok(ChartOutput::new());
    }
    pairs.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
    let mut upper: Vec<PathSegment> = Vec::new();
    let mut lower: Vec<PathSegment> = Vec::new();
    for (i, (x, y_low, y_high, _, _)) in pairs.iter().enumerate() {
        let (top, bottom) = if y_high < y_low {
            (*y_high, *y_low)
        } else {
            (*y_low, *y_high)
        };
        if i == 0 {
            upper.push(PathSegment::MoveTo(*x, top));
        } else {
            upper.push(PathSegment::LineTo(*x, top));
        }
        lower.push(PathSegment::LineTo(*x, bottom));
    }
    let mut segments = upper;
    for seg in lower.into_iter().rev() {
        segments.push(seg);
    }
    segments.push(PathSegment::Close);
    let fill = if opacity < 1.0 {
        FillStyle::Color(with_alpha(&color, opacity))
    } else {
        FillStyle::Color(color.clone())
    };
    output.add_command(DrawCmd::Path {
        segments,
        fill: Some(fill),
        stroke: None,
        dash: None,
        line_cap: None,
        id: None,
    });

    let bw = xmap.band_width(plot, pairs.len());
    for (x, y_low, y_high, _, row) in pairs {
        let top = y_low.min(y_high);
        let height = (y_low - y_high).abs().max(2.0);
        let row_data: Vec<FieldValue> = data
            .columns
            .iter()
            .filter_map(|c| c.values.get(row).cloned())
            .collect();
        hits.push(
            HitRegion::from_rect(x - bw / 2.0, top, bw, height, row, None, row_data)
                .with_hover(deneb_core::HoverEffect::brighten(0.08)),
        );
    }
    let mut layers = RenderLayers::new();
    layers.update_layer(deneb_core::LayerKind::Data, output);
    Ok(ChartOutput {
        layers,
        hit_regions: hits,
    })
}

/// 渲染误差棒图层（上下界竖线 + 帽线）。
pub fn render_error_bar<T: Theme>(
    base: &ChartSpec,
    layer: &OverlayLayer,
    theme: &T,
    data: &DataTable,
    shared_domain: Option<(f64, f64)>,
) -> Result<ChartOutput, ComponentError> {
    let layout = compute_layout(base, theme, data);
    let plot = &layout.plot_area;
    let low_name = layer
        .y_field
        .clone()
        .or_else(|| base.encoding.y.as_ref().map(|f| f.name.clone()))
        .unwrap_or_default();
    let high_name = layer.y_field_to.clone().unwrap_or_else(|| low_name.clone());
    let (Some((xmap, xcol)), Some(lowcol), Some(highcol), Some(ys)) = (
        x_map_of(base, data, plot),
        data.get_column(&low_name),
        data.get_column(&high_name),
        y_scale_for(base, data, &low_name, &high_name, plot, shared_domain),
    ) else {
        return Ok(ChartOutput::new());
    };
    let color = layer_color(layer, theme);
    let stroke_width = layer
        .series_style
        .iter()
        .find_map(|s| s.stroke_width)
        .unwrap_or(1.5)
        .clamp(0.75, 6.0);
    let mut output = RenderOutput::new();
    let mut hits = Vec::new();
    for row in 0..data.row_count() {
        let Some(x) = xmap.map_row(&xcol, row) else {
            continue;
        };
        let (Some(low), Some(high)) = (
            lowcol
                .get(row)
                .and_then(|v| v.as_numeric().or_else(|| v.as_timestamp())),
            highcol
                .get(row)
                .and_then(|v| v.as_numeric().or_else(|| v.as_timestamp())),
        ) else {
            continue;
        };
        let y1 = ys.map(low);
        let y2 = ys.map(high);
        let (top, bottom) = if y1 < y2 { (y1, y2) } else { (y2, y1) };
        output.add_command(DrawCmd::Path {
            segments: vec![PathSegment::MoveTo(x, top), PathSegment::LineTo(x, bottom)],
            fill: None,
            stroke: Some(StrokeStyle::WithWidth {
                color: color.clone(),
                width: stroke_width,
            }),
            dash: None,
            line_cap: Some("round".to_string()),
            id: None,
        });
        let cap = 5.0;
        for y in [top, bottom] {
            output.add_command(DrawCmd::Path {
                segments: vec![
                    PathSegment::MoveTo(x - cap, y),
                    PathSegment::LineTo(x + cap, y),
                ],
                fill: None,
                stroke: Some(StrokeStyle::WithWidth {
                    color: color.clone(),
                    width: stroke_width,
                }),
                dash: None,
                line_cap: Some("round".to_string()),
                id: None,
            });
        }
        let row_data: Vec<FieldValue> = data
            .columns
            .iter()
            .filter_map(|c| c.values.get(row).cloned())
            .collect();
        hits.push(
            HitRegion::from_rect(
                x - cap - 2.0,
                top,
                (cap + 2.0) * 2.0,
                (bottom - top).max(8.0),
                row,
                None,
                row_data,
            )
            .with_hover(deneb_core::HoverEffect::brighten(0.08)),
        );
    }
    let mut layers = RenderLayers::new();
    layers.update_layer(deneb_core::LayerKind::Data, output);
    Ok(ChartOutput {
        layers,
        hit_regions: hits,
    })
}
