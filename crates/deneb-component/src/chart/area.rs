use crate::chart::ChartOutput;
use crate::error::ComponentError;
use crate::layout::{compute_layout, PlotArea};
use crate::spec::ChartSpec;
use crate::theme::{DefaultTheme, Theme};
use deneb_core::algorithm::lttb;
use deneb_core::*;
use std::collections::HashMap;

/// Scale wrapper enum for dynamic dispatch
enum NumericScale {
    Linear(LinearScale),
    Time(TimeScale),
    Band(BandScale),
}

impl NumericScale {
    fn map(&self, input: f64) -> f64 {
        match self {
            NumericScale::Linear(s) => s.map(input),
            NumericScale::Time(s) => s.map(input),
            NumericScale::Band(s) => s.band_center(&input.to_string()).unwrap_or(0.0),
        }
    }

    fn map_value(&self, value: &FieldValue) -> Option<f64> {
        match self {
            NumericScale::Linear(s) => value.as_numeric().map(|v| s.map(v)),
            NumericScale::Time(s) => value
                .as_timestamp()
                .or_else(|| value.as_numeric())
                .map(|v| s.map(v)),
            NumericScale::Band(s) => {
                crate::chart::shared::category_text(value).and_then(|text| s.band_center(&text))
            }
        }
    }
}

/// 堆叠系列数据
struct StackedSeries {
    /// 行索引
    indices: Vec<usize>,
    /// 堆叠后的 y 值
    y_values: Vec<f64>,
}

/// AreaChart 渲染器
///
/// 负责将数据渲染为面积图，支持多系列堆叠、降采样、交互检测等功能。
pub struct AreaChart;

impl AreaChart {
    /// 渲染面积图
    ///
    /// # Arguments
    ///
    /// * `spec` - 图表规格
    /// * `theme` - 主题配置
    /// * `data` - 数据表
    ///
    /// # Returns
    ///
    /// 返回渲染结果，包含分层渲染指令和命中测试区域
    ///
    /// # Errors
    ///
    /// - 数据为空时返回空图表
    /// - 缺少必要字段时返回错误
    /// - 数据类型不匹配时返回错误
    pub fn render<T: Theme>(
        spec: &ChartSpec,
        theme: &T,
        data: &DataTable,
    ) -> Result<ChartOutput, ComponentError> {
        // 1. 验证数据
        Self::validate_data(spec, data)?;

        if data.is_empty() {
            return Ok(Self::render_empty(spec, theme));
        }

        // 2. 计算布局
        let layout = compute_layout(spec, theme, data);

        // 3. 构建 Scale
        let x_scale = Self::build_x_scale(spec, &layout.plot_area, data)?;
        let y_scale = Self::build_y_scale(spec, &layout.plot_area, data)?;

        // 4. 按系列分组数据（color encoding 分组）
        let series = Self::group_data_by_series(spec, data);

        // 5. 计算堆叠（如果有多系列）
        let stacked_series = Self::compute_stacked_values(&series, data, spec);

        // 6. 为每个系列生成面积路径（隐藏系列仍占原调色板槽，余下系列颜色不漂移）
        let palette_slots = stacked_series.len()
            + if spec.layers.is_empty() {
                spec.hidden_series.len()
            } else {
                0
            };
        let palette = theme.palette(palette_slots.max(1));
        let mut area_commands = Vec::new();
        let mut legend_colors = Vec::new();
        let mut all_hit_regions = Vec::new();

        for (series_idx, stacked_data) in stacked_series.iter().enumerate() {
            let series_key = series.get(series_idx).and_then(|(k, _)| k.clone());
            let hidden_before = if spec.layers.is_empty() {
                let key = series_key.as_deref().unwrap_or("");
                spec.hidden_series
                    .iter()
                    .filter(|h| h.as_str() < key)
                    .count()
            } else {
                0
            };
            let palette_color = palette
                .get((series_idx + hidden_before) % palette.len())
                .unwrap_or(&palette[0])
                .clone();
            // v5 per-series 样式覆盖(color encoding 字段值匹配,"*" 通配)
            let style = spec.series_style_for(series_key.as_deref());
            let color = style
                .and_then(|s| s.color.clone())
                .unwrap_or_else(|| palette_color.clone());
            let stroke_width = style
                .and_then(|s| s.stroke_width)
                .unwrap_or_else(|| theme.default_stroke_width());
            let dash = style.and_then(|s| s.dash.clone());
            // v5 fill-opacity:面积填充不透明度(0-1 钳制),渐变顶停止
            // 色与单点矩形按其缩放;描边不受影响
            let fill_opacity = style
                .and_then(|s| s.fill_opacity)
                .unwrap_or(1.0)
                .clamp(0.0, 1.0);
            legend_colors.push(color.clone());

            // 映射数据到像素坐标
            let points = Self::map_data_to_points(
                &stacked_data.indices,
                stacked_data.y_values.as_slice(),
                data,
                &x_scale,
                &y_scale,
                spec,
            )?;

            if points.is_empty() {
                continue;
            }

            // 降采样（如果数据点超过 10000）
            let downsampled_points = if points.len() > 10000 {
                lttb(&points, layout.plot_area.width as usize)
            } else {
                points.clone()
            };

            // 生成面积路径(v5 interpolate 面:上边界与 line 同单源插值器)
            let baseline = y_scale.map(0.0); // Y 轴的 0 值位置
            let area_cmd = Self::generate_area_path(
                &downsampled_points,
                baseline,
                &color,
                stroke_width,
                dash,
                fill_opacity,
                style.and_then(|s| s.fill_gradient.as_ref()),
                spec.interpolate.unwrap_or(crate::spec::Interpolate::Linear),
            );
            area_commands.push(area_cmd);

            // 生成 HitRegion
            let hit_regions = Self::generate_hit_regions(
                &points,
                baseline,
                series_idx,
                &stacked_data.indices,
                data,
            );
            let hit_base = all_hit_regions.len();
            all_hit_regions.extend(hit_regions);

            // v5 series.point 强制开(顶点标记,与 line 同形 r2.5 白边圆):
            // area 缺省不画标记(None/false = 既有行为零漂移),显式 true
            // 才画 — line/area 同享开关面。命令身份 = hit-region 全局索引
            // (宿主 per-point hover 采样键,与 line 同构)
            if style.and_then(|s| s.point) == Some(true) {
                let white = theme.background_color().to_string();
                for (i, &(x, y)) in points.iter().enumerate() {
                    area_commands.push(DrawCmd::Circle {
                        cx: x,
                        cy: y,
                        r: 2.5,
                        fill: Some(FillStyle::Color(color.to_string())),
                        stroke: Some(StrokeStyle::WithWidth {
                            color: white.clone(),
                            width: 1.0,
                        }),
                        id: Some((hit_base + i) as u32),
                    });
                }
            }
        }

        // 7. 参考线(v5 样式面)— Annotation 层,非交互件不入 hit-regions
        let x_max = spec
            .encoding
            .x
            .as_ref()
            .and_then(|f| data.get_column(&f.name))
            .and_then(|col| Self::get_numeric_range(col).ok())
            .map(|(_, max)| max);
        let y_max = spec
            .encoding
            .y
            .as_ref()
            .and_then(|f| data.get_column(&f.name))
            .and_then(|col| Self::get_numeric_range(col).ok())
            .map(|(_, max)| max);
        let annotation_commands = super::shared::render_reference_lines(
            spec,
            theme,
            &layout.plot_area,
            x_max,
            y_max,
            |v| x_scale.map(v),
            |v| y_scale.map(v),
        );

        // 8. 生成轴指令（grid + axis layers）
        let (grid_commands, axis_commands) =
            super::shared::render_cartesian_grid_and_axes(spec, &layout, theme);

        // 9. 生成背景指令
        let background_commands = super::shared::render_background(spec, theme);

        // 10. 组装 RenderLayers
        let mut layers = RenderLayers::new();

        // Background 层
        layers.update_layer(LayerKind::Background, background_commands);

        // Grid 层
        layers.update_layer(LayerKind::Grid, grid_commands);

        // Axis 层
        layers.update_layer(LayerKind::Axis, axis_commands);

        // Annotation 层(参考线)
        layers.update_layer(LayerKind::Annotation, annotation_commands);

        // Data 层
        let data_output = RenderOutput::from_commands(area_commands);
        layers.update_layer(LayerKind::Data, data_output);

        // Title 层
        if let Some(title) = &spec.title {
            layers.update_layer(
                LayerKind::Title,
                super::shared::render_title(theme, title, &layout.plot_area),
            );
        }

        // Legend 层(多系列;per-series 颜色覆盖同步进图例)— 标签来自 color encoding 分组键
        if spec.legend_visible(stacked_series.len()) {
            let labels: Vec<String> = series
                .iter()
                .map(|(k, _)| k.clone().unwrap_or_default())
                .take(stacked_series.len())
                .collect();
            let colors = legend_colors;
            layers.update_layer(
                LayerKind::Legend,
                super::shared::render_legend(spec, theme, &labels, &colors, &layout.plot_area),
            );
        }

        Ok(ChartOutput {
            layers,
            hit_regions: all_hit_regions,
        })
    }

