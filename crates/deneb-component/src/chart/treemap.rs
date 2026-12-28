//! 矩形树图（两层布局）— v6 新图族
//!
//! 通道: x = 叶标签（nominal），y = 权重（quantitative），color = 父分组
//! （可选 nominal；缺省单组）。面积与权重成正比；父组标题带 + 叶矩形。

use crate::chart::{shared, ChartOutput};
use crate::error::ComponentError;
use crate::layout::{effective_margin, PlotArea};
use crate::spec::ChartSpec;
use crate::theme::Theme;
use deneb_core::*;
use std::collections::BTreeMap;

pub struct TreemapChart;

impl TreemapChart {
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
                reason: "treemap requires x".into(),
            })?;
        let y_field = spec
            .encoding
            .y
            .as_ref()
            .ok_or_else(|| ComponentError::InvalidConfig {
                reason: "treemap requires y".into(),
            })?;
        let x_col =
            data.get_column(&x_field.name)
                .ok_or_else(|| ComponentError::InvalidConfig {
                    reason: format!("x field '{}' not found in data", x_field.name),
                })?;
        let y_col =
            data.get_column(&y_field.name)
                .ok_or_else(|| ComponentError::InvalidConfig {
                    reason: format!("y field '{}' not found in data", y_field.name),
                })?;
        let color_col = spec
            .encoding
            .color
            .as_ref()
            .and_then(|f| data.get_column(&f.name));
        let margin = effective_margin(spec, theme);
        let plot_area = PlotArea {
            x: margin.left,
            y: margin.top,
            width: (spec.width - margin.horizontal()).max(1.0),
            height: (spec.height - margin.vertical()).max(1.0),
        };
        let mut layers = RenderLayers::new();
        layers.update_layer(
            LayerKind::Background,
            shared::render_background_with_border(spec, theme, &plot_area),
        );

        let mut groups: BTreeMap<String, Vec<usize>> = BTreeMap::new();
        let mut group_order: Vec<String> = Vec::new();
        for row in 0..data.row_count() {
            let val = y_col.get(row).and_then(|v| v.as_numeric()).unwrap_or(0.0);
            if val <= 0.0 {
                continue;
            }
            let group = color_col
                .and_then(|c| c.get(row))
                .and_then(|v| v.as_text())
                .unwrap_or("Total")
                .to_string();
            if !groups.contains_key(&group) {
                group_order.push(group.clone());
            }
            groups.entry(group).or_default().push(row);
        }

        let palette = theme.palette(group_order.len().max(1));
        let mut data_cmds = RenderOutput::new();
        let mut hit_regions = Vec::new();
        let group_total: f64 = groups
            .values()
            .flat_map(|rows| rows.iter())
            .filter_map(|&r| y_col.get(r).and_then(|v| v.as_numeric()))
            .sum();
        if group_total <= 0.0 {
            layers.update_layer(LayerKind::Data, data_cmds);
            return Ok(ChartOutput {
                layers,
                hit_regions,
            });
        }

        let group_weights: Vec<f64> = group_order
            .iter()
            .map(|g| {
                groups[g]
                    .iter()
                    .filter_map(|&r| y_col.get(r).and_then(|v| v.as_numeric()))
                    .sum::<f64>()
                    / group_total
            })
            .collect();
        let group_boxes = slice_layout(
            &group_weights,
            plot_area.x,
            plot_area.y,
            plot_area.width,
            plot_area.height,
        );
        let header_h = 18.0;

        for (gi, group) in group_order.iter().enumerate() {
            let (gx, gy, gw, gh) = group_boxes[gi];
            let gcolor = palette
                .get(gi % palette.len())
                .cloned()
                .unwrap_or_else(|| theme.foreground_color().to_string());
            data_cmds.add_command(DrawCmd::Rect {
                x: gx,
                y: gy,
                width: gw,
                height: gh,
                fill: Some(FillStyle::Color(with_alpha(&gcolor, 0.12))),
                stroke: Some(StrokeStyle::Color(theme.foreground_color().to_string())),
                corner_radius: Some(3.0),
                corner_radii: None,
                id: None,
            });
            if gh > header_h {
                data_cmds.add_command(DrawCmd::Text {
                    x: gx + 6.0,
                    y: gy + 4.0,
                    content: group.clone(),
                    style: TextStyle::new()
                        .with_font_size(theme.label_font_size())
                        .with_font_family(theme.font_family())
                        .with_fill(FillStyle::Color(theme.foreground_color().to_string())),
                    anchor: TextAnchor::Start,
                    baseline: TextBaseline::Top,
                });
            }
            let top = header_h.min(gh * 0.25);
            let leaf_area = PlotArea {
                x: gx + 2.0,
                y: gy + top,
                width: (gw - 4.0).max(1.0),
                height: (gh - top - 2.0).max(1.0),
            };
            let rows = &groups[group];
            let leaf_total: f64 = rows
                .iter()
                .filter_map(|&r| y_col.get(r).and_then(|v| v.as_numeric()))
                .sum();
            let leaf_weights: Vec<f64> = rows
                .iter()
                .map(|&r| {
                    y_col.get(r).and_then(|v| v.as_numeric()).unwrap_or(0.0) / leaf_total.max(1e-9)
                })
                .collect();
            let leaf_boxes = slice_layout(
                &leaf_weights,
                leaf_area.x,
                leaf_area.y,
                leaf_area.width,
                leaf_area.height,
            );
            for (li, &row_idx) in rows.iter().enumerate() {
                let (bx, by, bw, bh) = leaf_boxes[li];
                let label = x_col.get(row_idx).and_then(|v| v.as_text()).unwrap_or("");
                let value = y_col
                    .get(row_idx)
                    .and_then(|v| v.as_numeric())
                    .unwrap_or(0.0);
                data_cmds.add_command(DrawCmd::Rect {
                    x: bx + 1.0,
                    y: by + 1.0,
                    width: (bw - 2.0).max(0.0),
                    height: (bh - 2.0).max(0.0),
                    fill: Some(FillStyle::Color(with_alpha(&gcolor, 0.72))),
                    stroke: Some(StrokeStyle::Color(theme.background_color().to_string())),
                    corner_radius: Some(2.0),
                    corner_radii: None,
                    id: Some(row_idx as u32),
                });
                if bw > 44.0 && bh > 16.0 {
                    data_cmds.add_command(DrawCmd::Text {
                        x: bx + 5.0,
                        y: by + 4.0,
                        content: format!("{label} {value:.0}"),
                        style: TextStyle::new()
                            .with_font_size(theme.tick_font_size())
                            .with_font_family(theme.font_family())
                            .with_fill(FillStyle::Color(theme.background_color().to_string())),
                        anchor: TextAnchor::Start,
                        baseline: TextBaseline::Top,
                    });
                }
                let datum: Vec<FieldValue> = data
                    .columns
                    .iter()
                    .filter_map(|c| c.get(row_idx).cloned())
                    .collect();
                hit_regions.push(
                    HitRegion::from_rect(bx, by, bw, bh, row_idx, None, datum)
                        .with_hover(HoverEffect::brighten(0.08)),
                );
            }
        }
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

