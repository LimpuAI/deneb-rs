//! 网络图 — v6 新图族（确定性 force / circular 布局）
//!
//! 通道: x = source，y = target，size = 权重（可选，缺省 1），color = 分组（可选）。

use crate::chart::{shared, ChartOutput};
use crate::error::ComponentError;
use crate::layout::{effective_margin, PlotArea};
use crate::spec::ChartSpec;
use crate::theme::Theme;
use deneb_core::*;
use std::collections::BTreeMap;

pub struct NetworkChart;

impl NetworkChart {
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
                reason: "network requires x (source)".into(),
            })?;
        let y_field = spec
            .encoding
            .y
            .as_ref()
            .ok_or_else(|| ComponentError::InvalidConfig {
                reason: "network requires y (target)".into(),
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
        let size_col = spec
            .encoding
            .size
            .as_ref()
            .and_then(|f| data.get_column(&f.name));
        let color_col = spec
            .encoding
            .color
            .as_ref()
            .and_then(|f| data.get_column(&f.name));

        let mut node_index: BTreeMap<String, usize> = BTreeMap::new();
        let mut node_names: Vec<String> = Vec::new();
        let mut node_group: Vec<String> = Vec::new();
        let mut links: Vec<(usize, usize, f64)> = Vec::new();
        let mut degree: Vec<usize> = Vec::new();

        for row in 0..data.row_count() {
            let Some(source) = x_col.get(row).and_then(value_to_text) else {
                continue;
            };
            let Some(target) = y_col.get(row).and_then(value_to_text) else {
                continue;
            };
            let weight = size_col
                .and_then(|c| c.get(row))
                .and_then(|v| v.as_numeric())
                .filter(|v| v.is_finite() && *v > 0.0)
                .unwrap_or(1.0);
            let group = color_col
                .and_then(|c| c.get(row))
                .and_then(value_to_text)
                .unwrap_or_default();
            let mut get_node = |name: String| -> usize {
                if let Some(&i) = node_index.get(&name) {
                    return i;
                }
                let i = node_names.len();
                node_index.insert(name.clone(), i);
                node_names.push(name);
                node_group.push(String::new());
                degree.push(0);
                i
            };
            let si = get_node(source);
            let ti = get_node(target);
            if !group.is_empty() {
                if node_group[si].is_empty() {
                    node_group[si] = group.clone();
                }
                if node_group[ti].is_empty() {
                    node_group[ti] = group.clone();
                }
            }
            degree[si] += 1;
            degree[ti] += 1;
            links.push((si, ti, weight));
        }

        let margin = effective_margin(spec, theme);
        let plot_area = PlotArea {
            x: margin.left + 12.0,
            y: margin.top + 12.0,
            width: (spec.width - margin.horizontal() - 24.0).max(1.0),
            height: (spec.height - margin.vertical() - 24.0).max(1.0),
        };
        let mut layers = RenderLayers::new();
        layers.update_layer(
            LayerKind::Background,
            shared::render_background_with_border(spec, theme, &plot_area),
        );
        let mut data_cmds = RenderOutput::new();
        let mut hit_regions = Vec::new();

        if node_names.is_empty() {
            layers.update_layer(LayerKind::Data, data_cmds);
            return Ok(ChartOutput {
                layers,
                hit_regions,
            });
        }
        let layout = spec.network_layout.as_deref().unwrap_or("force");
        let positions = if layout == "circular" {
            circular_layout(node_names.len(), &plot_area)
        } else {
            force_layout(node_names.len(), &links, &plot_area)
        };

        // 边
        for &(si, ti, weight) in &links {
            let (sx, sy) = positions[si];
            let (tx, ty) = positions[ti];
            let width = (0.5 + weight.sqrt() * 0.3).clamp(0.5, 3.0);
            data_cmds.add_command(DrawCmd::Path {
                segments: vec![PathSegment::MoveTo(sx, sy), PathSegment::LineTo(tx, ty)],
                fill: None,
                stroke: Some(StrokeStyle::WithWidth {
                    color: with_alpha(theme.foreground_color(), 0.28),
                    width,
                }),
                dash: None,
                line_cap: Some("round".into()),
                id: None,
            });
        }

        let groups: Vec<String> = {
            let mut seen = Vec::new();
            for g in &node_group {
                if !seen.contains(g) {
                    seen.push(g.clone());
                }
            }
            seen
        };
        let palette = theme.palette(groups.len().max(1));
        let mut node_r = Vec::with_capacity(node_names.len());
        let mut node_fill = Vec::with_capacity(node_names.len());
        for (i, name) in node_names.iter().enumerate() {
            let g = &node_group[i];
            let gi = groups.iter().position(|x| x == g).unwrap_or(0);
            let color = palette
                .get(gi % palette.len())
                .cloned()
                .unwrap_or_else(|| theme.foreground_color().to_string());
            node_fill.push(color.clone());
            let r = (3.5 + (degree[i] as f64).sqrt() * 1.5).min(14.0);
            node_r.push(r);
            let (x, y) = positions[i];
            data_cmds.add_command(DrawCmd::Circle {
                cx: x,
                cy: y,
                r,
                fill: Some(FillStyle::Color(color)),
                stroke: Some(StrokeStyle::Color(theme.background_color().to_string())),
                id: Some(i as u32),
            });
            if node_names.len() <= 30 || degree[i] > 1 {
                data_cmds.add_command(DrawCmd::Text {
                    x: x + r + 3.0,
                    y,
                    content: name.clone(),
                    style: TextStyle::new()
                        .with_font_size(theme.tick_font_size())
                        .with_font_family(theme.font_family())
                        .with_fill(FillStyle::Color(theme.foreground_color().to_string())),
                    anchor: TextAnchor::Start,
                    baseline: TextBaseline::Middle,
                });
            }
            let mut datum = Vec::new();
            if let Some(col) = data.get_column(&x_field.name) {
                // 取首个匹配 source/target 的 row 字段作为近似 datum
                let row = (0..data.row_count())
                    .find(|&r| {
                        x_col.get(r).and_then(value_to_text).as_deref() == Some(name.as_str())
                            || y_col.get(r).and_then(value_to_text).as_deref()
                                == Some(name.as_str())
                    })
                    .unwrap_or(0);
                for c in &data.columns {
                    let _ = col;
                    if let Some(v) = c.get(row) {
                        datum.push(v.clone());
                    }
                }
            }
            if datum.is_empty() {
                datum.push(FieldValue::Text(name.clone()));
                datum.push(FieldValue::Numeric(degree[i] as f64));
            }
            hit_regions.push(
                HitRegion::from_point(x, y, r.max(4.0), i, None, datum)
                    .with_hover(HoverEffect::brighten(0.08)),
            );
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

fn value_to_text(v: &FieldValue) -> Option<String> {
    match v {
        FieldValue::Text(s) => Some(s.clone()),
        FieldValue::Numeric(n) => Some(format!("{n}")),
        FieldValue::Timestamp(n) => Some(format!("{n}")),
        FieldValue::Bool(b) => Some(b.to_string()),
        FieldValue::Null => None,
    }
}

fn circular_layout(n: usize, area: &PlotArea) -> Vec<(f64, f64)> {
    let cx = area.x + area.width / 2.0;
    let cy = area.y + area.height / 2.0;
    let radius = (area.width.min(area.height) * 0.42).max(1.0);
    (0..n)
        .map(|i| {
            let a =
                (i as f64 / n.max(1) as f64) * std::f64::consts::TAU - std::f64::consts::FRAC_PI_2;
            (cx + radius * a.cos(), cy + radius * a.sin())
        })
        .collect()
}

fn force_layout(n: usize, links: &[(usize, usize, f64)], area: &PlotArea) -> Vec<(f64, f64)> {
    let mut pos = circular_layout(n, area);
    if n <= 1 {
        return pos;
    }
    let cx = area.x + area.width / 2.0;
    let cy = area.y + area.height / 2.0;
    let k = ((area.width * area.height) / n as f64).sqrt() * 0.65;
    let mut temp = k * 0.35;
    for _ in 0..80 {
        let mut disp = vec![(0.0, 0.0); n];
        for i in 0..n {
            for j in (i + 1)..n {
                let dx = pos[i].0 - pos[j].0;
                let dy = pos[i].1 - pos[j].1;
                let dist = dx.hypot(dy).max(0.01);
                let force = if dist < 1.0 {
                    20.0
                } else {
                    k * k / (dist * 1.0)
                };
                let fx = dx / dist * force * 0.25;
                let fy = dy / dist * force * 0.25;
                disp[i].0 += fx;
                disp[i].1 += fy;
                disp[j].0 -= fx;
                disp[j].1 -= fy;
            }
        }
        for &(s, t, w) in links {
            let dx = pos[t].0 - pos[s].0;
            let dy = pos[t].1 - pos[s].1;
            let dist = dx.hypot(dy).max(0.01);
            let force = dist * dist / k.max(1.0) * (0.6 + w.sqrt() * 0.1);
            let fx = dx / dist * force;
            let fy = dy / dist * force;
            disp[s].0 += fx;
            disp[s].1 += fy;
            disp[t].0 -= fx;
            disp[t].1 -= fy;
        }
        for i in 0..n {
            // 向中心引力
            disp[i].0 += (cx - pos[i].0) * 0.005;
            disp[i].1 += (cy - pos[i].1) * 0.005;
            let d = disp[i].0.hypot(disp[i].1).max(0.01);
            let step = d.min(temp);
            pos[i].0 += disp[i].0 / d * step;
            pos[i].1 += disp[i].1 / d * step;
            // 边界钳制
            let margin = 18.0;
            pos[i].0 = pos[i]
                .0
                .clamp(area.x + margin, area.x + area.width - margin);
            pos[i].1 = pos[i]
                .1
                .clamp(area.y + margin, area.y + area.height - margin);
        }
        temp = (temp * 0.96).max(0.2);
    }
    pos
}