    /// 渲染空图表
    fn render_empty<T: Theme>(spec: &ChartSpec, theme: &T) -> ChartOutput {
        let mut layers = RenderLayers::new();

        // 生成背景
        let background_commands = super::shared::render_background(spec, theme);
        layers.update_layer(LayerKind::Background, background_commands);

        ChartOutput {
            layers,
            hit_regions: Vec::new(),
        }
    }

    /// 验证数据
    fn validate_data(spec: &ChartSpec, data: &DataTable) -> Result<(), ComponentError> {
        // 检查 x 编码
        if spec.encoding.x.is_none() {
            return Err(ComponentError::InvalidConfig {
                reason: "x encoding is required".to_string(),
            });
        }

        // 检查 y 编码
        if spec.encoding.y.is_none() {
            return Err(ComponentError::InvalidConfig {
                reason: "y encoding is required".to_string(),
            });
        }

        // 只有在有数据时才检查字段是否存在
        if !data.is_empty() {
            // 检查 x 字段是否存在
            if let Some(x_field) = &spec.encoding.x {
                if data.get_column(&x_field.name).is_none() {
                    return Err(ComponentError::InvalidConfig {
                        reason: format!("x field '{}' not found in data", x_field.name),
                    });
                }
            }

            // 检查 y 字段是否存在
            if let Some(y_field) = &spec.encoding.y {
                if data.get_column(&y_field.name).is_none() {
                    return Err(ComponentError::InvalidConfig {
                        reason: format!("y field '{}' not found in data", y_field.name),
                    });
                }
            }
        }

        Ok(())
    }