/// 确定性二分切片（面积正比于权重）
fn slice_layout(weights: &[f64], x: f64, y: f64, w: f64, h: f64) -> Vec<(f64, f64, f64, f64)> {
    let mut out = vec![(x, y, w, h); weights.len()];
    fn rec(
        idx: &[usize],
        weights: &[f64],
        x: f64,
        y: f64,
        w: f64,
        h: f64,
        out: &mut [(f64, f64, f64, f64)],
    ) {
        if idx.is_empty() {
            return;
        }
        if idx.len() == 1 {
            out[idx[0]] = (x, y, w, h);
            return;
        }
        let total: f64 = idx.iter().map(|&i| weights[i]).sum();
        if total <= 0.0 {
            for &i in idx {
                out[i] = (x, y, 0.0, 0.0);
            }
            return;
        }
        let mut acc = 0.0;
        let mut split = idx.len() - 1;
        for (k, &i) in idx.iter().enumerate() {
            acc += weights[i];
            if acc >= total / 2.0 {
                split = (k + 1).clamp(1, idx.len() - 1);
                break;
            }
        }
        let left_total: f64 = idx[..split].iter().map(|&i| weights[i]).sum();
        let frac = (left_total / total).clamp(0.0, 1.0);
        if w >= h {
            let lw = w * frac;
            rec(&idx[..split], weights, x, y, lw, h, out);
            rec(&idx[split..], weights, x + lw, y, w - lw, h, out);
        } else {
            let lh = h * frac;
            rec(&idx[..split], weights, x, y, w, lh, out);
            rec(&idx[split..], weights, x, y + lh, w, h - lh, out);
        }
    }
    let idx: Vec<usize> = (0..weights.len()).collect();
    rec(&idx, weights, x, y, w, h, &mut out);
    out
}
