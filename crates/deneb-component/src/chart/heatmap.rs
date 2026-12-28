//! 热力图渲染器
//!
//! 将 ChartSpec 和 DataTable 渲染为热力图的 Canvas 指令。

use crate::chart::ChartOutput;
use crate::error::ComponentError;
use crate::layout::{compute_layout, PlotArea};
use crate::spec::ChartSpec;
use crate::theme::Theme;
use deneb_core::*;

/// HeatmapChart 渲染器
pub struct HeatmapChart;

impl HeatmapChart {
    /// 渲染热力图
    pub fn render<T: Theme>(
        spec: &ChartSpec,
        theme: &T,
        data: &DataTable,
    ) -> Result<ChartOutput, ComponentError> {
        // 1. 验证数据
        Self::validate_data(spec, data)?;

        // 空数据检查
        if data.is_empty() || data.row_count() == 0 {
            return Ok(Self::render_empty(spec, theme));
        }

        // 2. 计算布局
        let layout = compute_layout(spec, theme, data);
        let plot_area = &layout.plot_area;

        // 3. 构建 Scale
        let (x_scale, y_scale, color_scale) = Self::build_scales(spec, data, plot_area)?;

        // 4. 生成渲染指令
        let mut layers = RenderLayers::new();
        let mut hit_regions = Vec::new();

        // 背景层
        layers.update_layer(
            LayerKind::Background,
            super::shared::render_background_with_border(spec, theme, plot_area),
        );

        // 网格层（热力图无传统网格线，跳过）

        // 数据层（单元格）
        let (data_commands, cell_regions) =
            Self::render_cells(spec, theme, &x_scale, &y_scale, &color_scale, data)?;
        layers.update_layer(LayerKind::Data, data_commands);
        hit_regions.extend(cell_regions);

        // 轴层
        layers.update_layer(
            LayerKind::Axis,
            Self::render_axes(spec, theme, &layout, plot_area, &x_scale, &y_scale),
        );

        // 图例层（色标）
        layers.update_layer(
            LayerKind::Legend,
            Self::render_color_bar(spec, theme, &color_scale, plot_area),
        );

        // 标题层
        if let Some(title) = &spec.title {
            layers.update_layer(
                LayerKind::Title,
                super::shared::render_title(theme, title, plot_area),
            );
        }

        Ok(ChartOutput {
            layers,
            hit_regions,
        })
    }

    /// 验证数据
    fn validate_data(spec: &ChartSpec, data: &DataTable) -> Result<(), ComponentError> {
        if let Some(x_field) = &spec.encoding.x {
            if data.get_column(&x_field.name).is_none() {
                return Err(ComponentError::InvalidConfig {
                    reason: format!("x field '{}' not found in data", x_field.name),
                });
            }
        }

        if let Some(y_field) = &spec.encoding.y {
            if data.get_column(&y_field.name).is_none() {
                return Err(ComponentError::InvalidConfig {
                    reason: format!("y field '{}' not found in data", y_field.name),
                });
            }
        }

        if let Some(color_field) = &spec.encoding.color {
            if data.get_column(&color_field.name).is_none() {
                return Err(ComponentError::InvalidConfig {
                    reason: format!("color field '{}' not found in data", color_field.name),
                });
            }
        }

        Ok(())
    }

    /// 渲染空数据
    fn render_empty<T: Theme>(spec: &ChartSpec, theme: &T) -> ChartOutput {
        let mut layers = RenderLayers::new();
        let plot_area = PlotArea {
            x: theme.margin().left,
            y: theme.margin().top,
            width: spec.width - theme.margin().horizontal(),
            height: spec.height - theme.margin().vertical(),
        };

        layers.update_layer(
            LayerKind::Background,
            super::shared::render_background_with_border(spec, theme, &plot_area),
        );

        if let Some(title) = &spec.title {
            layers.update_layer(
                LayerKind::Title,
                super::shared::render_title(theme, title, &plot_area),
            );
        }

        ChartOutput {
            layers,
            hit_regions: Vec::new(),
        }
    }

