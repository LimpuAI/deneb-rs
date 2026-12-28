//! dataZoom 滑块组件渲染：x 轴底部滑动缩放条（含缩略预览/双把手/选中窗）
//! 与 y 轴右侧纵向滑动缩放条；交互命中区携带轨道几何与把手角色。

use crate::annotations::numeric_range;
use crate::layout::{format_timestamp_pattern, LayoutResult, TickCalculator};
use crate::spec::{ChartSpec, DataZoomAxis, DataZoomConfig, SpecViewport};
use crate::theme::Theme;
use deneb_core::{
    with_alpha, BoundingBox, Column, DataTable, DataType, DrawCmd, FieldValue, FillStyle, Gradient,
    GradientKind, GradientStop, HitRegion, PathSegment, RenderOutput, StrokeStyle, TextAnchor,
    TextBaseline, TextStyle,
};

#[derive(Clone, Copy, Debug)]
struct Rect64 {
    x: f64,
    y: f64,
    w: f64,
    h: f64,
}

fn slider_hit(bounds: (f64, f64, f64, f64), axis: &str, role: &str, track: Rect64) -> HitRegion {
    HitRegion::new(
        0,
        None,
        BoundingBox::new(bounds.0, bounds.1, bounds.2, bounds.3),
        Vec::new(),
    )
    .with_part("datazoom")
    .with_meta("axis", FieldValue::Text(axis.to_string()))
    .with_meta("role", FieldValue::Text(role.to_string()))
    .with_meta("track_x", FieldValue::Numeric(track.x))
    .with_meta("track_y", FieldValue::Numeric(track.y))
    .with_meta("track_w", FieldValue::Numeric(track.w))
    .with_meta("track_h", FieldValue::Numeric(track.h))
}

fn value_color<T: Theme>(dz: &DataZoomConfig, theme: &T) -> String {
    dz.color
        .clone()
        .unwrap_or_else(|| theme.series_color(0).to_string())
}

fn track_background<T: Theme>(dz: &DataZoomConfig, theme: &T) -> String {
    dz.background
        .clone()
        .unwrap_or_else(|| with_alpha(theme.foreground_color(), 0.04))
}

fn unique_categories(col: &Column) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for v in &col.values {
        if let Some(text) = v.as_text() {
            if !out.iter().any(|x| x == text) {
                out.push(text.to_string());
            }
        }
    }
    out
}

fn format_axis_fraction(
    spec: &ChartSpec,
    data: &DataTable,
    axis: DataZoomAxis,
    frac: f64,
) -> String {
    let field = match axis {
        DataZoomAxis::X => spec.encoding.x.as_ref(),
        DataZoomAxis::Y => spec.encoding.y.as_ref(),
    };
    let Some(field) = field else {
        return String::new();
    };
    let Some(col) = data.get_column(&field.name) else {
        return String::new();
    };
    let frac = frac.clamp(0.0, 1.0);
    match col.data_type {
        DataType::Nominal | DataType::Ordinal => {
            let cats = unique_categories(col);
            if cats.is_empty() {
                return String::new();
            }
            let idx = ((cats.len() - 1) as f64 * frac).round() as usize;
            cats[idx.min(cats.len() - 1)].clone()
        }
        DataType::Temporal
            if axis == DataZoomAxis::X && crate::chart::shared::categorical_x_mark(&spec.mark) =>
        {
            let pattern = axis_time_format_x(spec);
            let mut cats: Vec<String> = Vec::new();
            for v in &col.values {
                let Some(text) =
                    crate::chart::shared::category_text_with_pattern(v, pattern.as_deref())
                else {
                    continue;
                };
                if !cats.iter().any(|c| c == &text) {
                    cats.push(text);
                }
            }
            if cats.is_empty() {
                return String::new();
            }
            let idx = ((cats.len() - 1) as f64 * frac).round() as usize;
            cats[idx.min(cats.len() - 1)].clone()
        }
        DataType::Temporal => {
            let Some((min, max)) = numeric_range(col) else {
                return String::new();
            };
            let v = min + (max - min) * frac;
            let pattern = match axis {
                DataZoomAxis::X => axis_time_format_x(spec),
                DataZoomAxis::Y => axis_time_format_y(spec),
            };
            format_timestamp_pattern(v, pattern.as_deref().unwrap_or("%Y/%m/%d"))
        }
        DataType::Quantitative => {
            let Some((min, max)) = numeric_range(col) else {
                return String::new();
            };
            TickCalculator::format_number(min + (max - min) * frac)
        }
    }
}

