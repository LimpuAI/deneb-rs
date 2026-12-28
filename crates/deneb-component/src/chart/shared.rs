//! Shared rendering helpers for chart types
//!
//! Extracts duplicated background, grid, axes, and title rendering logic
//! that is identical across multiple chart types.

use crate::layout::{effective_margin, LayoutResult, Orientation, PlotArea};
use crate::spec::{ChartSpec, ReferenceAxis, ReferenceLineStyle, ReferenceValue};
use crate::theme::Theme;
use deneb_core::*;
use std::collections::{HashMap, HashSet};

/// 类别轴值文本（Text/Numeric/Timestamp/Bool 共用;Timestamp 按日期归档）。
///
/// 数据解析器把 ISO 日期字符串推断为 `FieldValue::Timestamp`；类别型图表
/// （bar/candlestick 等）必须与布局轴、视口过滤共用同一套类别文本，避免
/// `as_text()` 对时间戳返回 None 造成类目丢失或标签变成行号。
pub(crate) fn category_text(value: &FieldValue) -> Option<String> {
    category_text_with_pattern(value, None)
}

/// 带时间格式模板的类别文本（`timeFormat` 面）；其余类型同 [`category_text`]。
pub(crate) fn category_text_with_pattern(
    value: &FieldValue,
    time_pattern: Option<&str>,
) -> Option<String> {
    match value {
        FieldValue::Text(s) => Some(s.clone()),
        FieldValue::Numeric(n) => Some(if n.fract() == 0.0 && n.abs() < 1e15 {
            format!("{}", *n as i64)
        } else {
            format!("{n}")
        }),
        FieldValue::Timestamp(ts) => Some(crate::layout::format_timestamp_pattern(
            *ts,
            time_pattern.unwrap_or("%Y-%m-%d"),
        )),
        FieldValue::Bool(b) => Some(b.to_string()),
        FieldValue::Null => None,
    }
}

/// 类别带 X 轴 mark（bar/candlestick）：Temporal 列也走离散类目刻度与
/// 视口切片，避免时间刻度与 BandScale 图形位置失配。
pub(crate) fn categorical_x_mark(mark: &crate::spec::Mark) -> bool {
    matches!(
        mark,
        crate::spec::Mark::Bar | crate::spec::Mark::Candlestick
    )
}

/// 轴刻度字号解析单点（v5 per-chart font-size）：`spec.font_size` 覆盖
/// 优先，缺省主题 tick 档。轴/标签字号消费点一律经此取值。
pub fn axis_tick_font_size<T: Theme>(spec: &ChartSpec, theme: &T) -> f64 {
    spec.font_size.unwrap_or_else(|| theme.tick_font_size())
}

/// 轴标题文本解析单点（v5 axis title 面）。
///
/// 优先级：轴样式 `title` 声明 > 字段 `title` > 字段名（既有回落）。
/// 声明空串 = 隐藏标题（数据字段名如 schema 键 "v" 不再入画——旋转 90°
/// 的短字段名在轴带内读作孤立碎片字形）；声明非空 = 覆盖文本；
/// 未声明 = 既有行为。返回 None = 不渲染标题。
pub(crate) fn axis_title_text<'a>(
    declared: Option<&str>,
    field_title: Option<&'a str>,
    field_name: &'a str,
) -> Option<std::borrow::Cow<'a, str>> {
    match declared {
        Some("") => None,
        Some(text) => Some(std::borrow::Cow::Owned(text.to_string())),
        None => Some(
            field_title
                .map(std::borrow::Cow::Borrowed)
                .unwrap_or_else(|| std::borrow::Cow::Borrowed(field_name)),
        ),
    }
}

/// 轴标题/图例字号解析单点（v5 per-chart font-size）：`spec.font_size`
/// 覆盖优先，缺省主题 label 档。
pub fn axis_label_font_size<T: Theme>(spec: &ChartSpec, theme: &T) -> f64 {
    spec.font_size.unwrap_or_else(|| theme.label_font_size())
}

/// 网格可见性判定（v5 grid 面）：`axis_config.grid.show = Some(false)`
/// 全隐网格线；其余显示。grid 发射点一律经此取值。
pub fn grid_visible(spec: &ChartSpec) -> bool {
    spec.axis_config
        .as_ref()
        .map(|cfg| cfg.grid_visible())
        .unwrap_or(true)
}

/// 每轴网格可见性判定（x = x 刻度竖线 / y = y 刻度横线）：轴显式声明
/// 恒胜全局 `show`；都缺席 = 显示。grid 发射点按线方向取轴——
/// `render_grid_horizontal` 只发 y 横线、`render_cartesian_grid_and_axes`
/// 两向各按本轴取值（轴未声明时随全局，`show:false` 仍全隐）。
fn grid_axis_visible(spec: &ChartSpec, x_axis: bool) -> bool {
    let Some(cfg) = spec.axis_config.as_ref() else {
        return true;
    };
    if x_axis {
        cfg.grid_x_visible()
    } else {
        cfg.grid_y_visible()
    }
}

/// Render chart background only (full-width rect, no plot area border).
///
/// Used by charts that don't need a plot area border frame
/// (line, scatter, area, pie, radar).
pub fn render_background<T: Theme>(spec: &ChartSpec, theme: &T) -> RenderOutput {
    // 透明底 = 卡面融合态——不铺整图底色（line/scatter/area/pie/radar
    // 无外框，chrome 只有底色一张）。
    if theme.background_is_transparent() {
        return RenderOutput::new();
    }
    RenderOutput::from_commands(vec![DrawCmd::Rect {
        x: 0.0,
        y: 0.0,
        width: spec.width,
        height: spec.height,
        fill: Some(FillStyle::Color(theme.background_color().to_string())),
        stroke: None,
        corner_radius: None,
        corner_radii: None,
        id: None,
    }])
}