    /// 构建 X 轴 Scale
    fn build_x_scale(
        spec: &ChartSpec,
        plot_area: &PlotArea,
        data: &DataTable,
    ) -> Result<NumericScale, ComponentError> {
        let x_field = spec
            .encoding
            .x
            .as_ref()
            .ok_or_else(|| ComponentError::InvalidConfig {
                reason: "encoding.x is required".to_string(),
            })?;

        let column =
            data.get_column(&x_field.name)
                .ok_or_else(|| ComponentError::InvalidConfig {
                    reason: format!("column '{}' not found", x_field.name),
                })?;

        let range = (plot_area.x, plot_area.x + plot_area.width);
        let padding = spec
            .axis_config
            .as_ref()
            .and_then(|cfg| cfg.x.as_ref())
            .and_then(|s| s.band_padding)
            .map(|p| p.clamp(0.0, 0.6))
            .unwrap_or(0.3);

        let scale: NumericScale = match x_field.data_type {
            DataType::Quantitative => {
                let (min, max) = Self::get_numeric_range(column)?;
                NumericScale::Linear(LinearScale::new(min, max, range.0, range.1))
            }
            DataType::Temporal => {
                let (min, max) = Self::get_numeric_range(column)?;
                NumericScale::Time(TimeScale::new(min, max, range.0, range.1))
            }
            DataType::Nominal | DataType::Ordinal => {
                let mut cats: Vec<String> = Vec::new();
                for v in &column.values {
                    let Some(text) = crate::chart::shared::category_text(v) else {
                        continue;
                    };
                    if !cats.iter().any(|c| c == &text) {
                        cats.push(text);
                    }
                }
                NumericScale::Band(BandScale::new(cats, range.0, range.1, padding))
            }
        };

        Ok(scale)
    }

    /// 构建 Y 轴 Scale
    fn build_y_scale(
        spec: &ChartSpec,
        plot_area: &PlotArea,
        data: &DataTable,
    ) -> Result<LinearScale, ComponentError> {
        let y_field = spec
            .encoding
            .y
            .as_ref()
            .ok_or_else(|| ComponentError::InvalidConfig {
                reason: "encoding.y is required".to_string(),
            })?;

        let column =
            data.get_column(&y_field.name)
                .ok_or_else(|| ComponentError::InvalidConfig {
                    reason: format!("column '{}' not found", y_field.name),
                })?;

        let (min, max) = Self::get_numeric_range(column)?;

        let range = (plot_area.y + plot_area.height, plot_area.y); // Y 轴翻转

        // 共享域覆盖（复合层编排）：左轴各层与主轴共用同一值域
        if let Some((omin, omax)) = spec.y_domain_override {
            return Ok(LinearScale::new(omin, omax, range.0, range.1));
        }

        // 面积是长度编码 mark——填充路径闭合到 0 基线
        // （render 以 y_scale.map(0.0) 为 baseline，命中区同基线），域必须
        // 包含 0（vega-lite area scale.zero 缺省语义，与 bar 同构钳制）。
        // 缺省钳制缺失的后果：数据全正时
        // map(0.0) 沿线性外推出绘图区数百~数千像素，面积/命中区越出
        // 会话框铺到 stage（line 无填充不外推、bar 已钳 0 故二者不受
        // 影响仅 area）；344×52 wrapper 下基线落到负 y。
        let min = min.min(0.0);
        let max = max.max(0.0);
        // v5 nice-domain 面：域上界策略单源（与布局轴刻度同策略）
        let max = crate::layout::resolve_y_domain_max(spec, max);

        Ok(LinearScale::new(min, max, range.0, range.1))
    }

    /// 获取数值列的范围
    fn get_numeric_range(column: &Column) -> Result<(f64, f64), ComponentError> {
        let mut min: Option<f64> = None;
        let mut max: Option<f64> = None;

        for value in &column.values {
            if let Some(num) = value.as_numeric() {
                min = Some(min.map_or(num, |m| m.min(num)));
                max = Some(max.map_or(num, |m| m.max(num)));
            } else if let Some(ts) = value.as_timestamp() {
                min = Some(min.map_or(ts, |m| m.min(ts)));
                max = Some(max.map_or(ts, |m| m.max(ts)));
            }
        }

        match (min, max) {
            (Some(min), Some(max)) => Ok((min, max)),
            _ => Err(ComponentError::InvalidConfig {
                reason: format!("column '{}' has no valid numeric values", column.name),
            }),
        }
    }

    /// 按系列分组数据
    fn group_data_by_series(
        spec: &ChartSpec,
        data: &DataTable,
    ) -> Vec<(Option<String>, Vec<usize>)> {
        if let Some(color_field) = &spec.encoding.color {
            // 按 color 字段分组
            let mut groups: HashMap<Option<String>, Vec<usize>> = HashMap::new();

            let color_column = data.get_column(&color_field.name);
            if let Some(col) = color_column {
                for (i, value) in col.values.iter().enumerate() {
                    let key = value.as_text().map(|s| s.to_string());
                    groups.entry(key).or_default().push(i);
                }
            }

            // 排序：按 key 的字母顺序
            let mut sorted_groups: Vec<_> = groups.into_iter().collect();
            sorted_groups.sort_by(|a, b| match (a.0.as_ref(), b.0.as_ref()) {
                (Some(ka), Some(kb)) => ka.cmp(kb),
                (Some(_), None) => std::cmp::Ordering::Less,
                (None, Some(_)) => std::cmp::Ordering::Greater,
                (None, None) => std::cmp::Ordering::Equal,
            });

            sorted_groups
        } else {
            // 单系列
            vec![(None, (0..data.row_count()).collect())]
        }
    }

