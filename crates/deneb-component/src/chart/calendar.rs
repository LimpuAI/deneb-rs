//! 日历热力 — v6 新图族（日期网格）
//!
//! 通道: x = 日期（"YYYY-MM-DD" 文本或秒/天时间戳），y = 强度（quantitative）。

use crate::chart::{shared, ChartOutput};
use crate::error::ComponentError;
use crate::layout::{effective_margin, PlotArea};
use crate::spec::ChartSpec;
use crate::theme::Theme;
use deneb_core::*;

pub struct CalendarChart;

impl CalendarChart {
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
                reason: "calendar requires x".into(),
            })?;
        let y_field = spec
            .encoding
            .y
            .as_ref()
            .ok_or_else(|| ComponentError::InvalidConfig {
                reason: "calendar requires y".into(),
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

        let mut entries: Vec<(i64, usize, f64)> = Vec::new();
        for row in 0..data.row_count() {
            let value = y_col.get(row).and_then(|v| v.as_numeric()).unwrap_or(0.0);
            let Some(day) = x_col.get(row).and_then(parse_day) else {
                continue;
            };
            entries.push((day, row, value));
        }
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
        let mut data_cmds = RenderOutput::new();
        let mut hit_regions = Vec::new();
        if entries.is_empty() {
            layers.update_layer(LayerKind::Data, data_cmds);
            return Ok(ChartOutput {
                layers,
                hit_regions,
            });
        }
        entries.sort_by_key(|(day, _, _)| *day);
        let min_day = entries.first().map(|e| e.0).unwrap_or(0);
        let max_day = entries.last().map(|e| e.0).unwrap_or(min_day);
        let start_weekday = weekday(min_day);
        let offset_start = min_day - start_weekday;
        let total_days = (max_day - offset_start + 1).max(1);
        let weeks = ((total_days + 6) / 7).max(1);
        let gap = 2.0;
        let cell_w = ((plot_area.width - gap * (weeks as f64 - 1.0)) / weeks as f64).max(2.0);
        let cell_h = ((plot_area.height - gap * 6.0) / 7.0).max(2.0);
        let max_val = entries.iter().map(|e| e.2).fold(f64::MIN, f64::max);
        let min_val = entries.iter().map(|e| e.2).fold(f64::MAX, f64::min);
        let palette = theme.palette(2);
        let low = palette
            .first()
            .cloned()
            .unwrap_or_else(|| theme.grid_color().to_string());
        let high = palette
            .get(1)
            .cloned()
            .unwrap_or_else(|| theme.foreground_color().to_string());

        for &(day, row, value) in &entries {
            let col = ((day - offset_start) / 7) as f64;
            let row_in_week = weekday(day);
            let x = plot_area.x + col * (cell_w + gap);
            let y = plot_area.y + row_in_week as f64 * (cell_h + gap);
            let t = if max_val > min_val {
                ((value - min_val) / (max_val - min_val)).clamp(0.0, 1.0)
            } else {
                1.0
            };
            let fill = deneb_core::color::mix_toward(&low, &high, t);
            data_cmds.add_command(DrawCmd::Rect {
                x,
                y,
                width: cell_w,
                height: cell_h,
                fill: Some(FillStyle::Color(fill)),
                stroke: None,
                corner_radius: Some(2.0),
                corner_radii: None,
                id: Some(row as u32),
            });
            let datum: Vec<FieldValue> = data
                .columns
                .iter()
                .filter_map(|c| c.get(row).cloned())
                .collect();
            hit_regions.push(
                HitRegion::from_rect(x, y, cell_w, cell_h, row, None, datum)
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

/// 解析日期为 Unix 日（1970-01-01 起）；支持 "YYYY-MM-DD" 文本与秒/天数值。
fn parse_day(v: &FieldValue) -> Option<i64> {
    match v {
        FieldValue::Timestamp(secs) => Some((*secs / 86400.0).floor() as i64),
        FieldValue::Numeric(n) => Some(*n as i64),
        FieldValue::Text(s) => {
            let s = s.trim();
            let date = s.split('T').next().unwrap_or(s);
            let mut parts = date.split('-');
            let y: i64 = parts.next()?.parse().ok()?;
            let m: i64 = parts.next()?.parse().ok()?;
            let d: i64 = parts.next()?.parse().ok()?;
            if !(1..=12).contains(&m) || !(1..=31).contains(&d) {
                return None;
            }
            Some(days_from_civil(y, m, d))
        }
        _ => None,
    }
}

/// weekday: 0 = Sunday .. 6 = Saturday（1970-01-01 为 Thursday = 4）
fn weekday(day: i64) -> i64 {
    (day + 4).rem_euclid(7)
}

/// Howard Hinnant civil date → days since 1970-01-01
fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let mp = (m + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146097 + doe - 719468
}