    /// 构建比例尺
    fn build_scales(
        spec: &ChartSpec,
        data: &DataTable,
        plot_area: &PlotArea,
    ) -> Result<(BandScale, BandScale, LinearScale), ComponentError> {
        let x_field = spec
            .encoding
            .x
            .as_ref()
            .ok_or_else(|| ComponentError::InvalidConfig {
                reason: "x encoding is required".to_string(),
            })?;

        let y_field = spec
            .encoding
            .y
            .as_ref()
            .ok_or_else(|| ComponentError::InvalidConfig {
                reason: "y encoding is required".to_string(),
            })?;

        let color_field =
            spec.encoding
                .color
                .as_ref()
                .ok_or_else(|| ComponentError::InvalidConfig {
                    reason: "color encoding is required".to_string(),
                })?;

        // X 轴类别
        let x_column =
            data.get_column(&x_field.name)
                .ok_or_else(|| ComponentError::InvalidConfig {
                    reason: format!("x field '{}' not found", x_field.name),
                })?;

        // X 轴类别(首现序去重 — 确定性:HashSet 随机序会导致跨渲染单元格洗牌)
        let mut seen = std::collections::HashSet::new();
        let x_categories: Vec<String> = x_column
            .values
            .iter()
            .filter_map(|v| v.as_text().map(|s| s.to_string()))
            .filter(|s| seen.insert(s.clone()))
            .collect();

        let x_scale = BandScale::new(
            x_categories,
            plot_area.x,
            plot_area.x + plot_area.width,
            0.05,
        );

        // Y 轴类别
        let y_column =
            data.get_column(&y_field.name)
                .ok_or_else(|| ComponentError::InvalidConfig {
                    reason: format!("y field '{}' not found", y_field.name),
                })?;

        // Y 轴类别(首现序去重,同 x — 确定性)
        let mut seen = std::collections::HashSet::new();
        let y_categories: Vec<String> = y_column
            .values
            .iter()
            .filter_map(|v| v.as_text().map(|s| s.to_string()))
            .filter(|s| seen.insert(s.clone()))
            .collect();

        let y_scale = BandScale::new(
            y_categories,
            plot_area.y,
            plot_area.y + plot_area.height,
            0.05,
        );

        // 颜色比例尺
        let color_column =
            data.get_column(&color_field.name)
                .ok_or_else(|| ComponentError::InvalidConfig {
                    reason: format!("color field '{}' not found", color_field.name),
                })?;

        let mut min: Option<f64> = None;
        let mut max: Option<f64> = None;

        for value in &color_column.values {
            if let Some(num) = value.as_numeric() {
                min = Some(min.map_or(num, |m| m.min(num)));
                max = Some(max.map_or(num, |m| m.max(num)));
            }
        }

        let (min, max) = match (min, max) {
            (Some(min), Some(max)) => (min, max),
            _ => (0.0, 100.0),
        };

        let (mut min, mut max) = (min, max);
        if let Some(cfg) = spec.color_scale.as_ref() {
            if let Some(v) = cfg.domain_min.filter(|v| v.is_finite()) {
                min = v;
            }
            if let Some(v) = cfg.domain_max.filter(|v| v.is_finite()) {
                max = v;
            }
        }
        if !(max > min) {
            max = min + 1.0;
        }
        let color_scale = LinearScale::new(min, max, 0.0, 1.0);

        Ok((x_scale, y_scale, color_scale))
    }

    /// 将归一化值映射为颜色字符串(锚点由 theme 派生,去硬编码 RdBu)
    ///
    /// 锚点序 = 低/error → 中/background → 高/success(发散语义:
    /// 低值冷、高值暖,色彩随宿主 tokens 的 Light/Dark 模式联动)
    #[cfg(test)]
    fn color_for_value_anchors(t: f64, lo: &str, mid: &str, hi: &str) -> String {
        let t = t.clamp(0.0, 1.0);
        let (r0, g0, b0) = parse_hex_rgb(lo);
        let (r1, g1, b1) = parse_hex_rgb(mid);
        let (r2, g2, b2) = parse_hex_rgb(hi);
        let (r, g, b) = if t <= 0.5 {
            let s = t / 0.5;
            (
                (r0 as f64 + (r1 as f64 - r0 as f64) * s) as u8,
                (g0 as f64 + (g1 as f64 - g0 as f64) * s) as u8,
                (b0 as f64 + (b1 as f64 - b0 as f64) * s) as u8,
            )
        } else {
            let s = (t - 0.5) / 0.5;
            (
                (r1 as f64 + (r2 as f64 - r1 as f64) * s) as u8,
                (g1 as f64 + (g2 as f64 - g1 as f64) * s) as u8,
                (b1 as f64 + (b2 as f64 - b1 as f64) * s) as u8,
            )
        };
        format!("#{:02x}{:02x}{:02x}", r, g, b)
    }