    /// 堆叠数据
    ///
    /// 返回每个系列的堆叠后的 y 值
    fn compute_stacked_values(
        series: &[(Option<String>, Vec<usize>)],
        data: &DataTable,
        spec: &ChartSpec,
    ) -> Vec<StackedSeries> {
        if series.len() <= 1 {
            // 单系列，不需要堆叠
            return series
                .iter()
                .map(|(_, indices)| StackedSeries {
                    indices: indices.clone(),
                    y_values: indices
                        .iter()
                        .map(|&i| Self::get_y_value(i, data, spec))
                        .collect(),
                })
                .collect();
        }

        // 多系列，计算堆叠
        let y_field = spec.encoding.y.as_ref().unwrap();
        let y_column = data.get_column(&y_field.name).unwrap();

        // 初始化累积值
        let mut accumulated: Vec<f64> = vec![0.0; data.row_count()];

        series
            .iter()
            .map(|(_, indices)| {
                let mut stacked_y = Vec::new();

                for &i in indices {
                    let y_value = y_column
                        .values
                        .get(i)
                        .and_then(|v| v.as_numeric())
                        .unwrap_or(0.0);

                    let stacked = accumulated[i] + y_value;
                    accumulated[i] = stacked;
                    stacked_y.push(stacked);
                }

                StackedSeries {
                    indices: indices.clone(),
                    y_values: stacked_y,
                }
            })
            .collect()
    }

    /// 获取指定行的 y 值
    fn get_y_value(row_index: usize, data: &DataTable, spec: &ChartSpec) -> f64 {
        if let Some(y_field) = &spec.encoding.y {
            if let Some(column) = data.get_column(&y_field.name) {
                if let Some(value) = column.values.get(row_index) {
                    if let Some(num) = value.as_numeric() {
                        return num;
                    }
                }
            }
        }
        0.0
    }

    /// 将数据映射到像素坐标
    fn map_data_to_points(
        row_indices: &[usize],
        y_values: &[f64],
        data: &DataTable,
        x_scale: &NumericScale,
        y_scale: &LinearScale,
        spec: &ChartSpec,
    ) -> Result<Vec<(f64, f64)>, ComponentError> {
        let x_field = spec
            .encoding
            .x
            .as_ref()
            .ok_or_else(|| ComponentError::InvalidConfig {
                reason: "encoding.x is required".to_string(),
            })?;

        let x_column =
            data.get_column(&x_field.name)
                .ok_or_else(|| ComponentError::InvalidConfig {
                    reason: format!("column '{}' not found", x_field.name),
                })?;

        let mut points = Vec::new();

        for (idx, &i) in row_indices.iter().enumerate() {
            let x_value = x_column
                .values
                .get(i)
                .ok_or_else(|| ComponentError::InvalidConfig {
                    reason: format!("row index {} out of bounds", i),
                })?;

            let px = x_scale
                .map_value(x_value)
                .ok_or_else(|| ComponentError::InvalidConfig {
                    reason: format!("x value at row {} cannot be mapped by x scale", i),
                })?;

            let y_num = y_values
                .get(idx)
                .ok_or_else(|| ComponentError::InvalidConfig {
                    reason: format!("y value at index {} out of bounds", idx),
                })?;

            let py = y_scale.map(*y_num);

            points.push((px, py));
        }

        Ok(points)
    }

    /// 生成面积路径
    ///
    /// 填充为垂直线性渐变（v5 样式面：系列色 → 透明，自面积顶到基线衰减；
    /// 参考 heatmap 的 `FillStyle::Gradient` 既有通路），描边为系列色实线。
    /// `fill_opacity`（v5）：面积填充不透明度乘子（0-1；渐变顶停止
    /// 色与其相乘，1.0 = 缺省渐变形态逐字节不变）。
    #[allow(clippy::too_many_arguments)]
    fn generate_area_path(
        points: &[(f64, f64)],
        baseline: f64,
        color: &str,
        stroke_width: f64,
        dash: Option<Vec<f64>>,
        fill_opacity: f64,
        fill_gradient: Option<&crate::spec::FillGradient>,
        method: crate::spec::Interpolate,
    ) -> DrawCmd {
        if points.is_empty() {
            // 空路径
            return DrawCmd::Path {
                segments: Vec::new(),
                fill: None,
                stroke: None,
                dash: None,
                line_cap: None,
                id: None,
            };
        }

        if points.len() == 1 {
            // 单点退化为矩形
            let (x, y) = points[0];
            let width = stroke_width * 2.0;
            return DrawCmd::Rect {
                x: x - width / 2.0,
                y: y - width / 2.0,
                width,
                height: width,
                fill: Some(FillStyle::Color(if fill_opacity < 1.0 {
                    deneb_core::color::with_alpha(color, fill_opacity)
                } else {
                    color.to_string()
                })),
                stroke: None,
                corner_radius: None,
                corner_radii: None,
                id: None,
            };
        }

        // 生成面积路径：上边界（插值器投影）→ 右下角基线 → 左下角基线 → 闭合
        let mut segments = super::interpolate::interpolate_segments(points, method);

        // 右下角基线
        let last_x = points.last().unwrap().0;
        segments.push(PathSegment::LineTo(last_x, baseline));

        // 左下角基线
        let first_x = points[0].0;
        segments.push(PathSegment::LineTo(first_x, baseline));

        // 闭合
        segments.push(PathSegment::Close);

        // 面积渐变：显式 fillGradient(stops/direction)优先；缺省垂直系列色 0.35→透明
        let top_y = points.iter().map(|p| p.1).fold(f64::INFINITY, f64::min);
        let gradient = if let Some(fg) = fill_gradient.filter(|g| !g.stops.is_empty()) {
            let (x0, y0, x1, y1) = if fg.horizontal {
                (first_x, top_y, last_x, top_y)
            } else {
                (first_x, top_y, first_x, baseline)
            };
            let stops = fg
                .stops
                .iter()
                .map(|s| {
                    let stop_color = if fill_opacity < 1.0 {
                        deneb_core::color::with_alpha(&s.color, fill_opacity)
                    } else {
                        s.color.clone()
                    };
                    GradientStop::new(s.offset, stop_color)
                })
                .collect();
            Gradient {
                kind: GradientKind::Linear { x0, y0, x1, y1 },
                stops,
            }
        } else {
            Gradient {
                kind: GradientKind::Linear {
                    x0: first_x,
                    y0: top_y,
                    x1: first_x,
                    y1: baseline,
                },
                stops: vec![
                    GradientStop::new(0.0, Self::add_alpha(color, 0.35 * fill_opacity)),
                    GradientStop::new(1.0, Self::add_alpha(color, 0.0)),
                ],
            }
        };

        DrawCmd::Path {
            segments,
            fill: Some(FillStyle::Gradient(gradient)),
            stroke: Some(StrokeStyle::WithWidth {
                color: color.to_string(),
                width: stroke_width,
            }),
            dash,
            line_cap: None,
            id: None,
        }
    }

