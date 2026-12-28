//! 平行坐标 — v6 新图族（多维轴 + 每实体折线）

use crate::chart::{shared, ChartOutput};
use crate::error::ComponentError;
use crate::layout::{effective_margin, PlotArea};
use crate::spec::ChartSpec;
use crate::theme::Theme;
use deneb_core::*;

pub struct ParallelChart;

impl ParallelChart {
    pub fn render<T: Theme>(
        spec: &ChartSpec,
        theme: &T,
        data: &DataTable,
    ) -> Result<ChartOutput, ComponentError> {
        let x_field = spec
            .encoding
            .x
            .as_ref()
            .ok_or_else(|| ComponentError::InvalidConfig {
                reason: "parallel requires x label".into(),
            })?;
        let _x_col =
            data.get_column(&x_field.name)
                .ok_or_else(|| ComponentError::InvalidConfig {
                    reason: format!("x field '{}' not found in data", x_field.name),
                })?;
        let dims: Vec<String> = if !spec.dimensions.is_empty() {
            spec.dimensions.clone()
        } else {
            data.columns
                .iter()
                .filter(|c| c.name != x_field.name && c.data_type == DataType::Quantitative)
                .map(|c| c.name.clone())
                .collect()
        };
        if dims.is_empty() {
            return Err(ComponentError::InvalidConfig {
                reason: "parallel requires numeric dimension columns".into(),
            });
        }
        for d in &dims {
            if data.get_column(d).is_none() {
                return Err(ComponentError::InvalidConfig {
                    reason: format!("dimension field '{d}' not found in data"),
                });
            }
        }
        let margin = effective_margin(spec, theme);
        let plot_area = PlotArea {
            x: margin.left + 20.0,
            y: margin.top + 12.0,
            width: (spec.width - margin.horizontal() - 40.0).max(1.0),
            height: (spec.height - margin.vertical() - 24.0).max(1.0),
        };
        let mut layers = RenderLayers::new();
        layers.update_layer(
            LayerKind::Background,
            shared::render_background_with_border(spec, theme, &plot_area),
        );
        let mut grid_cmds = RenderOutput::new();
        let mut axis_cmds = RenderOutput::new();
        let mut data_cmds = RenderOutput::new();
        let mut hit_regions = Vec::new();

        let ranges: Vec<(f64, f64)> = dims
            .iter()
            .map(|d| {
                let col = data.get_column(d).expect("validated");
                let mut min = f64::INFINITY;
                let mut max = f64::NEG_INFINITY;
                for v in &col.values {
                    if let Some(n) = v.as_numeric() {
                        if n.is_finite() {
                            min = min.min(n);
                            max = max.max(n);
                        }
                    }
                }
                if !min.is_finite() || !max.is_finite() {
                    (0.0, 1.0)
                } else if (max - min).abs() < 1e-9 {
                    (min - 1.0, max + 1.0)
                } else {
                    (min, max)
                }
            })
            .collect();
        let palette = theme.palette(data.row_count().max(1));
        let color_col = spec
            .encoding
            .color
            .as_ref()
            .and_then(|f| data.get_column(&f.name));

        for (di, dim) in dims.iter().enumerate() {
            let x = if dims.len() > 1 {
                plot_area.x + plot_area.width * di as f64 / (dims.len() - 1) as f64
            } else {
                plot_area.x + plot_area.width / 2.0
            };
            grid_cmds.add_command(DrawCmd::Path {
                segments: vec![
                    PathSegment::MoveTo(x, plot_area.y),
                    PathSegment::LineTo(x, plot_area.y + plot_area.height),
                ],
                fill: None,
                stroke: Some(theme.grid_stroke()),
                dash: theme.grid_dash(),
                line_cap: None,
                id: None,
            });
            axis_cmds.add_command(DrawCmd::Text {
                x,
                y: plot_area.y - 6.0,
                content: dim.clone(),
                style: TextStyle::new()
                    .with_font_size(theme.tick_font_size())
                    .with_font_family(theme.font_family())
                    .with_fill(FillStyle::Color(theme.foreground_color().to_string())),
                anchor: TextAnchor::Middle,
                baseline: TextBaseline::Bottom,
            });
            let (min, max) = ranges[di];
            for frac in [0.0, 1.0] {
                let value = min + (max - min) * frac;
                axis_cmds.add_command(DrawCmd::Text {
                    x: x + 4.0,
                    y: plot_area.y + plot_area.height * (1.0 - frac),
                    content: format_number(value),
                    style: TextStyle::new()
                        .with_font_size(theme.tick_font_size())
                        .with_font_family(theme.font_family())
                        .with_fill(FillStyle::Color(theme.foreground_color().to_string())),
                    anchor: TextAnchor::Start,
                    baseline: TextBaseline::Middle,
                });
            }
        }

        for row in 0..data.row_count() {
            let color = color_col
                .and_then(|c| c.get(row))
                .and_then(|v| v.as_text())
                .map(|s| s.to_string())
                .unwrap_or_else(|| palette[row % palette.len()].clone());
            let mut pts = Vec::new();
            for (di, dim) in dims.iter().enumerate() {
                let col = data.get_column(dim).expect("validated");
                let value = col
                    .get(row)
                    .and_then(|v| v.as_numeric())
                    .unwrap_or(f64::NAN);
                if !value.is_finite() {
                    continue;
                }
                let (min, max) = ranges[di];
                let t = ((value - min) / (max - min)).clamp(0.0, 1.0);
                let x = if dims.len() > 1 {
                    plot_area.x + plot_area.width * di as f64 / (dims.len() - 1) as f64
                } else {
                    plot_area.x + plot_area.width / 2.0
                };
                let y = plot_area.y + plot_area.height * (1.0 - t);
                pts.push((x, y, value));
            }
            if pts.len() < 2 {
                continue;
            }
            let mut segs = vec![PathSegment::MoveTo(pts[0].0, pts[0].1)];
            for p in &pts[1..] {
                segs.push(PathSegment::LineTo(p.0, p.1));
            }
            data_cmds.add_command(DrawCmd::Path {
                segments: segs,
                fill: None,
                stroke: Some(StrokeStyle::WithWidth { color, width: 1.6 }),
                dash: None,
                line_cap: Some("round".into()),
                id: Some(row as u32),
            });
            for &(px, py, _) in &pts {
                data_cmds.add_command(DrawCmd::Circle {
                    cx: px,
                    cy: py,
                    r: 2.5,
                    fill: Some(FillStyle::Color(theme.background_color().to_string())),
                    stroke: Some(StrokeStyle::Color(theme.foreground_color().to_string())),
                    id: Some(row as u32),
                });
            }
            let min_x = pts.iter().map(|p| p.0).fold(f64::INFINITY, f64::min);
            let max_x = pts.iter().map(|p| p.0).fold(f64::NEG_INFINITY, f64::max);
            let min_y = pts.iter().map(|p| p.1).fold(f64::INFINITY, f64::min);
            let max_y = pts.iter().map(|p| p.1).fold(f64::NEG_INFINITY, f64::max);
            let mut datum = Vec::new();
            for col in &data.columns {
                if let Some(v) = col.get(row) {
                    datum.push(v.clone());
                }
            }
            hit_regions.push(
                HitRegion::from_rect(
                    min_x - 2.0,
                    min_y - 2.0,
                    (max_x - min_x + 4.0).max(4.0),
                    (max_y - min_y + 4.0).max(4.0),
                    row,
                    None,
                    datum,
                )
                .with_hover(HoverEffect::brighten(0.08)),
            );
        }
        layers.update_layer(LayerKind::Grid, grid_cmds);
        layers.update_layer(LayerKind::Axis, axis_cmds);
        layers.update_layer(LayerKind::Data, data_cmds);
        if let Some(title) = &spec.title {
            layers.update_layer(
                LayerKind::Title,
                shared::render_title(theme, title, &plot_area),
            );
        }
        Ok(ChartOutput {
            layers,
            hit_regions,
        })
    }
}

fn format_number(v: f64) -> String {
    if v.fract() == 0.0 && v.abs() < 1e9 {
        format!("{}", v as i64)
    } else {
        format!("{:.2}", v)
            .trim_end_matches('0')
            .trim_end_matches('.')
            .to_string()
    }
}