fn axis_time_format_x(spec: &ChartSpec) -> Option<String> {
    spec.parts
        .as_ref()
        .and_then(|p| p.axis_x.as_ref())
        .and_then(|a| a.time_format.clone())
        .or_else(|| {
            spec.axis_config
                .as_ref()
                .and_then(|c| c.x.as_ref())
                .and_then(|a| a.time_format.clone())
        })
}

fn axis_time_format_y(spec: &ChartSpec) -> Option<String> {
    spec.parts
        .as_ref()
        .and_then(|p| p.axis_y.as_ref())
        .and_then(|a| a.time_format.clone())
        .or_else(|| {
            spec.axis_config
                .as_ref()
                .and_then(|c| c.y.as_ref())
                .and_then(|a| a.time_format.clone())
        })
}

fn overview_segments(
    spec: &ChartSpec,
    data: &DataTable,
    track: Rect64,
) -> Option<(Vec<PathSegment>, f64, f64)> {
    let x_field = spec.encoding.x.as_ref()?.name.as_str();
    let y_field = match spec.encoding.y.as_ref() {
        Some(field) => field.name.as_str(),
        None if spec.mark == crate::spec::Mark::Candlestick => {
            spec.encoding.close.as_ref()?.name.as_str()
        }
        None => return None,
    };
    let x_col = data.get_column(x_field)?;
    let y_col = data.get_column(y_field)?;
    let categorical_x = crate::chart::shared::categorical_x_mark(&spec.mark);
    let mut rows: Vec<(f64, f64)> = Vec::new();
    let mut ordinal = 0usize;
    for row in 0..data.row_count() {
        let x = if categorical_x {
            x_col.get(row).and_then(|v| {
                crate::chart::shared::category_text(v).map(|_| {
                    ordinal += 1;
                    ordinal as f64
                })
            })
        } else {
            x_col.get(row).and_then(|v| {
                v.as_numeric().or_else(|| v.as_timestamp()).or_else(|| {
                    v.as_text().map(|_| {
                        ordinal += 1;
                        ordinal as f64
                    })
                })
            })
        };
        let y = y_col
            .get(row)
            .and_then(|v| v.as_numeric().or_else(|| v.as_timestamp()));
        if let (Some(x), Some(y)) = (x, y) {
            if x.is_finite() && y.is_finite() {
                rows.push((x, y));
            }
        }
    }
    if rows.len() < 2 {
        return None;
    }
    let x_min = rows.iter().map(|r| r.0).fold(f64::INFINITY, f64::min);
    let x_max = rows.iter().map(|r| r.0).fold(f64::NEG_INFINITY, f64::max);
    let y_min = rows.iter().map(|r| r.1).fold(f64::INFINITY, f64::min);
    let y_max = rows.iter().map(|r| r.1).fold(f64::NEG_INFINITY, f64::max);
    if !(x_max > x_min) || !(y_max > y_min) {
        return None;
    }
    rows.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
    let pad_y = 3.0;
    let usable_h = (track.h - pad_y * 2.0).max(1.0);
    let mut upper: Vec<(f64, f64)> = Vec::with_capacity(rows.len());
    for (x, y) in rows {
        let tx = (x - x_min) / (x_max - x_min);
        let ty = (y - y_min) / (y_max - y_min);
        upper.push((
            track.x + tx * track.w,
            track.y + pad_y + (1.0 - ty) * usable_h,
        ));
    }
    let mut line = Vec::with_capacity(upper.len() + 3);
    line.push(PathSegment::MoveTo(upper[0].0, upper[0].1));
    for &(x, y) in upper.iter().skip(1) {
        line.push(PathSegment::LineTo(x, y));
    }
    let baseline = track.y + track.h - pad_y;
    line.push(PathSegment::LineTo(upper[upper.len() - 1].0, baseline));
    line.push(PathSegment::LineTo(upper[0].0, baseline));
    line.push(PathSegment::Close);
    Some((line, track.x, baseline))
}