/// Render chart background with plot area border.
///
/// Used by cartesian charts that draw a frame around the plot area
/// (bar, histogram, box_plot, strip, candlestick, waterfall, heatmap, etc.).
pub fn render_background_with_border<T: Theme>(
    spec: &ChartSpec,
    theme: &T,
    plot_area: &PlotArea,
) -> RenderOutput {
    let mut output = RenderOutput::new();

    // 透明底 = 卡面融合态——整图底色与 plot 外框**同源关闭**
    //（宿主 AiX `style.background: "transparent"` 即此语义；底在时框
    // 在、底关时框悬空孤立，一并去）。
    if theme.background_is_transparent() {
        return output;
    }

    // Full chart background
    output.add_command(DrawCmd::Rect {
        x: 0.0,
        y: 0.0,
        width: spec.width,
        height: spec.height,
        fill: Some(FillStyle::Color(theme.background_color().to_string())),
        stroke: None,
        corner_radius: None,
        corner_radii: None,
        id: None,
    });

    // Plot area border
    output.add_command(DrawCmd::Rect {
        x: plot_area.x,
        y: plot_area.y,
        width: plot_area.width,
        height: plot_area.height,
        fill: None,
        stroke: Some(StrokeStyle::Color(theme.foreground_color().to_string())),
        corner_radius: None,
        corner_radii: None,
        id: None,
    });

    output
}

/// Render horizontal grid lines (Y-axis tick positions).
///
/// Used by bar-style charts that only draw horizontal grid lines.
pub fn render_grid_horizontal<T: Theme>(
    spec: &ChartSpec,
    theme: &T,
    tick_positions: &[f64],
    plot_area: &PlotArea,
) -> RenderOutput {
    let mut output = RenderOutput::new();
    // v5 grid 面:y 横线按 y 轴档取值(轴显式声明恒胜全局 show)
    if !grid_axis_visible(spec, false) {
        return output;
    }
    let dash = theme.grid_dash();

    for &y_pos in tick_positions {
        output.add_command(DrawCmd::Path {
            segments: vec![
                PathSegment::MoveTo(plot_area.x, y_pos),
                PathSegment::LineTo(plot_area.x + plot_area.width, y_pos),
            ],
            fill: None,
            stroke: Some(theme.grid_stroke()),
            dash: dash.clone(),
            line_cap: None,
            id: None,
        });
    }

    output
}

/// Render standard cartesian axes with tick marks, labels, and optional axis titles.
///
/// Returns `(grid_output, axis_output)` tuple.
/// Grid includes both vertical (X ticks) and horizontal (Y ticks) grid lines.
/// Axes include axis lines, tick labels, but no tick marks and no axis titles.
///
/// Used by line, scatter, area charts.
pub fn render_cartesian_grid_and_axes<T: Theme>(
    spec: &ChartSpec,
    layout: &LayoutResult,
    theme: &T,
) -> (RenderOutput, RenderOutput) {
    let mut grid_commands = Vec::new();
    let mut axis_commands = Vec::new();
    // v5 grid 面:两向各按本轴档取值(轴显式声明恒胜全局 show;轴件照常发射 — 显隐独立)
    let grid_emit_x = grid_axis_visible(spec, true);
    let grid_emit_y = grid_axis_visible(spec, false);
    let grid_dash = theme.grid_dash();
    let tick_font = axis_tick_font_size(spec, theme);

    // X axis: vertical grid lines + axis line + tick labels
    if let Some(x_axis) = &layout.x_axis {
        // Vertical grid lines(v5 grid 面门控——x 轴档)
        for &pos in x_axis.tick_positions.iter().filter(|_| grid_emit_x) {
            grid_commands.push(DrawCmd::Path {
                segments: vec![
                    PathSegment::MoveTo(pos, layout.plot_area.y),
                    PathSegment::LineTo(pos, layout.plot_area.y + layout.plot_area.height),
                ],
                fill: None,
                stroke: Some(theme.grid_stroke().clone()),
                dash: grid_dash.clone(),
                line_cap: None,
                id: None,
            });
        }

        // Axis line + tick labels(show=false 只隐轴件,grid 保留 — ECharts splitLine 语义)
        if x_axis.show && crate::scene::axis_x_visible(spec) {
            let top = x_axis.orientation == Orientation::Top;
            axis_commands.push(DrawCmd::Path {
                segments: vec![
                    PathSegment::MoveTo(layout.plot_area.x, x_axis.position),
                    PathSegment::LineTo(
                        layout.plot_area.x + layout.plot_area.width,
                        x_axis.position,
                    ),
                ],
                fill: None,
                stroke: Some(theme.axis_stroke().clone()),
                dash: None,
                line_cap: None,
                id: None,
            });

            // Tick labels (no tick marks);top 轴标签在线上方
            let tick_size = theme.layout_config().tick_length;
            for (i, &pos) in x_axis.tick_positions.iter().enumerate() {
                if let Some(label) = x_axis.tick_labels.get(i) {
                    let (y, baseline) = if top {
                        (x_axis.position - tick_size - 2.0, TextBaseline::Bottom)
                    } else {
                        (x_axis.position + tick_size + 2.0, TextBaseline::Top)
                    };
                    let mut label_style = TextStyle::new()
                        .with_font_size(tick_font)
                        .with_font_family(theme.font_family())
                        .with_fill(FillStyle::Color(theme.foreground_color().to_string()));
                    if let Some(rot) = x_axis.label_rotate {
                        label_style = label_style.with_rotation(rot);
                    }
                    axis_commands.push(DrawCmd::Text {
                        x: pos,
                        y,
                        content: label.clone(),
                        style: label_style,
                        anchor: TextAnchor::Middle,
                        baseline,
                    });
                }
            }
        }
    }

    // Y axis: horizontal grid lines + axis line + tick labels
    if let Some(y_axis) = &layout.y_axis {
        // Horizontal grid lines(v5 grid 面门控)
        for &pos in y_axis.tick_positions.iter().filter(|_| grid_emit_y) {
            grid_commands.push(DrawCmd::Path {
                segments: vec![
                    PathSegment::MoveTo(layout.plot_area.x, pos),
                    PathSegment::LineTo(layout.plot_area.x + layout.plot_area.width, pos),
                ],
                fill: None,
                stroke: Some(theme.grid_stroke().clone()),
                dash: grid_dash.clone(),
                line_cap: None,
                id: None,
            });
        }

        // Axis line + tick labels(show=false 只隐轴件,grid 保留)
        if y_axis.show && crate::scene::axis_y_visible(spec) {
            let right = y_axis.orientation == Orientation::Right;
            axis_commands.push(DrawCmd::Path {
                segments: vec![
                    PathSegment::MoveTo(y_axis.position, layout.plot_area.y),
                    PathSegment::LineTo(
                        y_axis.position,
                        layout.plot_area.y + layout.plot_area.height,
                    ),
                ],
                fill: None,
                stroke: Some(theme.axis_stroke().clone()),
                dash: None,
                line_cap: None,
                id: None,
            });

            // Tick labels (no tick marks);right 轴标签在线右侧
            let tick_size = theme.layout_config().tick_length;
            for (i, &pos) in y_axis.tick_positions.iter().enumerate() {
                if let Some(label) = y_axis.tick_labels.get(i) {
                    let (x, anchor) = if right {
                        (y_axis.position + tick_size + 2.0, TextAnchor::Start)
                    } else {
                        (y_axis.position - tick_size - 2.0, TextAnchor::End)
                    };
                    axis_commands.push(DrawCmd::Text {
                        x,
                        y: pos,
                        content: label.clone(),
                        style: TextStyle::new()
                            .with_font_size(theme.tick_font_size())
                            .with_font_family(theme.font_family())
                            .with_fill(FillStyle::Color(theme.foreground_color().to_string())),
                        anchor,
                        baseline: TextBaseline::Middle,
                    });
                }
            }
        }
    }

    (
        RenderOutput::from_commands(grid_commands),
        RenderOutput::from_commands(axis_commands),
    )
}