    /// 兼容保留:默认锚点(无 theme 上下文的旧调用路径)
    #[cfg(test)]
    fn color_for_value(t: f64) -> String {
        Self::color_for_value_anchors(t, "#313695", "#f7f7f7", "#a50026")
    }

    fn stops_for<T: Theme>(spec: &ChartSpec, theme: &T) -> Vec<String> {
        if let Some(cfg) = spec.color_scale.as_ref() {
            if !cfg.colors.is_empty() {
                return cfg.colors.clone();
            }
        }
        let (lo, mid, hi) = theme.diverging_anchors();
        vec![lo, mid, hi]
    }

    fn sample_stops(stops: &[deneb_core::Rgba], t: f64) -> String {
        if stops.is_empty() {
            return "#888888".to_string();
        }
        if stops.len() == 1 {
            return format!("#{:02x}{:02x}{:02x}", stops[0].r, stops[0].g, stops[0].b);
        }
        let t = t.clamp(0.0, 1.0);
        let pos = t * (stops.len() - 1) as f64;
        let lo = pos.floor() as usize;
        let hi = (lo + 1).min(stops.len() - 1);
        let frac = pos - lo as f64;
        let mix = |a: u8, b: u8| -> u8 {
            (a as f64 + (b as f64 - a as f64) * frac).clamp(0.0, 255.0) as u8
        };
        format!(
            "#{:02x}{:02x}{:02x}",
            mix(stops[lo].r, stops[hi].r),
            mix(stops[lo].g, stops[hi].g),
            mix(stops[lo].b, stops[hi].b)
        )
    }

    fn quantile(sorted: &[f64], p: f64) -> f64 {
        if sorted.is_empty() {
            return 0.0;
        }
        let idx = ((sorted.len() - 1) as f64 * p.clamp(0.0, 1.0)).round() as usize;
        sorted[idx.min(sorted.len() - 1)]
    }

    fn scaled_value_color<T: Theme>(
        spec: &ChartSpec,
        theme: &T,
        value: Option<f64>,
        sorted: &[f64],
        min: f64,
        max: f64,
    ) -> String {
        let cfg = spec.color_scale.as_ref();
        let Some(value) = value.filter(|v| v.is_finite()) else {
            return cfg
                .and_then(|c| c.missing_color.clone())
                .unwrap_or_else(|| "#c8c8c8".to_string());
        };
        let kind = cfg.map(|c| c.kind.as_str()).unwrap_or("continuous");
        let stops_src = Self::stops_for(spec, theme);
        let stops: Vec<deneb_core::Rgba> = stops_src
            .iter()
            .filter_map(|c| deneb_core::Rgba::parse(c))
            .collect();
        let span = (max - min).max(f64::EPSILON);
        let t = ((value - min) / span).clamp(0.0, 1.0);
        match kind {
            "quantize" => {
                let steps = cfg.and_then(|c| c.steps).unwrap_or(5).clamp(1, 64);
                let idx = ((t * steps as f64).floor() as u32).min(steps - 1);
                let frac = (idx as f64 + 0.5) / steps as f64;
                Self::sample_stops(&stops, frac)
            }
            "quantile" => {
                let steps = cfg.and_then(|c| c.steps).unwrap_or(5).clamp(1, 64);
                if steps <= 1 || sorted.is_empty() {
                    Self::sample_stops(&stops, 0.5)
                } else {
                    let mut idx = 0u32;
                    for i in 1..steps {
                        let threshold = Self::quantile(sorted, i as f64 / steps as f64);
                        if value >= threshold {
                            idx = i.min(steps - 1);
                        }
                    }
                    Self::sample_stops(&stops, (idx as f64 + 0.5) / steps as f64)
                }
            }
            "threshold" => {
                let mut thresholds = cfg.map(|c| c.thresholds.clone()).unwrap_or_default();
                thresholds.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
                let class = thresholds.iter().filter(|t| value >= **t).count();
                let colors = cfg.map(|c| c.colors.as_slice()).unwrap_or(&[]);
                if colors.len() == thresholds.len() + 1 {
                    colors[class].clone()
                } else if thresholds.is_empty() {
                    Self::sample_stops(&stops, 0.5)
                } else {
                    Self::sample_stops(&stops, class as f64 / thresholds.len() as f64)
                }
            }
            _ => Self::sample_stops(&stops, t),
        }
    }