    /// 为颜色添加 alpha 通道
    fn add_alpha(hex_color: &str, alpha: f64) -> String {
        // 解析 hex 颜色
        let hex = hex_color.trim_start_matches('#');

        if hex.len() == 6 {
            // RGB 格式
            let r = u8::from_str_radix(&hex[0..2], 16).unwrap_or(0);
            let g = u8::from_str_radix(&hex[2..4], 16).unwrap_or(0);
            let b = u8::from_str_radix(&hex[4..6], 16).unwrap_or(0);
            format!("rgba({}, {}, {}, {:.2})", r, g, b, alpha)
        } else {
            // 其他格式（如已有 alpha），返回原色
            hex_color.to_string()
        }
    }

    #[cfg(test)]
    /// 构造垂直渐变停止点(测试断言消费)
    fn gradient_stops_of(cmd: &DrawCmd) -> Option<Vec<(f64, String)>> {
        match cmd {
            DrawCmd::Path {
                fill: Some(FillStyle::Gradient(g)),
                ..
            } => Some(
                g.stops
                    .iter()
                    .map(|s| (s.offset, s.color.clone()))
                    .collect(),
            ),
            _ => None,
        }
    }

    /// 生成命中测试区域
    fn generate_hit_regions(
        points: &[(f64, f64)],
        baseline: f64,
        series_idx: usize,
        row_indices: &[usize],
        data: &DataTable,
    ) -> Vec<HitRegion> {
        let mut regions = Vec::new();

        for ((x, y), &row_idx) in points.iter().zip(row_indices.iter()) {
            // 获取该行的数据值
            let row_data: Vec<FieldValue> = data
                .columns
                .iter()
                .filter_map(|col| col.values.get(row_idx).cloned())
                .collect();

            // 使用矩形包围盒（从点到基线的区域）
            let height = (baseline - y).abs();
            let region = HitRegion::from_rect(
                x - 2.0, // 左右各扩展 2px
                y.min(baseline),
                4.0,
                height,
                row_idx,
                Some(series_idx),
                row_data,
            )
            .with_hover(HoverEffect::brighten(0.08));
            regions.push(region);
        }

        regions
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::spec::{Encoding, Mark};
    use deneb_core::{Column, DataType, FieldValue};

    fn create_test_data() -> DataTable {
        DataTable::with_columns(vec![
            Column::new(
                "x",
                DataType::Quantitative,
                vec![
                    FieldValue::Numeric(0.0),
                    FieldValue::Numeric(1.0),
                    FieldValue::Numeric(2.0),
                    FieldValue::Numeric(3.0),
                    FieldValue::Numeric(4.0),
                ],
            ),
            Column::new(
                "y",
                DataType::Quantitative,
                vec![
                    FieldValue::Numeric(10.0),
                    FieldValue::Numeric(20.0),
                    FieldValue::Numeric(15.0),
                    FieldValue::Numeric(25.0),
                    FieldValue::Numeric(30.0),
                ],
            ),
        ])
    }

    fn create_test_spec() -> ChartSpec {
        ChartSpec::builder()
            .mark(Mark::Area)
            .encoding(
                Encoding::new()
                    .x(crate::spec::Field::quantitative("x"))
                    .y(crate::spec::Field::quantitative("y")),
            )
            .title("Test Area Chart")
            .width(800.0)
            .height(400.0)
            .build()
            .unwrap()
    }

    #[test]
    fn test_area_chart_render_basic() {
        let spec = create_test_spec();
        let theme = crate::theme::DefaultTheme;
        let data = create_test_data();

        let result = AreaChart::render(&spec, &theme, &data);

        assert!(result.is_ok());
        let output = result.unwrap();

        // 验证层数
        assert_eq!(output.layers.all().len(), 7);

        // 验证有脏层
        assert!(output.has_dirty_layers());

        // 验证有命中区域
        assert_eq!(output.hit_regions.len(), 5);
    }

    #[test]
    fn test_area_chart_render_empty() {
        let spec = create_test_spec();
        let theme = crate::theme::DefaultTheme;
        let data = DataTable::new();

        let result = AreaChart::render(&spec, &theme, &data);

        assert!(result.is_ok());
        let output = result.unwrap();

        // 验证只有背景层
        assert!(!output
            .layers
            .get_layer(LayerKind::Background)
            .unwrap()
            .commands
            .is_empty());
        assert!(output
            .layers
            .get_layer(LayerKind::Data)
            .unwrap()
            .commands
            .is_empty());
        assert!(output.hit_regions.is_empty());
    }

    #[test]
    fn test_area_chart_render_single_point() {
        let spec = create_test_spec();
        let theme = crate::theme::DefaultTheme;
        let data = DataTable::with_columns(vec![
            Column::new("x", DataType::Quantitative, vec![FieldValue::Numeric(0.0)]),
            Column::new("y", DataType::Quantitative, vec![FieldValue::Numeric(10.0)]),
        ]);

        let result = AreaChart::render(&spec, &theme, &data);

        assert!(result.is_ok());
        let output = result.unwrap();

        // 单点应该退化为矩形
        let data_layer = output.layers.get_layer(LayerKind::Data).unwrap();
        assert_eq!(data_layer.commands.len(), 1);
        if let DrawCmd::Rect { .. } = &data_layer.commands.semantic[0] {
            // 正确
        } else {
            panic!("Expected Rect for single point");
        }
    }

    // ---- 面积基线域含 0（数据全正时 map(0.0) 不得外推出绘图区）----

    /// 全正数据（min > 0）：y 域必须钳到含 0，基线落在
    /// 绘图区底缘而非线性外推越界。修复前 344×52 下基线落到负 y
    /// （fill/命中区越出会话框铺满 stage）。
    #[test]
    fn test_area_domain_includes_zero_for_all_positive_data() {
        let spec = ChartSpec::builder()
            .mark(Mark::Area)
            .encoding(
                Encoding::new()
                    .x(crate::spec::Field::quantitative("x"))
                    .y(crate::spec::Field::quantitative("y")),
            )
            .width(344.0)
            .height(52.0)
            .build()
            .unwrap();
        let theme = crate::theme::DefaultTheme;
        let data = DataTable::with_columns(vec![
            Column::new(
                "x",
                DataType::Quantitative,
                vec![
                    FieldValue::Numeric(1.0),
                    FieldValue::Numeric(2.0),
                    FieldValue::Numeric(3.0),
                    FieldValue::Numeric(4.0),
                ],
            ),
            Column::new(
                "y",
                DataType::Quantitative,
                vec![
                    FieldValue::Numeric(480.0),
                    FieldValue::Numeric(530.0),
                    FieldValue::Numeric(505.0),
                    FieldValue::Numeric(520.0),
                ],
            ),
        ]);

        let y_scale =
            AreaChart::build_y_scale(&spec, &layout_plot(&spec, &theme, &data), &data).unwrap();
        let (dom_min, dom_max) = y_scale.domain();
        assert_eq!(dom_min, 0.0, "全正数据域必须含 0,否则基线外推越界");
        // nice 档位上界:530 → 600(nice_step(106)=100)
        assert_eq!(dom_max, 600.0);

        // 端到端几何钉:344×52 下整条面积路径(含基线闭合段)不越出会话框
        let output = AreaChart::render(&spec, &theme, &data).unwrap();
        let data_layer = output.layers.get_layer(LayerKind::Data).unwrap();
        assert!(!data_layer.commands.is_empty());
        for cmd in &data_layer.commands.semantic {
            if let DrawCmd::Path { segments, .. } = cmd {
                for seg in segments {
                    let y = match seg {
                        PathSegment::MoveTo(_, y) | PathSegment::LineTo(_, y) => *y,
                        _ => continue,
                    };
                    assert!(
                        (0.0..=52.0).contains(&y),
                        "面积路径 y={y} 越出 344×52 会话框(基线外推回潮)"
                    );
                }
            }
        }
    }

    /// 负值数据:域含 0 且基线映射到绘图区内(0 为域上界 → 翻转 range 顶)。
    #[test]
    fn test_area_domain_keeps_negative_range_with_zero_ceiling() {
        let spec = ChartSpec::builder()
            .mark(Mark::Area)
            .encoding(
                Encoding::new()
                    .x(crate::spec::Field::quantitative("x"))
                    .y(crate::spec::Field::quantitative("y")),
            )
            .width(400.0)
            .height(300.0)
            .build()
            .unwrap();
        let theme = crate::theme::DefaultTheme;
        let data = DataTable::with_columns(vec![
            Column::new(
                "x",
                DataType::Quantitative,
                vec![FieldValue::Numeric(1.0), FieldValue::Numeric(2.0)],
            ),
            Column::new(
                "y",
                DataType::Quantitative,
                vec![FieldValue::Numeric(-30.0), FieldValue::Numeric(-5.0)],
            ),
        ]);
        let y_scale =
            AreaChart::build_y_scale(&spec, &layout_plot(&spec, &theme, &data), &data).unwrap();
        assert_eq!(y_scale.domain(), (-30.0, 0.0));
        // 基线 = map(0) = 翻转 range 顶 = plot.y(域上界)
        let plot = layout_plot(&spec, &theme, &data);
        assert!((y_scale.map(0.0) - plot.y).abs() < 1e-9);
    }

    fn layout_plot(
        spec: &ChartSpec,
        theme: &crate::theme::DefaultTheme,
        data: &DataTable,
    ) -> PlotArea {
        compute_layout(spec, theme, data).plot_area
    }

    #[test]
    fn test_area_chart_render_multi_series_stacked() {
        let spec = ChartSpec::builder()
            .mark(Mark::Area)
            .encoding(
                Encoding::new()
                    .x(crate::spec::Field::quantitative("x"))
                    .y(crate::spec::Field::quantitative("y"))
                    .color(crate::spec::Field::nominal("category")),
            )
            .width(800.0)
            .height(400.0)
            .build()
            .unwrap();

        let data = DataTable::with_columns(vec![
            Column::new(
                "x",
                DataType::Quantitative,
                vec![
                    FieldValue::Numeric(0.0),
                    FieldValue::Numeric(1.0),
                    FieldValue::Numeric(0.0),
                    FieldValue::Numeric(1.0),
                ],
            ),
            Column::new(
                "y",
                DataType::Quantitative,
                vec![
                    FieldValue::Numeric(10.0),
                    FieldValue::Numeric(20.0),
                    FieldValue::Numeric(15.0),
                    FieldValue::Numeric(25.0),
                ],
            ),
            Column::new(
                "category",
                DataType::Nominal,
                vec![
                    FieldValue::Text("A".to_string()),
                    FieldValue::Text("A".to_string()),
                    FieldValue::Text("B".to_string()),
                    FieldValue::Text("B".to_string()),
                ],
            ),
        ]);

        let theme = crate::theme::DefaultTheme;
        let result = AreaChart::render(&spec, &theme, &data);

        assert!(result.is_ok());
        let output = result.unwrap();

        // 应该有两个堆叠的面积
        let data_layer = output.layers.get_layer(LayerKind::Data).unwrap();
        assert_eq!(data_layer.commands.len(), 2);
    }

    #[test]
    fn test_area_chart_add_alpha() {
        let color = "#4e79a7";
        let with_alpha = AreaChart::add_alpha(color, 0.3);
        assert_eq!(with_alpha, "rgba(78, 121, 167, 0.30)");

        let color2 = "#ff0000";
        let with_alpha2 = AreaChart::add_alpha(color2, 0.5);
        assert_eq!(with_alpha2, "rgba(255, 0, 0, 0.50)");
    }

    #[test]
    fn test_area_chart_downsample() {
        let spec = create_test_spec();
        let theme = crate::theme::DefaultTheme;

        // 创建大数据集（超过 10000 点）
        let large_data: Vec<FieldValue> =
            (0..15000).map(|i| FieldValue::Numeric(i as f64)).collect();

        let data = DataTable::with_columns(vec![
            Column::new("x", DataType::Quantitative, large_data.clone()),
            Column::new("y", DataType::Quantitative, large_data),
        ]);

        let result = AreaChart::render(&spec, &theme, &data);

        assert!(result.is_ok());
        let output = result.unwrap();

        // 应该成功渲染并降采样
        assert!(
            output
                .layers
                .get_layer(LayerKind::Data)
                .unwrap()
                .commands
                .len()
                > 0
        );
    }

    #[test]
    fn test_area_chart_hit_regions() {
        let spec = create_test_spec();
        let theme = crate::theme::DefaultTheme;
        let data = create_test_data();

        let result = AreaChart::render(&spec, &theme, &data).unwrap();

        // 验证命中区域
        assert_eq!(result.hit_regions.len(), 5);

        // 验证第一个命中区域
        let first_region = &result.hit_regions[0];
        assert_eq!(first_region.index, 0);
        assert_eq!(first_region.series, Some(0));

        // 验证命中区域包含正确的数据值
        assert_eq!(first_region.data.len(), 2); // 2 列
    }

    // ---- v5 样式面:渐变填充 + per-series 样式 + 参考线 ----

    #[test]
    fn test_area_gradient_fill_vertical_series_color_to_transparent() {
        let spec = create_test_spec();
        let theme = crate::theme::DefaultTheme;
        let data = create_test_data();

        let output = AreaChart::render(&spec, &theme, &data).unwrap();
        let data_layer = output.layers.get_layer(LayerKind::Data).unwrap();
        assert_eq!(data_layer.commands.len(), 1);

        // 填充为垂直线性渐变:顶(α0.35 系列色)→ 底(全透明)
        let stops = AreaChart::gradient_stops_of(&data_layer.commands.semantic[0])
            .expect("面积填充应为渐变");
        assert_eq!(stops.len(), 2);
        assert_eq!(stops[0].0, 0.0);
        assert_eq!(stops[0].1, "rgba(31, 119, 180, 0.35)", "顶 = 系列色 α0.35");
        assert_eq!(stops[1].0, 1.0);
        assert_eq!(stops[1].1, "rgba(31, 119, 180, 0.00)", "底 = 全透明");

        // 渐变方向为垂直(y0 < y1,x 恒定)
        if let DrawCmd::Path {
            fill: Some(FillStyle::Gradient(g)),
            stroke: Some(s),
            ..
        } = &data_layer.commands.semantic[0]
        {
            if let GradientKind::Linear { x0, y0, x1, y1 } = g.kind {
                assert!((x0 - x1).abs() < 1e-9, "垂直渐变 x 恒定");
                assert!(y0 < y1, "自顶向基线衰减");
            }
            match s {
                StrokeStyle::WithWidth { color, width } => {
                    assert_eq!(color, "#1f77b4");
                    assert!((width - 1.0).abs() < 1e-9);
                }
                other => panic!("描边应为系列色: {:?}", other),
            }
        } else {
            panic!("应为带渐变填充+描边的 Path");
        }
    }

    // ---- v5:series fill-opacity(面积填充不透明度) ----

    #[test]
    fn test_area_fill_opacity_scales_gradient_wash() {
        let spec = ChartSpec::builder()
            .mark(Mark::Area)
            .encoding(
                Encoding::new()
                    .x(crate::spec::Field::quantitative("x"))
                    .y(crate::spec::Field::quantitative("y")),
            )
            .width(800.0)
            .height(400.0)
            .with_series_style(crate::spec::SeriesStyle {
                field_value: "*".to_string(),
                color: Some("#1f77b4".to_string()),
                stroke_width: None,
                dash: None,
                pattern: None,
                fill_opacity: Some(0.5),
                pattern_cap: None,
                point: None,
                pattern_color: None,
                pattern_spacing: None,
                fill_gradient: None,
            })
            .build()
            .unwrap();
        let theme = crate::theme::DefaultTheme;
        let data = create_test_data();

        let output = AreaChart::render(&spec, &theme, &data).unwrap();
        let data_layer = output.layers.get_layer(LayerKind::Data).unwrap();
        // 渐变顶停止色 = 0.35 × 0.5 = 0.175;底恒全透明;描边不受影响
        let stops = AreaChart::gradient_stops_of(&data_layer.commands.semantic[0])
            .expect("面积填充应为渐变");
        assert_eq!(
            stops[0].1, "rgba(31, 119, 180, 0.17)",
            "顶 = α0.35×0.5(add_alpha 两位小数)"
        );
        assert_eq!(stops[1].1, "rgba(31, 119, 180, 0.00)", "底 = 全透明");
        if let DrawCmd::Path {
            stroke: Some(StrokeStyle::WithWidth { color, .. }),
            ..
        } = &data_layer.commands.semantic[0]
        {
            assert_eq!(color, "#1f77b4", "描边不随 fill-opacity 变透明");
        } else {
            panic!("应为带描边 Path");
        }
    }

    #[test]
    fn test_area_per_series_style_and_reference_lines() {
        let spec = ChartSpec::builder()
            .mark(Mark::Area)
            .encoding(
                Encoding::new()
                    .x(crate::spec::Field::quantitative("x"))
                    .y(crate::spec::Field::quantitative("y"))
                    .color(crate::spec::Field::nominal("category")),
            )
            .width(800.0)
            .height(400.0)
            .with_series_style(crate::spec::SeriesStyle {
                field_value: "*".to_string(),
                color: Some("#2ca02c".to_string()),
                stroke_width: None,
                dash: Some(vec![4.0, 2.0]),
                pattern: None,
                fill_opacity: None,
                pattern_cap: None,
                point: None,
                pattern_color: None,
                pattern_spacing: None,
                fill_gradient: None,
            })
            .with_reference_line(crate::spec::ReferenceLine::dashed(
                crate::spec::ReferenceAxis::Y,
                20.0,
            ))
            .build()
            .unwrap();

        let data = DataTable::with_columns(vec![
            Column::new(
                "x",
                DataType::Quantitative,
                vec![
                    FieldValue::Numeric(0.0),
                    FieldValue::Numeric(1.0),
                    FieldValue::Numeric(0.0),
                    FieldValue::Numeric(1.0),
                ],
            ),
            Column::new(
                "y",
                DataType::Quantitative,
                vec![
                    FieldValue::Numeric(10.0),
                    FieldValue::Numeric(20.0),
                    FieldValue::Numeric(15.0),
                    FieldValue::Numeric(25.0),
                ],
            ),
            Column::new(
                "category",
                DataType::Nominal,
                vec![
                    FieldValue::Text("A".to_string()),
                    FieldValue::Text("A".to_string()),
                    FieldValue::Text("B".to_string()),
                    FieldValue::Text("B".to_string()),
                ],
            ),
        ]);

        let theme = crate::theme::DefaultTheme;
        let output = AreaChart::render(&spec, &theme, &data).unwrap();

        // "*" 通配:两系列均覆盖为绿色 + 虚线描边
        let data_layer = output.layers.get_layer(LayerKind::Data).unwrap();
        let strokes: Vec<_> = data_layer
            .commands
            .semantic
            .iter()
            .filter_map(|c| match c {
                DrawCmd::Path { stroke, dash, .. } => Some((stroke.clone(), dash.clone())),
                _ => None,
            })
            .collect();
        assert_eq!(strokes.len(), 2);
        for (stroke, dash) in &strokes {
            match stroke {
                Some(StrokeStyle::WithWidth { color, .. }) => assert_eq!(color, "#2ca02c"),
                other => panic!("通配样式未生效: {:?}", other),
            }
            assert_eq!(dash.as_deref(), Some(&[4.0, 2.0][..]));
        }

        // 参考线入 Annotation 层,hit-regions 不受影响
        let annotation = output.layers.get_layer(LayerKind::Annotation).unwrap();
        assert_eq!(annotation.commands.len(), 1);
        assert_eq!(output.hit_regions.len(), 4);
    }

    /// v5 series.point 强制开：area 缺省不画顶点标记，显式 true 才画
    /// （与 line 同形 r2.5 白边圆，line/area 同享开关面）。
    #[test]
    fn point_true_draws_vertex_marks_on_area() {
        let count_markers = |spec: &ChartSpec, data: &DataTable| {
            let theme = DefaultTheme;
            let out = AreaChart::render(spec, &theme, data).unwrap();
            out.layers
                .get_layer(LayerKind::Data)
                .map(|l| {
                    l.commands
                        .semantic
                        .iter()
                        .filter(|c| matches!(c, DrawCmd::Circle { id: Some(_), .. }))
                        .count()
                })
                .unwrap_or(0)
        };
        let spec_with_point = |point: Option<bool>| {
            let mut spec = create_test_spec();
            spec.series_style.push(crate::spec::SeriesStyle {
                field_value: "*".to_string(),
                color: None,
                stroke_width: None,
                dash: None,
                pattern: None,
                fill_opacity: None,
                pattern_cap: None,
                point,
                pattern_color: None,
                pattern_spacing: None,
                fill_gradient: None,
            });
            spec
        };
        let data = create_test_data();
        assert_eq!(
            count_markers(&spec_with_point(Some(true)), &data),
            5,
            "area series.point:true 强制开顶点标记（每点一枚）"
        );
        assert_eq!(
            count_markers(&spec_with_point(None), &data),
            0,
            "area 缺省不画顶点标记（既有行为零漂移）"
        );
    }
}