/// Render standard axes with tick marks, tick labels, and optional axis titles.
///
/// When `include_y_axis_title` is true, draws a Y-axis field title
/// (used by bar, box_plot, strip). When false, omits it
/// (used by histogram, candlestick).
pub fn render_axes<T: Theme>(
    spec: &ChartSpec,
    theme: &T,
    layout: &LayoutResult,
    plot_area: &PlotArea,
    include_y_axis_title: bool,
) -> RenderOutput {
    let mut output = RenderOutput::new();
    // v5 per-chart 覆盖:字号(font_size)+ 边距(margin)— 标题带锚点与
    // 布局期 compute_layout 的 effective_margin 同源,不散落直读
    let tick_font = axis_tick_font_size(spec, theme);
    let label_font = axis_label_font_size(spec, theme);
    let margin = effective_margin(spec, theme);

    // X axis
    if let Some(x_axis) = &layout.x_axis {
        if x_axis.show && crate::scene::axis_x_visible(spec) {
            let top = x_axis.orientation == Orientation::Top;
            // Axis line
            output.add_command(DrawCmd::Path {
                segments: vec![
                    PathSegment::MoveTo(plot_area.x, x_axis.position),
                    PathSegment::LineTo(plot_area.x + plot_area.width, x_axis.position),
                ],
                fill: None,
                stroke: Some(theme.axis_stroke()),
                dash: None,
                line_cap: None,
                id: None,
            });

            // Tick marks and labels(top 轴刻度/标签在线上方)
            let tick_size = theme.layout_config().tick_length;
            for (tick_pos, label) in x_axis.tick_positions.iter().zip(x_axis.tick_labels.iter()) {
                // Tick mark
                let tick_end = if top {
                    x_axis.position - tick_size
                } else {
                    x_axis.position + tick_size
                };
                output.add_command(DrawCmd::Path {
                    segments: vec![
                        PathSegment::MoveTo(*tick_pos, x_axis.position),
                        PathSegment::LineTo(*tick_pos, tick_end),
                    ],
                    fill: None,
                    stroke: Some(theme.axis_stroke()),
                    dash: None,
                    line_cap: None,
                    id: None,
                });

                // Tick label
                let mut text_style = TextStyle::new()
                    .with_font_size(tick_font)
                    .with_font_family(theme.font_family())
                    .with_fill(FillStyle::Color(theme.foreground_color().to_string()));
                if let Some(rot) = x_axis.label_rotate {
                    text_style = text_style.with_rotation(rot);
                }

                let (label_y, baseline) = if top {
                    (x_axis.position - tick_size - 5.0, TextBaseline::Bottom)
                } else {
                    (x_axis.position + tick_size + 5.0, TextBaseline::Top)
                };
                output.add_command(DrawCmd::Text {
                    x: *tick_pos,
                    y: label_y,
                    content: label.clone(),
                    style: text_style,
                    anchor: TextAnchor::Middle,
                    baseline,
                });
            }

            // X axis title(top 轴标题在绘图区上方)— 标题面解析单点
            // axis_title_text(轴样式声明 > 字段 title > 字段名;空串隐藏)
            if let Some(x_field) = &spec.encoding.x {
                let declared = spec
                    .axis_config
                    .as_ref()
                    .and_then(|cfg| cfg.x.as_ref())
                    .and_then(|s| s.title.as_deref());
                if let Some(title) =
                    axis_title_text(declared, x_field.title.as_deref(), &x_field.name)
                {
                    let label_style = TextStyle::new()
                        .with_font_size(label_font)
                        .with_font_family(theme.font_family())
                        .with_fill(FillStyle::Color(theme.foreground_color().to_string()));

                    let (title_y, baseline) = if top {
                        (plot_area.y - 5.0, TextBaseline::Bottom)
                    } else {
                        (
                            plot_area.y + plot_area.height + margin.bottom - 5.0,
                            TextBaseline::Bottom,
                        )
                    };
                    output.add_command(DrawCmd::Text {
                        x: plot_area.x + plot_area.width / 2.0,
                        y: title_y,
                        content: title.into_owned(),
                        style: label_style,
                        anchor: TextAnchor::Middle,
                        baseline,
                    });
                }
            }
        }
    }

    // Y axis
    if let Some(y_axis) = &layout.y_axis {
        if y_axis.show && crate::scene::axis_y_visible(spec) {
            let right = y_axis.orientation == Orientation::Right;
            // Axis line
            output.add_command(DrawCmd::Path {
                segments: vec![
                    PathSegment::MoveTo(y_axis.position, plot_area.y),
                    PathSegment::LineTo(y_axis.position, plot_area.y + plot_area.height),
                ],
                fill: None,
                stroke: Some(theme.axis_stroke()),
                dash: None,
                line_cap: None,
                id: None,
            });

            // Tick marks and labels(right 轴刻度/标签在线右侧)
            let tick_size = theme.layout_config().tick_length;
            for (tick_pos, label) in y_axis.tick_positions.iter().zip(y_axis.tick_labels.iter()) {
                // Tick mark
                let (tick_start, tick_end) = if right {
                    (y_axis.position, y_axis.position + tick_size)
                } else {
                    (y_axis.position - tick_size, y_axis.position)
                };
                output.add_command(DrawCmd::Path {
                    segments: vec![
                        PathSegment::MoveTo(tick_start, *tick_pos),
                        PathSegment::LineTo(tick_end, *tick_pos),
                    ],
                    fill: None,
                    stroke: Some(theme.axis_stroke()),
                    dash: None,
                    line_cap: None,
                    id: None,
                });

                // Tick label
                let mut text_style = TextStyle::new()
                    .with_font_size(tick_font)
                    .with_font_family(theme.font_family())
                    .with_fill(FillStyle::Color(theme.foreground_color().to_string()));
                if let Some(rot) = y_axis.label_rotate {
                    text_style = text_style.with_rotation(rot);
                }

                let (label_x, anchor) = if right {
                    (y_axis.position + tick_size + 5.0, TextAnchor::Start)
                } else {
                    (y_axis.position - tick_size - 5.0, TextAnchor::End)
                };
                output.add_command(DrawCmd::Text {
                    x: label_x,
                    y: *tick_pos,
                    content: label.clone(),
                    style: text_style,
                    anchor,
                    baseline: TextBaseline::Middle,
                });
            }

            // Y axis title (optional) — 竖排(270°,自下而上阅读,行业惯例)
            //
            // 水平排布时标题无法塞进左侧 margin(与刻度标签重叠或越界被宿主
            // 裁剪),竖排条带宽度 ≈ 字高,margin.left 扣除刻度标签后足以容纳。
            // anchor/baseline 取 Middle/Middle:旋转围绕 anchor 点,文字中心
            // 恰好落在 (x, plot 中线)。right 轴镜像:90° 旋转,位于右缘。
            // 标题面解析单点 axis_title_text(空串隐藏——短 schema 字段名
            // 竖排旋转后可读作孤立碎片字形,场景需可关)
            if include_y_axis_title {
                if let Some(y_field) = &spec.encoding.y {
                    let declared = spec
                        .axis_config
                        .as_ref()
                        .and_then(|cfg| cfg.y.as_ref())
                        .and_then(|s| s.title.as_deref());
                    if let Some(title) =
                        axis_title_text(declared, y_field.title.as_deref(), &y_field.name)
                    {
                        let (title_x, rotation) = if right {
                            (plot_area.x + plot_area.width + margin.right - 8.0, 90.0)
                        } else {
                            (plot_area.x - margin.left + 8.0, 270.0)
                        };
                        let label_style = TextStyle::new()
                            .with_font_size(label_font)
                            .with_font_family(theme.font_family())
                            .with_fill(FillStyle::Color(theme.foreground_color().to_string()))
                            .with_rotation(rotation);

                        output.add_command(DrawCmd::Text {
                            x: title_x,
                            y: plot_area.y + plot_area.height / 2.0,
                            content: title.into_owned(),
                            style: label_style,
                            anchor: TextAnchor::Middle,
                            baseline: TextBaseline::Middle,
                        });
                    }
                }
            }
        }
    }

    output
}

