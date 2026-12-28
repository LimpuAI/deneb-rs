//! ChartScene — v6 语义场景中间层（parts 布局 + 输出封装）
//!
//! 现有 19 种图型经 `ChartOutput` 渲染后由 [`build_scene`] 统一过滤 parts 图层
//! 并计算 `part_regions`；`ChartSpec` 仍是高层 façade，scene 是过渡/宿主接管/
//! 测试的稳定交换面。

use crate::layout::{compute_layout, effective_margin, PlotArea};
use crate::spec::{ChartSpec, SpecViewport};
use crate::theme::Theme;
use crate::ChartOutput;
use deneb_core::{DataTable, LayerKind, RenderLayers};

/// 部件类型字符串 / 几何
#[derive(Clone, Debug, PartialEq)]
pub struct PartRegion {
    pub kind: String,
    pub id: Option<String>,
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

/// 图表语义场景（渲染指令 + parts 几何）
#[derive(Clone, Debug)]
pub struct ChartScene {
    pub output: ChartOutput,
    pub part_regions: Vec<PartRegion>,
    /// 绘图区几何（宿主刷选/覆盖层对齐用）
    pub plot_area: PlotArea,
}

impl ChartScene {
    /// 仅取渲染输出（过渡/宿主翻译消费）
    pub fn into_output(self) -> ChartOutput {
        self.output
    }
}

/// 由 ChartSpec + data + 原始输出构建场景：应用 parts 显隐并计算几何。
pub fn build_scene<T: Theme>(
    spec: &ChartSpec,
    theme: &T,
    data: &DataTable,
    output: ChartOutput,
) -> ChartScene {
    build_scene_with_viewport(spec, theme, data, output, spec.viewport)
}

/// 带显式视口的场景构建（会话渲染时传入当前交互态视口以绘制 dataZoom 窗口）
pub fn build_scene_with_viewport<T: Theme>(
    spec: &ChartSpec,
    theme: &T,
    data: &DataTable,
    output: ChartOutput,
    viewport: Option<SpecViewport>,
) -> ChartScene {
    build_scene_with_overview(spec, theme, data, data, output, viewport)
}

/// 同时接收绘图数据（可见窗口）与 dataZoom 缩略图数据（全量数据）的场景构建。
pub fn build_scene_with_overview<T: Theme>(
    spec: &ChartSpec,
    theme: &T,
    data: &DataTable,
    overview_data: &DataTable,
    mut output: ChartOutput,
    viewport: Option<SpecViewport>,
) -> ChartScene {
    let parts = spec.parts.clone().unwrap_or_default();

    // 标题 / 注释 / 网格 / 图例整层显隐
    if !parts.title_visible() {
        clear_layer(&mut output.layers, LayerKind::Title);
    }
    if !parts.annotations_visible() {
        clear_layer(&mut output.layers, LayerKind::Annotation);
    }
    if parts.grid.as_ref().and_then(|g| g.show) == Some(false) {
        clear_layer(&mut output.layers, LayerKind::Grid);
    }
    if !legend_visible(spec) {
        clear_layer(&mut output.layers, LayerKind::Legend);
    }
    if !axis_x_visible(spec) && !axis_y_visible(spec) && !right_axis_visible(spec) {
        clear_layer(&mut output.layers, LayerKind::Axis);
    }

    let layout = compute_layout(spec, theme, data);
    if parts.annotations_visible() {
        let (annot_out, annot_hits) =
            crate::annotations::render_annotations(spec, theme, data, &layout);
        if let Some(layer) = output.layers.get_layer_mut(LayerKind::Annotation) {
            for cmd in annot_out.semantic {
                layer.commands.add_command(cmd);
            }
            layer.mark_dirty();
        }
        output.hit_regions.extend(annot_hits);
        if !spec.mark_lines.is_empty() || !spec.mark_points.is_empty() {
            let (mark_out, mark_hits) = crate::mark::render_marks(spec, theme, data, &layout);
            if let Some(layer) = output.layers.get_layer_mut(LayerKind::Annotation) {
                for cmd in mark_out.semantic {
                    layer.commands.add_command(cmd);
                }
                layer.mark_dirty();
            }
            output.hit_regions.extend(mark_hits);
        }
    }
    if !spec.data_zoom.is_empty() {
        let (dz_out, dz_hits) =
            crate::data_zoom::render_data_zoom(spec, theme, overview_data, &layout, viewport);
        if let Some(layer) = output.layers.get_layer_mut(LayerKind::Annotation) {
            for cmd in dz_out.semantic {
                layer.commands.add_command(cmd);
            }
            layer.mark_dirty();
        }
        output.hit_regions.extend(dz_hits);
    }
    let margin = effective_margin(spec, theme);
    let area = &layout.plot_area;
    let mut regions = Vec::new();
    let push = |regions: &mut Vec<PartRegion>, kind: &str, x: f64, y: f64, w: f64, h: f64| {
        if w > 0.0 && h > 0.0 {
            regions.push(PartRegion {
                kind: kind.to_string(),
                id: None,
                x,
                y,
                w,
                h,
            });
        }
    };
    push(
        &mut regions,
        "plot",
        area.x,
        area.y,
        area.width,
        area.height,
    );
    let has_commands = |kind: LayerKind| {
        output
            .layers
            .get_layer(kind)
            .is_some_and(|l| !l.commands.semantic.is_empty())
    };
    if parts.title_visible()
        && spec.title.as_deref().is_some_and(|t| !t.trim().is_empty())
        && has_commands(LayerKind::Title)
    {
        push(&mut regions, "title", 0.0, 0.0, spec.width, margin.top);
    }
    if legend_visible(spec) && has_commands(LayerKind::Legend) {
        let position = parts
            .legend
            .as_ref()
            .and_then(|l| l.position.as_deref())
            .unwrap_or("top");
        match position {
            "bottom" => push(
                &mut regions,
                "legend",
                area.x,
                area.y + area.height,
                area.width,
                28.0,
            ),
            "left" => push(
                &mut regions,
                "legend",
                0.0,
                area.y,
                margin.left,
                area.height,
            ),
            "right" => push(
                &mut regions,
                "legend",
                area.x + area.width,
                area.y,
                margin.right,
                area.height,
            ),
            _ => push(
                &mut regions,
                "legend",
                area.x,
                (area.y - margin.top).max(0.0),
                area.width,
                margin.top,
            ),
        }
    }
    if grid_visible(spec) && has_commands(LayerKind::Grid) {
        push(
            &mut regions,
            "grid",
            area.x,
            area.y,
            area.width,
            area.height,
        );
    }
    if axis_x_visible(spec) && has_commands(LayerKind::Axis) {
        push(
            &mut regions,
            "axis-x",
            area.x,
            area.y + area.height,
            area.width,
            margin.bottom,
        );
    }
    if axis_y_visible(spec) && has_commands(LayerKind::Axis) {
        push(
            &mut regions,
            "axis-y",
            0.0,
            area.y,
            margin.left,
            area.height,
        );
    }
    if right_axis_visible(spec) && has_commands(LayerKind::Axis) {
        let right_gap = (spec.width - (area.x + area.width)).max(0.0);
        push(
            &mut regions,
            "axis-y-right",
            area.x + area.width,
            area.y,
            right_gap,
            area.height,
        );
    }
    if parts.annotations_visible()
        && (has_commands(LayerKind::Annotation)
            || !spec.reference_lines.is_empty()
            || spec.value_labels.is_some()
            || !spec.annotations.is_empty())
    {
        push(
            &mut regions,
            "annotations",
            area.x,
            area.y,
            area.width,
            area.height,
        );
    }

    // v6+ item-level geometry: axis ticks and legend items
    if axis_x_visible(spec) {
        if let Some(ax) = &layout.x_axis {
            for (i, pos) in ax.tick_positions.iter().enumerate() {
                if let Some(label) = ax.tick_labels.get(i) {
                    regions.push(PartRegion {
                        kind: "tick-x".to_string(),
                        id: Some(label.clone()),
                        x: *pos - 24.0,
                        y: ax.position + 4.0,
                        w: 48.0,
                        h: 18.0,
                    });
                }
            }
        }
    }
    if axis_y_visible(spec) {
        if let Some(ay) = &layout.y_axis {
            for (i, pos) in ay.tick_positions.iter().enumerate() {
                if let Some(label) = ay.tick_labels.get(i) {
                    regions.push(PartRegion {
                        kind: "tick-y".to_string(),
                        id: Some(label.clone()),
                        x: 0.0,
                        y: *pos - 8.0,
                        w: ay.position.max(1.0),
                        h: 16.0,
                    });
                }
            }
        }
    }
    if legend_visible(spec) {
        if let Some(layer) = output.layers.get_layer(LayerKind::Legend) {
            let mut rects: Vec<(f64, f64, f64, f64)> = Vec::new();
            let mut texts: Vec<(f64, f64, String)> = Vec::new();
            for cmd in &layer.commands.semantic {
                match cmd {
                    deneb_core::DrawCmd::Rect {
                        x,
                        y,
                        width,
                        height,
                        ..
                    } => {
                        rects.push((*x, *y, *width, *height));
                    }
                    deneb_core::DrawCmd::Text { x, y, content, .. } => {
                        texts.push((*x, *y, content.clone()));
                    }
                    _ => {}
                }
            }
            for (i, (tx, ty, content)) in texts.iter().enumerate() {
                let (rx, ry, rw, rh) =
                    rects
                        .get(i)
                        .copied()
                        .unwrap_or((tx - 12.0, ty - 5.0, 10.0, 10.0));
                let estimated = (content.chars().count() as f64 * 7.0 + 8.0)
                    .min(plot_area_w(&layout.plot_area));
                let x = rx.min(*tx);
                let y = ry.min(ty - 8.0);
                regions.push(PartRegion {
                    kind: "legend-item".to_string(),
                    id: Some(content.clone()),
                    x,
                    y,
                    w: (tx + estimated - x).max(rw),
                    h: rh.max(16.0),
                });
            }
        }
    }

    ChartScene {
        output,
        part_regions: regions,
        plot_area: layout.plot_area.clone(),
    }
}

fn plot_area_w(area: &crate::layout::PlotArea) -> f64 {
    area.width.max(1.0)
}

fn clear_layer(layers: &mut RenderLayers, kind: LayerKind) {
    if let Some(layer) = layers.get_layer_mut(kind) {
        layer.commands.clear();
    }
}

/// 便捷函数：按 spec + theme + data 构建并渲染 scene
pub fn render_scene<T: Theme>(
    spec: &ChartSpec,
    theme: &T,
    data: &DataTable,
    output: ChartOutput,
) -> ChartScene {
    build_scene(spec, theme, data, output)
}

fn grid_visible(spec: &ChartSpec) -> bool {
    let parts_ok = spec
        .parts
        .as_ref()
        .map(|p| p.grid_visible())
        .unwrap_or(true);
    let cfg_ok = match spec.axis_config.as_ref() {
        Some(cfg) => cfg.grid_x_visible() || cfg.grid_y_visible(),
        None => true,
    };
    parts_ok && cfg_ok
}

fn legend_visible(spec: &ChartSpec) -> bool {
    let parts_ok = spec
        .parts
        .as_ref()
        .and_then(|p| p.legend.as_ref())
        .and_then(|l| l.show)
        .unwrap_or(true);
    parts_ok && spec.legend != Some(false)
}

/// 共享 helpers 的 parts 显隐查询（供 shared.rs 使用）
pub fn axis_x_visible(spec: &ChartSpec) -> bool {
    let parts_ok = spec
        .parts
        .as_ref()
        .map(|p| p.axis_x_visible())
        .unwrap_or(true);
    let cfg_ok = spec
        .axis_config
        .as_ref()
        .and_then(|c| c.x.as_ref())
        .and_then(|s| s.show)
        .unwrap_or(true);
    parts_ok && cfg_ok
}

pub fn axis_y_visible(spec: &ChartSpec) -> bool {
    let parts_ok = spec
        .parts
        .as_ref()
        .map(|p| p.axis_y_visible())
        .unwrap_or(true);
    let cfg_ok = spec
        .axis_config
        .as_ref()
        .and_then(|c| c.y.as_ref())
        .and_then(|s| s.show)
        .unwrap_or(true);
    parts_ok && cfg_ok
}

/// 复合层右轴可见性（任一层声明右轴且未显式 show=false）
pub fn right_axis_visible(spec: &ChartSpec) -> bool {
    let parts_ok = spec
        .parts
        .as_ref()
        .map(|p| p.axis_y_visible())
        .unwrap_or(true);
    parts_ok
        && spec
            .layers
            .iter()
            .any(|l| l.is_right_axis() && l.axis.as_ref().and_then(|a| a.show) != Some(false))
}