    /// 渲染热力图单元格
    fn render_cells<T: Theme>(
        _spec: &ChartSpec,
        _theme: &T,
        x_scale: &BandScale,
        y_scale: &BandScale,
        color_scale: &LinearScale,
        data: &DataTable,
    ) -> Result<(RenderOutput, Vec<HitRegion>), ComponentError> {
        let mut output = RenderOutput::new();
        let mut hit_regions = Vec::new();

        let x_field_name = _spec
            .encoding
            .x
            .as_ref()
            .map(|f| f.name.as_str())
            .unwrap_or("");
        let y_field_name = _spec
            .encoding
            .y
            .as_ref()
            .map(|f| f.name.as_str())
            .unwrap_or("");
        let color_field_name = _spec
            .encoding
            .color
            .as_ref()
            .map(|f| f.name.as_str())
            .unwrap_or("");

        let x_column = data.get_column(x_field_name);
        let y_column = data.get_column(y_field_name);
        let color_column = data.get_column(color_field_name);

        let mut sorted: Vec<f64> = color_column
            .map(|col| {
                col.values
                    .iter()
                    .filter_map(|v| v.as_numeric())
                    .filter(|v| v.is_finite())
                    .collect()
            })
            .unwrap_or_default();
        sorted.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));

        let row_count = data.row_count();
        for row_idx in 0..row_count {
            let x_val = x_column
                .and_then(|col| col.get(row_idx))
                .and_then(|v| v.as_text())
                .unwrap_or("");
            let y_val = y_column
                .and_then(|col| col.get(row_idx))
                .and_then(|v| v.as_text())
                .unwrap_or("");
            let color_val = color_column
                .and_then(|col| col.get(row_idx))
                .and_then(|v| v.as_numeric());

            let band_start_x = x_scale.band_start(x_val).unwrap_or(0.0);
            let band_width_x = x_scale.band_width();
            let band_start_y = y_scale.band_start(y_val).unwrap_or(0.0);
            let band_width_y = y_scale.band_width();

            let (domain_min, domain_max) = color_scale.domain();
            let color =
                Self::scaled_value_color(_spec, _theme, color_val, &sorted, domain_min, domain_max);

            output.add_command(DrawCmd::Rect {
                x: band_start_x,
                y: band_start_y,
                width: band_width_x,
                height: band_width_y,
                fill: Some(FillStyle::Color(color)),
                stroke: Some(StrokeStyle::Color(_theme.background_color().to_string())),
                corner_radius: None,
                corner_radii: None,
                id: Some(row_idx as u32),
            });

            // 收集该行所有字段值
            let mut row_data = Vec::new();
            for column in &data.columns {
                if let Some(value) = column.get(row_idx) {
                    row_data.push(value.clone());
                }
            }

            let region = HitRegion::from_rect(
                band_start_x,
                band_start_y,
                band_width_x,
                band_width_y,
                row_idx,
                None,
                row_data,
            )
            .with_hover(HoverEffect::brighten(0.08));
            hit_regions.push(region);
        }

        Ok((output, hit_regions))
    }

    /// 渲染坐标轴
    fn render_axes<T: Theme>(
        spec: &ChartSpec,
        theme: &T,
        layout: &crate::layout::LayoutResult,
        plot_area: &PlotArea,
        x_scale: &BandScale,
        _y_scale: &BandScale,
    ) -> RenderOutput {
        let mut output = RenderOutput::new();

        // X 轴（底部类别标签）
        if let Some(x_axis) = &layout.x_axis {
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

            // X 轴标签：在每个 band 中心
            let tick_size = theme.layout_config().tick_length;
            let text_style = TextStyle::new()
                .with_font_size(theme.tick_font_size())
                .with_font_family(theme.font_family())
                .with_fill(FillStyle::Color(theme.foreground_color().to_string()));

            // 用 x_scale 的类别来画标签
            for cat_idx in 0..x_scale.step_width().ceil() as usize {
                // 获取 band_center
                // 直接用 x_axis 的 tick_positions 和 tick_labels
                if cat_idx < x_axis.tick_positions.len() && cat_idx < x_axis.tick_labels.len() {
                    let tick_pos = x_axis.tick_positions[cat_idx];
                    let label = &x_axis.tick_labels[cat_idx];

                    output.add_command(DrawCmd::Path {
                        segments: vec![
                            PathSegment::MoveTo(tick_pos, x_axis.position),
                            PathSegment::LineTo(tick_pos, x_axis.position + tick_size),
                        ],
                        fill: None,
                        stroke: Some(theme.axis_stroke()),
                        dash: None,
                        line_cap: None,
                        id: None,
                    });

                    output.add_command(DrawCmd::Text {
                        x: tick_pos,
                        y: x_axis.position + tick_size + 5.0,
                        content: label.clone(),
                        style: text_style.clone(),
                        anchor: TextAnchor::Middle,
                        baseline: TextBaseline::Top,
                    });
                }
            }

            if let Some(x_field) = &spec.encoding.x {
                let declared = spec
                    .axis_config
                    .as_ref()
                    .and_then(|cfg| cfg.x.as_ref())
                    .and_then(|s| s.title.as_deref());
                if let Some(title) = super::shared::axis_title_text(
                    declared,
                    x_field.title.as_deref(),
                    &x_field.name,
                ) {
                    let label_style = TextStyle::new()
                        .with_font_size(theme.label_font_size())
                        .with_font_family(theme.font_family())
                        .with_fill(FillStyle::Color(theme.foreground_color().to_string()));

                    output.add_command(DrawCmd::Text {
                        x: plot_area.x + plot_area.width / 2.0,
                        y: plot_area.y + plot_area.height + theme.margin().bottom - 5.0,
                        content: title.into_owned(),
                        style: label_style,
                        anchor: TextAnchor::Middle,
                        baseline: TextBaseline::Bottom,
                    });
                }
            }
        }

        // Y 轴（左侧类别标签）
        if let Some(y_axis) = &layout.y_axis {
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

            let tick_size = theme.layout_config().tick_length;
            let text_style = TextStyle::new()
                .with_font_size(theme.tick_font_size())
                .with_font_family(theme.font_family())
                .with_fill(FillStyle::Color(theme.foreground_color().to_string()));

            for (tick_pos, label) in y_axis.tick_positions.iter().zip(y_axis.tick_labels.iter()) {
                output.add_command(DrawCmd::Path {
                    segments: vec![
                        PathSegment::MoveTo(y_axis.position - tick_size, *tick_pos),
                        PathSegment::LineTo(y_axis.position, *tick_pos),
                    ],
                    fill: None,
                    stroke: Some(theme.axis_stroke()),
                    dash: None,
                    line_cap: None,
                    id: None,
                });

                output.add_command(DrawCmd::Text {
                    x: y_axis.position - tick_size - 5.0,
                    y: *tick_pos,
                    content: label.clone(),
                    style: text_style.clone(),
                    anchor: TextAnchor::End,
                    baseline: TextBaseline::Middle,
                });
            }

            if let Some(y_field) = &spec.encoding.y {
                let declared = spec
                    .axis_config
                    .as_ref()
                    .and_then(|cfg| cfg.y.as_ref())
                    .and_then(|s| s.title.as_deref());
                if let Some(title) = super::shared::axis_title_text(
                    declared,
                    y_field.title.as_deref(),
                    &y_field.name,
                ) {
                    let label_style = TextStyle::new()
                        .with_font_size(theme.label_font_size())
                        .with_font_family(theme.font_family())
                        .with_fill(FillStyle::Color(theme.foreground_color().to_string()));

                    output.add_command(DrawCmd::Text {
                        x: plot_area.x - theme.margin().left + 5.0,
                        y: plot_area.y + plot_area.height / 2.0,
                        content: title.into_owned(),
                        style: label_style,
                        anchor: TextAnchor::Middle,
                        baseline: TextBaseline::Top,
                    });
                }
            }
        }

        output
    }

    /// 渲染色标（图例）
    fn render_color_bar<T: Theme>(
        _spec: &ChartSpec,
        theme: &T,
        color_scale: &LinearScale,
        plot_area: &PlotArea,
    ) -> RenderOutput {
        let mut output = RenderOutput::new();

        let bar_width = 15.0;
        let bar_height = plot_area.height;
        let bar_x = plot_area.x + plot_area.width + 10.0;
        let bar_y = plot_area.y;

        // 使用渐变绘制色标
        let gradient = Gradient {
            kind: GradientKind::Linear {
                x0: bar_x,
                y0: bar_y + bar_height,
                x1: bar_x,
                y1: bar_y,
            },
            stops: {
                let colors = Self::stops_for(_spec, theme);
                if colors.len() >= 2 {
                    colors
                        .iter()
                        .enumerate()
                        .map(|(i, c)| {
                            GradientStop::new(i as f64 / (colors.len() - 1) as f64, c.clone())
                        })
                        .collect()
                } else {
                    let (lo, mid, hi) = theme.diverging_anchors();
                    vec![
                        GradientStop::new(0.0, lo),
                        GradientStop::new(0.5, mid),
                        GradientStop::new(1.0, hi),
                    ]
                }
            },
        };

        output.add_command(DrawCmd::Rect {
            x: bar_x,
            y: bar_y,
            width: bar_width,
            height: bar_height,
            fill: Some(FillStyle::Gradient(gradient)),
            stroke: Some(StrokeStyle::Color(theme.foreground_color().to_string())),
            corner_radius: None,
            corner_radii: None,
            id: None,
        });

        // 色标刻度标签
        let (domain_min, domain_max) = color_scale.domain();
        let text_style = TextStyle::new()
            .with_font_size(theme.tick_font_size())
            .with_font_family(theme.font_family())
            .with_fill(FillStyle::Color(theme.foreground_color().to_string()));

        let n_ticks = 3;
        for i in 0..=n_ticks {
            let t = i as f64 / n_ticks as f64;
            let y_pos = bar_y + bar_height * (1.0 - t);
            let value = domain_min + t * (domain_max - domain_min);

            // 刻度线
            output.add_command(DrawCmd::Path {
                segments: vec![
                    PathSegment::MoveTo(bar_x + bar_width, y_pos),
                    PathSegment::LineTo(bar_x + bar_width + 4.0, y_pos),
                ],
                fill: None,
                stroke: Some(StrokeStyle::Color(theme.foreground_color().to_string())),
                dash: None,
                line_cap: None,
                id: None,
            });

            // 标签
            let label = if value.fract() == 0.0 && value.abs() < 1e10 {
                format!("{}", value as i64)
            } else {
                format!("{:.1}", value)
            };

            output.add_command(DrawCmd::Text {
                x: bar_x + bar_width + 6.0,
                y: y_pos,
                content: label,
                style: text_style.clone(),
                anchor: TextAnchor::Start,
                baseline: TextBaseline::Middle,
            });
        }

        output
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::spec::{Encoding, Field, Mark};
    use crate::theme::DefaultTheme;
    use deneb_core::{Column, DataType, FieldValue};

    fn create_heatmap_data() -> DataTable {
        DataTable::with_columns(vec![
            Column::new(
                "x_cat",
                DataType::Nominal,
                vec![
                    FieldValue::Text("A".to_string()),
                    FieldValue::Text("A".to_string()),
                    FieldValue::Text("B".to_string()),
                    FieldValue::Text("B".to_string()),
                ],
            ),
            Column::new(
                "y_cat",
                DataType::Nominal,
                vec![
                    FieldValue::Text("X".to_string()),
                    FieldValue::Text("Y".to_string()),
                    FieldValue::Text("X".to_string()),
                    FieldValue::Text("Y".to_string()),
                ],
            ),
            Column::new(
                "value",
                DataType::Quantitative,
                vec![
                    FieldValue::Numeric(10.0),
                    FieldValue::Numeric(20.0),
                    FieldValue::Numeric(30.0),
                    FieldValue::Numeric(40.0),
                ],
            ),
        ])
    }

    fn create_heatmap_spec() -> ChartSpec {
        ChartSpec::builder()
            .mark(Mark::Heatmap)
            .encoding(
                Encoding::new()
                    .x(Field::nominal("x_cat"))
                    .y(Field::nominal("y_cat"))
                    .color(Field::quantitative("value")),
            )
            .width(400.0)
            .height(300.0)
            .build()
            .unwrap()
    }

    #[test]
    fn test_heatmap_render_basic() {
        let spec = create_heatmap_spec();
        let theme = DefaultTheme;
        let data = create_heatmap_data();

        let result = HeatmapChart::render(&spec, &theme, &data);
        assert!(result.is_ok());

        let output = result.unwrap();
        assert_eq!(output.hit_regions.len(), 4);
        assert!(output.layers.get_layer(LayerKind::Data).is_some());
        assert!(output.layers.get_layer(LayerKind::Legend).is_some());
    }

    #[test]
    fn test_heatmap_render_empty_data() {
        let spec = create_heatmap_spec();
        let theme = DefaultTheme;
        let data = DataTable::with_columns(vec![
            Column::new("x_cat", DataType::Nominal, vec![]),
            Column::new("y_cat", DataType::Nominal, vec![]),
            Column::new("value", DataType::Quantitative, vec![]),
        ]);

        let result = HeatmapChart::render(&spec, &theme, &data);
        assert!(result.is_ok());

        let output = result.unwrap();
        assert!(output.hit_regions.is_empty());
        assert!(output.layers.get_layer(LayerKind::Background).is_some());
    }

    #[test]
    fn test_heatmap_render_with_title() {
        let spec = ChartSpec::builder()
            .mark(Mark::Heatmap)
            .encoding(
                Encoding::new()
                    .x(Field::nominal("x_cat"))
                    .y(Field::nominal("y_cat"))
                    .color(Field::quantitative("value")),
            )
            .title("Test Heatmap")
            .width(400.0)
            .height(300.0)
            .build()
            .unwrap();

        let theme = DefaultTheme;
        let data = create_heatmap_data();

        let result = HeatmapChart::render(&spec, &theme, &data);
        assert!(result.is_ok());

        let output = result.unwrap();
        let title_layer = output.layers.get_layer(LayerKind::Title);
        assert!(title_layer.is_some());
        assert!(!title_layer.unwrap().commands.is_empty());
    }

    #[test]
    fn test_heatmap_color_for_value() {
        // 低值 → 蓝色
        let low = HeatmapChart::color_for_value(0.0);
        assert!(low.starts_with('#'));
        // 应接近 "#313695"
        assert_eq!(low, "#313695");

        // 高值 → 红色
        let high = HeatmapChart::color_for_value(1.0);
        assert_eq!(high, "#a50026");

        // 中值
        let mid = HeatmapChart::color_for_value(0.5);
        assert_eq!(mid, "#f7f7f7");
    }

    #[test]
    fn test_heatmap_validate_missing_field() {
        let spec = create_heatmap_spec();
        let theme = DefaultTheme;
        let data =
            DataTable::with_columns(vec![Column::new("wrong_field", DataType::Nominal, vec![])]);

        let result = HeatmapChart::render(&spec, &theme, &data);
        assert!(result.is_err());
        assert!(result.unwrap_err().to_string().contains("not found"));
    }

    #[test]
    fn test_heatmap_single_cell() {
        let spec = create_heatmap_spec();
        let theme = DefaultTheme;
        let data = DataTable::with_columns(vec![
            Column::new(
                "x_cat",
                DataType::Nominal,
                vec![FieldValue::Text("A".to_string())],
            ),
            Column::new(
                "y_cat",
                DataType::Nominal,
                vec![FieldValue::Text("X".to_string())],
            ),
            Column::new(
                "value",
                DataType::Quantitative,
                vec![FieldValue::Numeric(42.0)],
            ),
        ]);

        let result = HeatmapChart::render(&spec, &theme, &data);
        assert!(result.is_ok());
        let output = result.unwrap();
        assert_eq!(output.hit_regions.len(), 1);
    }

    #[test]
    fn test_render_deterministic_across_calls() {
        // 回归:HashSet 随机序导致单元格位置与轴刻度标签跨渲染洗牌
        // (条带序不稳定会让 hover/选中重渲染时热力图"乱跳")
        let spec = create_heatmap_spec();
        let theme = DefaultTheme;
        let data = create_heatmap_data();

        let first = HeatmapChart::render(&spec, &theme, &data).unwrap();
        let cells_of = |out: &ChartOutput| -> Vec<(f64, f64)> {
            out.layers
                .get_layer(LayerKind::Data)
                .unwrap()
                .commands
                .semantic
                .iter()
                .map(|c| match c {
                    DrawCmd::Rect { x, y, .. } => (*x, *y),
                    _ => (0.0, 0.0),
                })
                .collect()
        };
        // 轴刻度标签序覆盖 layout 层的类别去重路径
        let axis_labels_of = |out: &ChartOutput| -> Vec<String> {
            out.layers
                .get_layer(LayerKind::Axis)
                .unwrap()
                .commands
                .semantic
                .iter()
                .filter_map(|c| match c {
                    DrawCmd::Text { content, .. } => Some(content.clone()),
                    _ => None,
                })
                .collect()
        };
        let (c1, l1) = (cells_of(&first), axis_labels_of(&first));
        assert_eq!(c1.len(), 4);
        for _ in 0..8 {
            let again = HeatmapChart::render(&spec, &theme, &data).unwrap();
            assert_eq!(c1, cells_of(&again), "单元格位置必须跨渲染确定");
            assert_eq!(l1, axis_labels_of(&again), "轴刻度标签序必须跨渲染确定");
        }
    }

    #[test]
    fn test_heatmap_all_same_value() {
        let spec = create_heatmap_spec();
        let theme = DefaultTheme;
        let data = DataTable::with_columns(vec![
            Column::new(
                "x_cat",
                DataType::Nominal,
                vec![
                    FieldValue::Text("A".to_string()),
                    FieldValue::Text("B".to_string()),
                ],
            ),
            Column::new(
                "y_cat",
                DataType::Nominal,
                vec![
                    FieldValue::Text("X".to_string()),
                    FieldValue::Text("X".to_string()),
                ],
            ),
            Column::new(
                "value",
                DataType::Quantitative,
                vec![FieldValue::Numeric(50.0), FieldValue::Numeric(50.0)],
            ),
        ]);

        let result = HeatmapChart::render(&spec, &theme, &data);
        assert!(result.is_ok());
        let output = result.unwrap();
        assert_eq!(output.hit_regions.len(), 2);
    }
}

/// CSS hex("#rrggbb"/"#rgb")→ (r, g, b) u8;解析失败回退中灰(可视化温和降级)
#[cfg(test)]
fn parse_hex_rgb(css: &str) -> (u8, u8, u8) {
    let h = css.trim().strip_prefix('#').unwrap_or(css.trim());
    match h.len() {
        3 => (
            u8::from_str_radix(&h[0..1].repeat(2), 16).unwrap_or(0x80),
            u8::from_str_radix(&h[1..2].repeat(2), 16).unwrap_or(0x80),
            u8::from_str_radix(&h[2..3].repeat(2), 16).unwrap_or(0x80),
        ),
        6 => (
            u8::from_str_radix(&h[0..2], 16).unwrap_or(0x80),
            u8::from_str_radix(&h[2..4], 16).unwrap_or(0x80),
            u8::from_str_radix(&h[4..6], 16).unwrap_or(0x80),
        ),
        _ => (0x80, 0x80, 0x80),
    }
}