/// Render chart title centered above the plot area.
///
/// Used by almost all chart types (bar, histogram, box_plot, strip,
/// candlestick, waterfall, heatmap, sankey, chord, contour, line, scatter, area).
pub fn render_title<T: Theme>(theme: &T, title: &str, plot_area: &PlotArea) -> RenderOutput {
    let mut output = RenderOutput::new();

    let title_style = TextStyle::new()
        .with_font_size(theme.title_font_size())
        .with_font_family(theme.font_family())
        .with_font_weight(FontWeight::Bold)
        .with_fill(FillStyle::Color(theme.title_color().to_string()));

    output.add_command(DrawCmd::Text {
        x: plot_area.x + plot_area.width / 2.0,
        y: plot_area.y - 10.0,
        content: title.to_string(),
        style: title_style,
        anchor: TextAnchor::Middle,
        baseline: TextBaseline::Bottom,
    });

    output
}

/// 多系列图例层 — 色块 + 标签横排,绘制区上方右侧(label 字号档)。
///
/// 显隐判定在调用方(`ChartSpec::legend_visible`:v5 legend 面 None = ≥2
/// 系列自动 / Some(true) 恒显 / Some(false) 恒隐);条目宽度按
/// 8px 色块 + 6px 间隙 + 标签字符宽(字号 × 0.6 近似)估算,
/// 超出绘图宽度时截断条目(不换行 — 图表图例惯例)。
pub fn render_legend<T: Theme>(
    spec: &ChartSpec,
    theme: &T,
    labels: &[String],
    colors: &[String],
    plot_area: &PlotArea,
) -> RenderOutput {
    if labels.is_empty() || labels.len() != colors.len() {
        return RenderOutput::new();
    }
    let entries: Vec<(String, String, bool)> = labels
        .iter()
        .cloned()
        .zip(colors.iter().cloned())
        .map(|(label, color)| (label, color, false))
        .collect();
    render_legend_entries(spec, theme, &entries, plot_area)
}