fn draw_handle(output: &mut RenderOutput, rect: Rect64, accent: &str, bg: &str, horizontal: bool) {
    output.add_command(DrawCmd::Rect {
        x: rect.x,
        y: rect.y,
        width: rect.w,
        height: rect.h,
        fill: Some(FillStyle::Color(accent.to_string())),
        stroke: Some(StrokeStyle::WithWidth {
            color: bg.to_string(),
            width: 1.0,
        }),
        corner_radius: Some(3.0),
        corner_radii: None,
        id: None,
    });
    // 中央抓握线（两条细白线）
    if horizontal {
        let cx = rect.x + rect.w / 2.0;
        let cy = rect.y + rect.h / 2.0;
        for dx in [-1.5, 1.5] {
            output.add_command(DrawCmd::Path {
                segments: vec![
                    PathSegment::MoveTo(cx + dx, cy - 5.0),
                    PathSegment::LineTo(cx + dx, cy + 5.0),
                ],
                fill: None,
                stroke: Some(StrokeStyle::Color(with_alpha("#ffffff", 0.85))),
                dash: None,
                line_cap: Some("round".to_string()),
                id: None,
            });
        }
    } else {
        let cx = rect.x + rect.w / 2.0;
        let cy = rect.y + rect.h / 2.0;
        for dy in [-1.5, 1.5] {
            output.add_command(DrawCmd::Path {
                segments: vec![
                    PathSegment::MoveTo(cx - 5.0, cy + dy),
                    PathSegment::LineTo(cx + 5.0, cy + dy),
                ],
                fill: None,
                stroke: Some(StrokeStyle::Color(with_alpha("#ffffff", 0.85))),
                dash: None,
                line_cap: Some("round".to_string()),
                id: None,
            });
        }
    }
}

fn render_one_x<T: Theme>(
    spec: &ChartSpec,
    theme: &T,
    data: &DataTable,
    layout: &LayoutResult,
    dz: &DataZoomConfig,
    viewport: Option<SpecViewport>,
    output: &mut RenderOutput,
    hits: &mut Vec<HitRegion>,
) {
    let plot = &layout.plot_area;
    let size = dz.effective_size();
    let track = Rect64 {
        x: plot.x,
        y: (spec.height - size - 8.0).max(0.0),
        w: plot.width.max(24.0),
        h: size,
    };
    let accent = value_color(dz, theme);
    let bg = track_background(dz, theme);
    let start = viewport.map(|v| v.x_min).unwrap_or(0.0).clamp(0.0, 1.0);
    let end = viewport.map(|v| v.x_max).unwrap_or(1.0).clamp(start, 1.0);
    let track_rect = track;

    // 轨道底
    output.add_command(DrawCmd::Rect {
        x: track.x,
        y: track.y,
        width: track.w,
        height: track.h,
        fill: Some(FillStyle::Color(bg.clone())),
        stroke: Some(StrokeStyle::WithWidth {
            color: with_alpha(theme.grid_color(), 0.7),
            width: 1.0,
        }),
        corner_radius: Some(6.0),
        corner_radii: None,
        id: None,
    });

    // 缩略预览
    if dz.mini_chart.unwrap_or(true) {
        if let Some((segments, gx, baseline)) = overview_segments(spec, data, track) {
            let top_y = track.y + 3.0;
            output.add_command(DrawCmd::Path {
                segments,
                fill: Some(FillStyle::Gradient(Gradient {
                    kind: GradientKind::Linear {
                        x0: gx,
                        y0: top_y,
                        x1: gx,
                        y1: baseline,
                    },
                    stops: vec![
                        GradientStop::new(0.0, with_alpha(&accent, 0.24)),
                        GradientStop::new(1.0, with_alpha(&accent, 0.03)),
                    ],
                })),
                stroke: Some(StrokeStyle::WithWidth {
                    color: with_alpha(&accent, 0.75),
                    width: 1.0,
                }),
                dash: None,
                line_cap: Some("round".to_string()),
                id: None,
            });
        }
    }

    let x0 = track.x + start * track.w;
    let x1 = track.x + end * track.w;
    let window_w = (x1 - x0).max(2.0);
    output.add_command(DrawCmd::Rect {
        x: x0,
        y: track.y,
        width: window_w,
        height: track.h,
        fill: Some(FillStyle::Color(with_alpha(&accent, 0.14))),
        stroke: Some(StrokeStyle::WithWidth {
            color: accent.clone(),
            width: 1.0,
        }),
        corner_radius: Some(3.0),
        corner_radii: None,
        id: None,
    });

    let handle_w = 6.0;
    let hx0 = (x0 - handle_w / 2.0).clamp(track.x, track.x + track.w - handle_w);
    let hx1 = (x1 - handle_w / 2.0).clamp(track.x, track.x + track.w - handle_w);
    draw_handle(
        output,
        Rect64 {
            x: hx0,
            y: track.y,
            w: handle_w,
            h: track.h,
        },
        &accent,
        theme.background_color(),
        true,
    );
    draw_handle(
        output,
        Rect64 {
            x: hx1,
            y: track.y,
            w: handle_w,
            h: track.h,
        },
        &accent,
        theme.background_color(),
        true,
    );

    // 起止值标签（轨道上方）
    let fs = theme.tick_font_size();
    let label_y = track.y - 5.0;
    let start_text = format_axis_fraction(spec, data, DataZoomAxis::X, start);
    let end_text = format_axis_fraction(spec, data, DataZoomAxis::X, end);
    if !start_text.is_empty() {
        output.add_command(DrawCmd::Text {
            x: (x0 + 1.0).clamp(track.x, track.x + track.w),
            y: label_y,
            content: start_text,
            style: TextStyle::new()
                .with_font_size(fs)
                .with_font_family(theme.font_family())
                .with_fill(FillStyle::Color(theme.foreground_color().to_string())),
            anchor: TextAnchor::Start,
            baseline: TextBaseline::Bottom,
        });
    }
    if !end_text.is_empty() {
        output.add_command(DrawCmd::Text {
            x: (x1 - 1.0).clamp(track.x, track.x + track.w),
            y: label_y,
            content: end_text,
            style: TextStyle::new()
                .with_font_size(fs)
                .with_font_family(theme.font_family())
                .with_fill(FillStyle::Color(theme.foreground_color().to_string())),
            anchor: TextAnchor::End,
            baseline: TextBaseline::Bottom,
        });
    }

    // 命中区：把手 → 窗口 → 轨道（首命中优先）
    hits.push(slider_hit(
        (hx0 - 5.0, track.y - 4.0, handle_w + 10.0, track.h + 8.0),
        "x",
        "start",
        track_rect,
    ));
    hits.push(slider_hit(
        (hx1 - 5.0, track.y - 4.0, handle_w + 10.0, track.h + 8.0),
        "x",
        "end",
        track_rect,
    ));
    hits.push(slider_hit(
        (x0, track.y, window_w, track.h),
        "x",
        "window",
        track_rect,
    ));
    hits.push(slider_hit(
        (track.x, track.y, track.w, track.h),
        "x",
        "track",
        track_rect,
    ));
}