/// 带隐藏态图例绘制：`entries` 为 `(label, color, dimmed)`。
///
/// 隐藏系列仍保留条目（色块与文字同时衰减到低透明），点击后可恢复。
pub fn render_legend_entries<T: Theme>(
    spec: &ChartSpec,
    theme: &T,
    entries: &[(String, String, bool)],
    plot_area: &PlotArea,
) -> RenderOutput {
    let mut output = RenderOutput::new();
    if entries.is_empty() {
        return output;
    }
    let fs = axis_label_font_size(spec, theme);
    let swatch = 10.0;
    let gap = 6.0;
    let item_gap = 14.0;
    let position = spec
        .parts
        .as_ref()
        .and_then(|p| p.legend.as_ref())
        .and_then(|l| l.position.as_deref())
        .unwrap_or("top");
    let max_rows = spec
        .parts
        .as_ref()
        .and_then(|p| p.legend.as_ref())
        .and_then(|l| l.max_rows)
        .unwrap_or(1)
        .clamp(1, 6) as usize;
    let push_item =
        |output: &mut RenderOutput, x: f64, cy: f64, label: &str, color: &str, dimmed: bool| {
            let swatch_color = if dimmed {
                deneb_core::with_alpha(color, 0.32)
            } else {
                color.to_string()
            };
            let text_color = if dimmed {
                deneb_core::with_alpha(theme.foreground_color(), 0.38)
            } else {
                theme.foreground_color().to_string()
            };
            output.add_command(DrawCmd::Rect {
                x,
                y: cy - swatch / 2.0,
                width: swatch,
                height: swatch,
                fill: Some(FillStyle::Color(swatch_color)),
                stroke: None,
                corner_radius: Some(2.0),
                corner_radii: None,
                id: None,
            });
            output.add_command(DrawCmd::Text {
                x: x + swatch + gap,
                y: cy,
                content: label.to_string(),
                style: TextStyle::new()
                    .with_font_size(fs)
                    .with_font_family(theme.font_family())
                    .with_fill(FillStyle::Color(text_color)),
                anchor: TextAnchor::Start,
                baseline: TextBaseline::Middle,
            });
        };
    match position {
        "left" | "right" => {
            let left = position == "left";
            let x = if left {
                (plot_area.x - 46.0).max(4.0)
            } else {
                plot_area.x + plot_area.width + 10.0
            };
            let mut y = plot_area.y + fs + 2.0;
            for (label, color, dimmed) in entries {
                if y > plot_area.y + plot_area.height {
                    break;
                }
                let label_w = label.chars().count() as f64 * fs * 0.6;
                if x + swatch + gap + label_w > spec.width - 4.0 {
                    break;
                }
                push_item(&mut output, x, y, label, color, *dimmed);
                y += fs + 8.0;
            }
        }
        "bottom" => {
            let row_h = fs + 8.0;
            let mut row = 0usize;
            let mut y = (plot_area.y + plot_area.height + 28.0).min(spec.height - 4.0);
            let mut x = plot_area.x;
            for (label, color, dimmed) in entries {
                let label_w = label.chars().count() as f64 * fs * 0.6;
                let item_w = swatch + gap + label_w;
                if x + item_w > plot_area.x + plot_area.width {
                    row += 1;
                    if row >= max_rows {
                        break;
                    }
                    y += row_h;
                    x = plot_area.x;
                }
                push_item(&mut output, x, y, label, color, *dimmed);
                x += item_w + item_gap;
            }
        }
        _ => {
            // top：从右缘向左排布；max_rows > 1 时向上换行
            let row_h = fs + 8.0;
            let mut row = 0usize;
            let mut x = plot_area.x + plot_area.width;
            let mut y = plot_area.y - 10.0;
            for (label, color, dimmed) in entries.iter().rev() {
                let label_w = label.chars().count() as f64 * fs * 0.6;
                let item_w = swatch + gap + label_w;
                if x - item_w < plot_area.x {
                    row += 1;
                    if row >= max_rows {
                        break;
                    }
                    y -= row_h;
                    x = plot_area.x + plot_area.width;
                }
                x -= item_w;
                push_item(&mut output, x, y, label, color, *dimmed);
                x -= item_gap;
            }
        }
    }
    output
}

/// 参考线渲染（v5 样式面）— LayerKind::Annotation 层指令。
///
/// 非交互件：只产出绘制指令，调用方不得据此生成 hit-region。
/// 竖线（axis=X）贴满绘图区高度，横线（axis=Y）贴满宽度；
/// dashed = [6, 4] 节律，solid = 实线；label 绘制在线端（X 轴 = 顶部，
/// Y 轴 = 左端，小字号前景色）。
///
/// `map_x`/`map_y`：轴数据坐标 → 像素（调用方持有 scale）；
/// `x_max`/`y_max`：数据最大值（`ReferenceValue::Now` 消费；None 跳过该条）。
pub fn render_reference_lines<T: Theme, FX, FY>(
    spec: &ChartSpec,
    theme: &T,
    plot_area: &PlotArea,
    x_max: Option<f64>,
    y_max: Option<f64>,
    map_x: FX,
    map_y: FY,
) -> RenderOutput
where
    FX: Fn(f64) -> f64,
    FY: Fn(f64) -> f64,
{
    let mut output = RenderOutput::new();
    if spec.reference_lines.is_empty() {
        return output;
    }
    let fg = theme.foreground_color().to_string();
    let label_style = TextStyle::new()
        .with_font_size(theme.tick_font_size())
        .with_font_family(theme.font_family());

    for rl in &spec.reference_lines {
        let resolved = match rl.value {
            ReferenceValue::Number(n) => Some(n),
            ReferenceValue::Now => match rl.axis {
                ReferenceAxis::X => x_max,
                ReferenceAxis::Y => y_max,
            },
        };
        let Some(value) = resolved else { continue };
        if !value.is_finite() {
            continue; // NaN/Inf(无数据语义)跳过
        }

        let color = rl.color.clone().unwrap_or_else(|| fg.clone());
        let dash = match rl.style {
            ReferenceLineStyle::Dashed => Some(vec![6.0, 4.0]),
            ReferenceLineStyle::Solid => None,
        };

        let (segments, label_pos) = match rl.axis {
            ReferenceAxis::X => {
                let x = map_x(value);
                // 越界参考线跳过（数据坐标域外）
                if x < plot_area.x - 0.5 || x > plot_area.x + plot_area.width + 0.5 {
                    continue;
                }
                (
                    vec![
                        PathSegment::MoveTo(x, plot_area.y),
                        PathSegment::LineTo(x, plot_area.y + plot_area.height),
                    ],
                    (x, plot_area.y),
                )
            }
            ReferenceAxis::Y => {
                let y = map_y(value);
                if y < plot_area.y - 0.5 || y > plot_area.y + plot_area.height + 0.5 {
                    continue;
                }
                (
                    vec![
                        PathSegment::MoveTo(plot_area.x, y),
                        PathSegment::LineTo(plot_area.x + plot_area.width, y),
                    ],
                    (plot_area.x, y),
                )
            }
        };

        output.add_command(DrawCmd::Path {
            segments,
            fill: None,
            stroke: Some(StrokeStyle::Color(color.clone())),
            dash,
            line_cap: None,
            id: None,
        });

        if let Some(label) = &rl.label {
            let mut style = label_style.clone();
            style.fill = FillStyle::Color(color);
            output.add_command(DrawCmd::Text {
                x: label_pos.0 + 4.0,
                y: label_pos.1 + 2.0,
                content: label.clone(),
                style,
                anchor: TextAnchor::Start,
                baseline: TextBaseline::Top,
            });
        }
    }

    output
}

/// 单个数值标注的锚定信息(调用方持有几何,本函数只管文案/气泡/域内钳制)
pub struct ValueLabelAnchor {
    /// 锚点 x(柱中心 / 数据点 x)
    pub x: f64,
    /// 锚点 y(柱顶 / 点上方 — 文字画在锚点上方,TextBaseline::Bottom)
    pub y: f64,
    /// 数值(经 format 模板渲染)
    pub value: f64,
    /// 所属系列键(color encoding 字段值;单系列 = None —— per-series
    /// 标注选择的匹配输入)
    pub series: Option<String>,
}

/// 数值标注渲染(v5 标注面)— Annotation 层指令,非交互件(调用方不得
/// 据此生成 hit-region)。
///
/// - bubble:圆角矩形底(胶囊形)+ 反色文字。底板尺寸 = 文本估宽
///   `字符数 × 字号 × 0.6`(render_legend 同款近似)+ padding×2,并以
///   绘图区宽度封顶(声明 padding 无界时不放大底板);文字墨色 =
///   主题背景色,背景全透明(卡面融合态)时按底色亮度取对比墨
///   ([`deneb_core::color::contrast_ink`]);
/// - plain:纯文字(color 覆盖色 / 前景色);
/// - 域内钳制:x 锚点钳在绘图区内(窄域兜底居中,不 panic),气泡整体
///   不越绘图区顶。
pub fn render_value_labels<T: Theme>(
    spec: &ChartSpec,
    theme: &T,
    plot_area: &PlotArea,
    anchors: &[ValueLabelAnchor],
) -> RenderOutput {
    let mut output = RenderOutput::new();
    let Some(config) = &spec.value_labels else {
        return output;
    };
    if anchors.is_empty() {
        return output;
    }

    let fs = config
        .font_size
        .unwrap_or_else(|| axis_tick_font_size(spec, theme));
    let base_accent = config
        .color
        .clone()
        .unwrap_or_else(|| theme.foreground_color().to_string());
    let pad = config
        .padding
        .map(|p| p.clamp(0.0, fs))
        .unwrap_or_else(|| (fs * 0.35).max(3.0));
    let line_h = fs * 1.3;
    let bubble_ink_for = |bubble_color: &str| -> String {
        if deneb_core::color::is_fully_transparent(&theme.background_color().to_string()) {
            deneb_core::color::contrast_ink(bubble_color)
        } else {
            theme.background_color().to_string()
        }
    };

    fn op_matches(left: f64, op: Option<&str>, threshold: f64) -> bool {
        match op.unwrap_or("gt") {
            "gte" => left >= threshold,
            "lt" => left < threshold,
            "lte" => left <= threshold,
            "eq" => (left - threshold).abs() < 1e-9,
            "ne" => (left - threshold).abs() >= 1e-9,
            _ => left > threshold,
        }
    }

    fn rule_indices(rule: &crate::spec::LabelRule, anchors: &[ValueLabelAnchor]) -> HashSet<usize> {
        let mut out = HashSet::new();
        match rule.mode.as_str() {
            "all" => out.extend(0..anchors.len()),
            "series" => {
                if let Some(field) = rule.field.as_deref() {
                    for (i, a) in anchors.iter().enumerate() {
                        if a.series.as_deref() == Some(field) {
                            out.insert(i);
                        }
                    }
                }
            }
            "top" => {
                let n = rule.count.unwrap_or(1).max(1) as usize;
                let mut idx: Vec<usize> = (0..anchors.len()).collect();
                idx.sort_by(|a, b| {
                    anchors[*b]
                        .value
                        .partial_cmp(&anchors[*a].value)
                        .unwrap_or(std::cmp::Ordering::Equal)
                });
                out.extend(idx.into_iter().take(n));
            }
            "condition" => {
                let threshold = rule.threshold.unwrap_or(0.0);
                for (i, a) in anchors.iter().enumerate() {
                    if op_matches(a.value, rule.operator.as_deref(), threshold) {
                        out.insert(i);
                    }
                }
            }
            mode @ ("first" | "last" | "min" | "max") => {
                let mut groups: HashMap<Option<String>, Vec<usize>> = HashMap::new();
                for (i, a) in anchors.iter().enumerate() {
                    groups.entry(a.series.clone()).or_default().push(i);
                }
                for indices in groups.values() {
                    let chosen = match mode {
                        "first" => indices.first().copied(),
                        "last" => indices.last().copied(),
                        "min" => indices.iter().copied().min_by(|a, b| {
                            anchors[*a]
                                .value
                                .partial_cmp(&anchors[*b].value)
                                .unwrap_or(std::cmp::Ordering::Equal)
                        }),
                        _ => indices.iter().copied().max_by(|a, b| {
                            anchors[*a]
                                .value
                                .partial_cmp(&anchors[*b].value)
                                .unwrap_or(std::cmp::Ordering::Equal)
                        }),
                    };
                    if let Some(i) = chosen {
                        out.insert(i);
                    }
                }
            }
            _ => {}
        }
        out
    }

    let rule_sets: Vec<(usize, HashSet<usize>)> = spec
        .label_rules
        .iter()
        .enumerate()
        .map(|(ri, rule)| (ri, rule_indices(rule, anchors)))
        .collect();

    for (anchor_idx, anchor) in anchors.iter().enumerate() {
        if !anchor.value.is_finite() {
            continue;
        }
        if let Some(only) = &config.only {
            if anchor.series.as_deref() != Some(only.as_str()) {
                continue;
            }
        }
        let matched_rule = if spec.label_rules.is_empty() {
            None
        } else {
            match rule_sets
                .iter()
                .find(|(_, set)| set.contains(&anchor_idx))
                .and_then(|(ri, _)| spec.label_rules.get(*ri))
            {
                Some(rule) => Some(rule),
                None => continue,
            }
        };

        let accent = matched_rule
            .and_then(|r| r.color.clone())
            .unwrap_or_else(|| base_accent.clone());
        let fmt = matched_rule
            .and_then(|r| r.format.as_deref())
            .or(config.format.as_deref());
        let text = match fmt {
            Some(fmt) => fmt.replace(
                "{}",
                &crate::layout::TickCalculator::format_number(anchor.value),
            ),
            None => crate::layout::TickCalculator::format_number(anchor.value),
        };
        let text_w = text.chars().count() as f64 * fs * 0.6;
        let text_h = line_h;
        let position = matched_rule
            .and_then(|r| r.position.as_deref())
            .unwrap_or("above");
        let clamp_cx = |anchor_x: f64, half_w: f64| -> f64 {
            let lo = plot_area.x + half_w;
            let hi = plot_area.x + plot_area.width - half_w;
            if lo > hi {
                plot_area.x + plot_area.width / 2.0
            } else {
                anchor_x.clamp(lo, hi)
            }
        };

        let (tx, ty, anchor_align, baseline) = match position {
            "below" | "inside" => (
                clamp_cx(anchor.x, text_w / 2.0),
                (anchor.y + 4.0 + text_h).min(plot_area.y + plot_area.height - 2.0),
                TextAnchor::Middle,
                TextBaseline::Bottom,
            ),
            "right" => (
                (anchor.x + 6.0).min(plot_area.x + plot_area.width - text_w),
                (anchor.y + text_h * 0.35)
                    .clamp(plot_area.y + fs, plot_area.y + plot_area.height - 2.0),
                TextAnchor::Start,
                TextBaseline::Middle,
            ),
            "left" => (
                (anchor.x - 6.0 - text_w).max(plot_area.x),
                (anchor.y + text_h * 0.35)
                    .clamp(plot_area.y + fs, plot_area.y + plot_area.height - 2.0),
                TextAnchor::Start,
                TextBaseline::Middle,
            ),
            _ => (
                clamp_cx(anchor.x, text_w / 2.0),
                (anchor.y - 4.0).max(plot_area.y + text_h + 2.0),
                TextAnchor::Middle,
                TextBaseline::Bottom,
            ),
        };

        if config.bubble {
            let bubble_ink = bubble_ink_for(&accent);
            let bw = (text_w + pad * 2.0).min(plot_area.width);
            let bh = text_h + pad * 2.0;
            let cx = if matches!(position, "right" | "left") {
                (tx + bw / 2.0).clamp(
                    plot_area.x + bw / 2.0,
                    plot_area.x + plot_area.width - bw / 2.0,
                )
            } else {
                clamp_cx(anchor.x, bw / 2.0)
            };
            let bottom = match position {
                "below" | "inside" => (ty + pad).min(plot_area.y + plot_area.height - 2.0),
                _ => (anchor.y - 4.0).max(plot_area.y + bh + 2.0),
            };
            output.add_command(DrawCmd::Rect {
                x: cx - bw / 2.0,
                y: bottom - bh,
                width: bw,
                height: bh,
                fill: Some(FillStyle::Color(accent)),
                stroke: None,
                corner_radius: Some(bh / 2.0),
                corner_radii: None,
                id: None,
            });
            output.add_command(DrawCmd::Text {
                x: cx,
                y: bottom - bh / 2.0 + fs * 0.35,
                content: text,
                style: TextStyle::new()
                    .with_font_size(fs)
                    .with_font_family(theme.font_family())
                    .with_fill(FillStyle::Color(bubble_ink)),
                anchor: TextAnchor::Middle,
                baseline: TextBaseline::Bottom,
            });
        } else {
            output.add_command(DrawCmd::Text {
                x: tx,
                y: ty,
                content: text,
                style: TextStyle::new()
                    .with_font_size(fs)
                    .with_font_family(theme.font_family())
                    .with_fill(FillStyle::Color(accent)),
                anchor: anchor_align,
                baseline,
            });
        }
    }

    output
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::spec::{Encoding, Field, Mark};
    use crate::theme::{DefaultTheme, ThemeRecord, ThemeRecordTheme};

    /// 单锚 value-labels 渲染(气泡开启;返回 (rect, text) 语义指令)
    fn render_one(
        font_size: Option<f64>,
        padding: Option<f64>,
        color: Option<&str>,
        theme: &DefaultTheme,
    ) -> (DrawCmd, DrawCmd) {
        let spec = ChartSpec::builder()
            .mark(Mark::Bar)
            .encoding(
                Encoding::new()
                    .x(Field::nominal("category"))
                    .y(Field::quantitative("value")),
            )
            .width(400.0)
            .height(300.0)
            .value_labels(Some(crate::spec::ValueLabelsConfig {
                bubble: true,
                color: color.map(String::from),
                format: None,
                font_size,
                padding,
                only: None,
            }))
            .build()
            .unwrap();
        let plot = PlotArea {
            x: 50.0,
            y: 30.0,
            width: 330.0,
            height: 230.0,
        };
        let anchors = vec![ValueLabelAnchor {
            x: 200.0,
            y: 150.0,
            value: 45.3,
            series: None,
        }];
        let out = render_value_labels(&spec, theme, &plot, &anchors);
        assert_eq!(out.semantic.len(), 2, "气泡 = rect + text");
        (out.semantic[0].clone(), out.semantic[1].clone())
    }

    /// 底板尺寸契约：bw = 文本估宽 + 2×pad(绘图区封顶)、
    /// bh = 行高 + 2×pad、底缘 = 锚点上方 4px、域内钳制。
    #[test]
    fn test_bubble_size_contract_across_font_and_padding() {
        let theme = DefaultTheme;
        let cases = [
            // (font_size, padding, pad_eff)
            (None, None, f64::max(10.0 * 0.35, 3.0)), // fs 缺省 = 主题 tick 10
            (Some(12.0), None, f64::max(12.0 * 0.35, 3.0)),
            (Some(12.0), Some(3.0), 3.0),
            (Some(16.0), Some(8.0), 8.0),
            (Some(10.0), Some(-5.0), 0.0),   // 负值钳 0
            (Some(10.0), Some(100.0), 10.0), // 超界钳 fs(单位错档防线)
        ];
        for (fs_opt, pad_opt, pad_eff) in cases {
            let fs = fs_opt.unwrap_or(10.0);
            let (cmd_rect, cmd_text) = render_one(fs_opt, pad_opt, None, &theme);
            let text = "45.3"; // format_number(45.3) = "45.3" → 4 字符
            let expected_bw = (4.0 * fs * 0.6 + pad_eff * 2.0).min(330.0);
            let expected_bh = fs * 1.3 + pad_eff * 2.0;
            match cmd_rect {
                DrawCmd::Rect {
                    x,
                    y,
                    width,
                    height,
                    corner_radius: Some(r),
                    fill: Some(_),
                    ..
                } => {
                    assert!(
                        (width - expected_bw).abs() < 1e-6,
                        "fs={fs:?} pad={pad_eff}: bw {width} vs {expected_bw}"
                    );
                    assert!(
                        (height - expected_bh).abs() < 1e-6,
                        "fs={fs:?} pad={pad_eff}: bh {height} vs {expected_bh}"
                    );
                    // 底缘 = 锚点(150)上方 4px;胶囊半径 = 半高
                    assert!((y + height - 146.0).abs() < 1e-6, "底缘 = 锚点上方 4px");
                    assert!((r - expected_bh / 2.0).abs() < 1e-6, "胶囊半径 = 半高");
                    // 横向居中于锚(330 宽 plot 内不触钳制)
                    assert!((x + width / 2.0 - 200.0).abs() < 1e-6, "锚点居中");
                    let _ = text;
                }
                other => panic!("应为气泡 Rect: {:?}", other),
            }
            match cmd_text {
                DrawCmd::Text {
                    y,
                    style,
                    anchor: TextAnchor::Middle,
                    baseline: TextBaseline::Bottom,
                    ..
                } => {
                    assert!((style.font_size - fs).abs() < 1e-6, "字号透传");
                    // 文字在胶囊内视觉居中:基线 = 底缘 - bh/2 + 0.35fs
                    let expected_baseline = 146.0 - expected_bh / 2.0 + fs * 0.35;
                    assert!(
                        (y - expected_baseline).abs() < 1e-6,
                        "fs={fs:?}: 基线 {y} vs {expected_baseline}"
                    );
                }
                other => panic!("应为气泡 Text: {:?}", other),
            }
        }
    }

    /// 窄 plot 钳制：文本估宽超 plot 宽时底板封顶 + 兜底居中,不 panic
    /// （v5 前 clamp min>max panic——wasm 侧即 trap/sticky 失败）。
    #[test]
    fn test_bubble_narrow_plot_clamp_no_panic() {
        let spec = ChartSpec::builder()
            .mark(Mark::Bar)
            .encoding(
                Encoding::new()
                    .x(Field::nominal("category"))
                    .y(Field::quantitative("value")),
            )
            .width(60.0)
            .height(60.0)
            .value_labels(Some(crate::spec::ValueLabelsConfig {
                bubble: true,
                color: None,
                format: None,
                font_size: Some(12.0),
                padding: None,
                only: None,
            }))
            .build()
            .unwrap();
        let theme = DefaultTheme;
        let plot = PlotArea {
            x: 0.0,
            y: 0.0,
            width: 24.0, // < "45.3" 估宽 4×12×0.6 = 28.8
            height: 40.0,
        };
        let anchors = vec![ValueLabelAnchor {
            x: 12.0,
            y: 30.0,
            value: 45.3,
            series: None,
        }];
        let out = render_value_labels(&spec, &theme, &plot, &anchors);
        match &out.semantic[0] {
            DrawCmd::Rect { x, width, .. } => {
                assert!((width - 24.0).abs() < 1e-6, "底板封顶 plot 宽");
                assert!((x - 0.0).abs() < 1e-6, "兜底居中:x = plot.x");
            }
            other => panic!("应为气泡 Rect: {:?}", other),
        }
    }

    /// 越顶钳制：锚点近 plot 顶时气泡整体下压回域内（底缘钳）。
    #[test]
    fn test_bubble_top_domain_clamp_pushes_down() {
        let spec = ChartSpec::builder()
            .mark(Mark::Bar)
            .encoding(
                Encoding::new()
                    .x(Field::nominal("category"))
                    .y(Field::quantitative("value")),
            )
            .width(400.0)
            .height(300.0)
            .value_labels(Some(crate::spec::ValueLabelsConfig {
                bubble: true,
                color: None,
                format: None,
                font_size: Some(12.0),
                padding: Some(4.0),
                only: None,
            }))
            .build()
            .unwrap();
        let theme = DefaultTheme;
        let plot = PlotArea {
            x: 50.0,
            y: 30.0,
            width: 330.0,
            height: 230.0,
        };
        // 锚点 y=36(仅 plot 顶下 6px):气泡 bh = 12×1.3+8 = 23.6 > 底缘 32-30 → 下压
        let anchors = vec![ValueLabelAnchor {
            x: 200.0,
            y: 36.0,
            value: 45.3,
            series: None,
        }];
        let out = render_value_labels(&spec, &theme, &plot, &anchors);
        match &out.semantic[0] {
            DrawCmd::Rect { y, height, .. } => {
                assert!(
                    (y + height - (30.0 + 23.6 + 2.0)).abs() < 1e-6,
                    "底缘钳 = plot.y + bh + 2, got bottom={}",
                    y + height
                );
                assert!(*y >= plot.y - 1e-6, "气泡整体不越 plot 顶");
            }
            other => panic!("应为气泡 Rect: {:?}", other),
        }
    }

    /// 透明底墨色根修钉：背景全透明(卡面融合态)时气泡文字墨色
    /// 改取底色对比墨(v5 前取主题背景色 → alpha 0 隐形文字)。
    #[test]
    fn test_bubble_ink_on_transparent_background() {
        let spec = ChartSpec::builder()
            .mark(Mark::Bar)
            .encoding(
                Encoding::new()
                    .x(Field::nominal("category"))
                    .y(Field::quantitative("value")),
            )
            .width(400.0)
            .height(300.0)
            .value_labels(Some(crate::spec::ValueLabelsConfig {
                bubble: true,
                color: Some("#d6244c".to_string()),
                format: None,
                font_size: Some(12.0),
                padding: None,
                only: None,
            }))
            .build()
            .unwrap();
        let plot = PlotArea {
            x: 50.0,
            y: 30.0,
            width: 330.0,
            height: 230.0,
        };
        let anchors = vec![ValueLabelAnchor {
            x: 200.0,
            y: 150.0,
            value: 45.3,
            series: None,
        }];

        // 透明底:文字 = 红底对比墨(白),不再是 alpha 0
        let transparent = ThemeRecordTheme::new(ThemeRecord {
            background: "rgba(0,0,0,0)".to_string(),
            ..ThemeRecord::default()
        });
        let out = render_value_labels(&spec, &transparent, &plot, &anchors);
        match &out.semantic[1] {
            DrawCmd::Text { style, .. } => match &style.fill {
                FillStyle::Color(ink) => {
                    assert_eq!(ink, "#ffffff", "透明底 → 红气泡对比墨白");
                }
                other => panic!("应为纯色填充: {:?}", other),
            },
            other => panic!("应为气泡 Text: {:?}", other),
        }

        // 不透明底:保持 v5 前反色语义(主题背景色)
        let opaque = ThemeRecordTheme::new(ThemeRecord {
            background: "#112233".to_string(),
            ..ThemeRecord::default()
        });
        let out = render_value_labels(&spec, &opaque, &plot, &anchors);
        match &out.semantic[1] {
            DrawCmd::Text { style, .. } => match &style.fill {
                FillStyle::Color(ink) => {
                    assert_eq!(ink, "#112233", "不透明底保持主题背景反色");
                }
                other => panic!("应为纯色填充: {:?}", other),
            },
            other => panic!("应为气泡 Text: {:?}", other),
        }
    }
}