fn render_one_y<T: Theme>(
    spec: &ChartSpec,
    theme: &T,
    data: &DataTable,
    layout: &LayoutResult,
    dz: &DataZoomConfig,
    viewport: Option<SpecViewport>,
    output: &mut RenderOutput,
    hits: &mut Vec<HitRegion>,
) {
    let plot = &layout.plot_area;
    let size = dz.effective_size();
    let track = Rect64 {
        x: (spec.width - size - 8.0).max(0.0),
        y: plot.y,
        w: size,
        h: plot.height.max(24.0),
    };
    let accent = value_color(dz, theme);
    let bg = track_background(dz, theme);
    let start = viewport.map(|v| v.y_min).unwrap_or(0.0).clamp(0.0, 1.0);
    let end = viewport.map(|v| v.y_max).unwrap_or(1.0).clamp(start, 1.0);
    let track_rect = track;

    output.add_command(DrawCmd::Rect {
        x: track.x,
        y: track.y,
        width: track.w,
        height: track.h,
        fill: Some(FillStyle::Color(bg)),
        stroke: Some(StrokeStyle::WithWidth {
            color: with_alpha(theme.grid_color(), 0.7),
            width: 1.0,
        }),
        corner_radius: Some(6.0),
        corner_radii: None,
        id: None,
    });
    // 中轴对称点线（弱缩略指示）
    if dz.mini_chart.unwrap_or(true) {
        output.add_command(DrawCmd::Path {
            segments: vec![
                PathSegment::MoveTo(track.x + track.w / 2.0, track.y + 4.0),
                PathSegment::LineTo(track.x + track.w / 2.0, track.y + track.h - 4.0),
            ],
            fill: None,
            stroke: Some(StrokeStyle::Color(with_alpha(&accent, 0.28))),
            dash: Some(vec![3.0, 3.0]),
            line_cap: Some("butt".to_string()),
            id: None,
        });
    }

    let y_top = track.y + (1.0 - end) * track.h;
    let y_bottom = track.y + (1.0 - start) * track.h;
    let window_h = (y_bottom - y_top).max(2.0);
    output.add_command(DrawCmd::Rect {
        x: track.x,
        y: y_top,
        width: track.w,
        height: window_h,
        fill: Some(FillStyle::Color(with_alpha(&accent, 0.14))),
        stroke: Some(StrokeStyle::WithWidth {
            color: accent.clone(),
            width: 1.0,
        }),
        corner_radius: Some(3.0),
        corner_radii: None,
        id: None,
    });

    let handle_h = 6.0;
    let hy_top = (y_top - handle_h / 2.0).clamp(track.y, track.y + track.h - handle_h);
    let hy_bottom = (y_bottom - handle_h / 2.0).clamp(track.y, track.y + track.h - handle_h);
    draw_handle(
        output,
        Rect64 {
            x: track.x,
            y: hy_top,
            w: track.w,
            h: handle_h,
        },
        &accent,
        theme.background_color(),
        false,
    );
    draw_handle(
        output,
        Rect64 {
            x: track.x,
            y: hy_bottom,
            w: track.w,
            h: handle_h,
        },
        &accent,
        theme.background_color(),
        false,
    );

    let fs = theme.tick_font_size();
    let start_text = format_axis_fraction(spec, data, DataZoomAxis::Y, start);
    let end_text = format_axis_fraction(spec, data, DataZoomAxis::Y, end);
    if !start_text.is_empty() {
        output.add_command(DrawCmd::Text {
            x: track.x - 4.0,
            y: y_bottom,
            content: start_text,
            style: TextStyle::new()
                .with_font_size(fs)
                .with_font_family(theme.font_family())
                .with_fill(FillStyle::Color(theme.foreground_color().to_string())),
            anchor: TextAnchor::End,
            baseline: TextBaseline::Middle,
        });
    }
    if !end_text.is_empty() {
        output.add_command(DrawCmd::Text {
            x: track.x - 4.0,
            y: y_top,
            content: end_text,
            style: TextStyle::new()
                .with_font_size(fs)
                .with_font_family(theme.font_family())
                .with_fill(FillStyle::Color(theme.foreground_color().to_string())),
            anchor: TextAnchor::End,
            baseline: TextBaseline::Middle,
        });
    }

    hits.push(slider_hit(
        (track.x - 4.0, hy_top - 5.0, track.w + 8.0, handle_h + 10.0),
        "y",
        "end",
        track_rect,
    ));
    hits.push(slider_hit(
        (
            track.x - 4.0,
            hy_bottom - 5.0,
            track.w + 8.0,
            handle_h + 10.0,
        ),
        "y",
        "start",
        track_rect,
    ));
    hits.push(slider_hit(
        (track.x, y_top, track.w, window_h),
        "y",
        "window",
        track_rect,
    ));
    hits.push(slider_hit(
        (track.x, track.y, track.w, track.h),
        "y",
        "track",
        track_rect,
    ));
}

/// 渲染全部 dataZoom 滑块与命中区。
pub fn render_data_zoom<T: Theme>(
    spec: &ChartSpec,
    theme: &T,
    data: &DataTable,
    layout: &LayoutResult,
    viewport: Option<SpecViewport>,
) -> (RenderOutput, Vec<HitRegion>) {
    let mut output = RenderOutput::new();
    let mut hits: Vec<HitRegion> = Vec::new();
    let mut seen_x = false;
    let mut seen_y = false;
    for dz in &spec.data_zoom {
        if !dz.show {
            continue;
        }
        match dz.axis {
            DataZoomAxis::X if !seen_x => {
                seen_x = true;
                render_one_x(
                    spec,
                    theme,
                    data,
                    layout,
                    dz,
                    viewport,
                    &mut output,
                    &mut hits,
                );
            }
            DataZoomAxis::Y if !seen_y => {
                seen_y = true;
                render_one_y(
                    spec,
                    theme,
                    data,
                    layout,
                    dz,
                    viewport,
                    &mut output,
                    &mut hits,
                );
            }
            _ => {}
        }
    }
    (output, hits)
}
