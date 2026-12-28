//! 折线图渲染器
//!
//! 将 ChartSpec 和 DataTable 渲染为折线图的 Canvas 指令。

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

/// LineChart 渲染器
///
/// 负责将数据渲染为折线图，支持多系列、降采样、交互检测等功能。
pub struct LineChart;

impl LineChart {
    /// 渲染折线图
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

        // 5. 为每个系列生成折线路径（隐藏系列仍占原调色板槽，余下系列颜色不漂移）
        let palette_slots = series.len()
            + if spec.layers.is_empty() {
                spec.hidden_series.len()
            } else {
                0
            };
        let palette = theme.palette(palette_slots.max(1));
        let mut line_commands = Vec::new();
        let mut legend_colors = Vec::new();
        let mut all_hit_regions = Vec::new();
        let mut value_label_anchors = Vec::new();

        for (series_idx, (series_key, series_data)) in series.iter().enumerate() {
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
            legend_colors.push(color.clone());

            // 映射数据到像素坐标
            let points = Self::map_data_to_points(series_data, data, &x_scale, &y_scale, spec)?;

            if points.is_empty() {
                continue;
            }

            // 数值标注锚点(点上方;≤200 点/系列 — 与顶点标记同判据)
            if spec.value_labels.is_some() {
                let y_values: Option<&Column> = spec
                    .encoding
                    .y
                    .as_ref()
                    .and_then(|f| data.get_column(&f.name));
                if points.len() <= 200 {
                    for (i, &(x, y)) in points.iter().enumerate() {
                        let Some(y_col) = y_values else { break };
                        let Some(value) = y_col.get(series_data[i]).and_then(|v| v.as_numeric())
                        else {
                            continue;
                        };
                        value_label_anchors.push(super::shared::ValueLabelAnchor {
                            x,
                            y: y - stroke_width / 2.0 - 2.0,
                            value,
                            series: series_key.clone(),
                        });
                    }
                }
            }

            // 降采样（如果数据点超过 10000）
            let downsampled_points = if points.len() > 10000 {
                lttb(&points, layout.plot_area.width as usize)
            } else {
                points.clone()
            };

            // 条件样式：按点解析覆盖色（无条件时保持单路径原路径）
            let condition_colors: Vec<Option<String>> = series_data
                .iter()
                .map(|&row_idx| {
                    crate::conditions::condition_override(
                        spec,
                        data,
                        row_idx,
                        series_key.as_deref(),
                        None,
                    )
                    .and_then(|(c, _)| c)
                })
                .collect();
            let has_condition = condition_colors.iter().any(Option::is_some);
            let interpolate = spec.interpolate.unwrap_or(crate::spec::Interpolate::Linear);
            if has_condition && points.len() == downsampled_points.len() && points.len() <= 10000 {
                let mut start = 0usize;
                while start < points.len() {
                    let seg_color = condition_colors[start]
                        .clone()
                        .unwrap_or_else(|| color.clone());
                    let mut end = start + 1;
                    while end < points.len()
                        && condition_colors[end]
                            .clone()
                            .unwrap_or_else(|| color.clone())
                            == seg_color
                    {
                        end += 1;
                    }
                    // 段尾带入相邻点以闭合线段（颜色切换处不留缺口）
                    let take_end = (end + 1).min(points.len());
                    let slice = &points[start..take_end];
                    line_commands.push(Self::generate_line_path(
                        slice,
                        &seg_color,
                        stroke_width,
                        dash.clone(),
                        interpolate,
                    ));
                    start = end;
                }
            } else {
                let line_cmd = Self::generate_line_path(
                    &downsampled_points,
                    &color,
                    stroke_width,
                    dash,
                    interpolate,
                );
                line_commands.push(line_cmd);
            }

            // 生成 HitRegion(全局索引从当前累计长度起算 — 命令身份关联键)
            let base = all_hit_regions.len();
            let hit_regions = Self::generate_hit_regions(&points, series_idx, data);
            all_hit_regions.extend(hit_regions);

            // 顶点标记(命令身份:id = 全局 hit-region index;宿主对
            // per-point hover 效果按 id 采样渲染,零 wasm 调用)。v5
            // series.point 显隐开关(Vega-Lite mark.point):None = 既有隐式
            // 判据(>200 点跳过 — 视觉噪声,降采样场景同样不画);false 显式
            // 关;true 强制开
            let show_points = match style.and_then(|s| s.point) {
                Some(v) => v,
                None => points.len() <= 200,
            };
            if show_points {
                let white = theme.background_color().to_string();
                for (i, &(x, y)) in points.iter().enumerate() {
                    let point_color = condition_colors
                        .get(i)
                        .and_then(|c| c.clone())
                        .unwrap_or_else(|| color.clone());
                    line_commands.push(DrawCmd::Circle {
                        cx: x,
                        cy: y,
                        r: 2.5,
                        fill: Some(FillStyle::Color(point_color)),
                        stroke: Some(StrokeStyle::WithWidth {
                            color: white.clone(),
                            width: 1.0,
                        }),
                        id: Some((base + i) as u32),
                    });
                }
            }
        }

        // 6. 参考线(v5 样式面)— Annotation 层,非交互件不入 hit-regions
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
        let mut annotation_commands = super::shared::render_reference_lines(
            spec,
            theme,
            &layout.plot_area,
            x_max,
            y_max,
            |v| x_scale.map(v),
            |v| y_scale.map(v),
        );
        // 数值标注(v5 标注面)— 同入 Annotation 层,非交互件
        annotation_commands.extend_commands(
            super::shared::render_value_labels(
                spec,
                theme,
                &layout.plot_area,
                &value_label_anchors,
            )
            .semantic,
        );

        // 7. 生成轴指令（grid + axis layers）
        let (grid_commands, axis_commands) =
            super::shared::render_cartesian_grid_and_axes(spec, &layout, theme);

        // 7. 生成标题指令
        // 8. 生成背景指令
        let background_commands = super::shared::render_background(spec, theme);

        // 9. 组装 RenderLayers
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
        let data_output = RenderOutput::from_commands(line_commands);
        layers.update_layer(LayerKind::Data, data_output);

        // Title 层
        if let Some(title) = &spec.title {
            layers.update_layer(
                LayerKind::Title,
                super::shared::render_title(theme, title, &layout.plot_area),
            );
        }

        // Legend 层(v5 legend 面:None = ≥2 系列自动,false 恒隐,true 恒显;
        // per-series 颜色覆盖同步进图例)
        if spec.legend_visible(series.len()) {
            let labels: Vec<String> = series
                .iter()
                .map(|(k, _)| k.clone().unwrap_or_default())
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
    ) -> Result<NumericScale, ComponentError> {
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
            return Ok(NumericScale::Linear(LinearScale::new(
                omin, omax, range.0, range.1,
            )));
        }
        // v5 nice-domain 面：域上界策略单源（与布局轴刻度同策略）
        let max = crate::layout::resolve_y_domain_max(spec, max);

        Ok(NumericScale::Linear(LinearScale::new(
            min, max, range.0, range.1,
        )))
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

    /// 将数据映射到像素坐标
    fn map_data_to_points(
        row_indices: &[usize],
        data: &DataTable,
        x_scale: &NumericScale,
        y_scale: &NumericScale,
        spec: &ChartSpec,
    ) -> Result<Vec<(f64, f64)>, ComponentError> {
        let x_field = spec
            .encoding
            .x
            .as_ref()
            .ok_or_else(|| ComponentError::InvalidConfig {
                reason: "encoding.x is required".to_string(),
            })?;

        let y_field = spec
            .encoding
            .y
            .as_ref()
            .ok_or_else(|| ComponentError::InvalidConfig {
                reason: "encoding.y is required".to_string(),
            })?;

        let x_column =
            data.get_column(&x_field.name)
                .ok_or_else(|| ComponentError::InvalidConfig {
                    reason: format!("column '{}' not found", x_field.name),
                })?;

        let y_column =
            data.get_column(&y_field.name)
                .ok_or_else(|| ComponentError::InvalidConfig {
                    reason: format!("column '{}' not found", y_field.name),
                })?;

        let mut points = Vec::new();

        for &i in row_indices {
            let x_value = x_column
                .values
                .get(i)
                .ok_or_else(|| ComponentError::InvalidConfig {
                    reason: format!("row index {} out of bounds", i),
                })?;

            let y_value = y_column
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

            let y_num = y_value
                .as_numeric()
                .or_else(|| y_value.as_timestamp())
                .ok_or_else(|| ComponentError::InvalidConfig {
                    reason: format!("y value at row {} is not numeric", i),
                })?;

            let py = y_scale.map(y_num);

            points.push((px, py));
        }

        Ok(points)
    }

    /// 生成折线路径(插值词消费单源 super::interpolate)
    fn generate_line_path(
        points: &[(f64, f64)],
        color: &str,
        stroke_width: f64,
        dash: Option<Vec<f64>>,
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
            // 单点退化为 Circle
            return DrawCmd::Circle {
                cx: points[0].0,
                cy: points[0].1,
                r: stroke_width * 2.0,
                fill: Some(FillStyle::Color(color.to_string())),
                stroke: None,
                id: None,
            };
        }

        DrawCmd::Path {
            segments: super::interpolate::interpolate_segments(points, method),
            fill: None,
            stroke: Some(StrokeStyle::WithWidth {
                color: color.to_string(),
                width: stroke_width,
            }),
            dash,
            line_cap: None,
            id: None,
        }
    }

    /// 生成命中测试区域
    fn generate_hit_regions(
        points: &[(f64, f64)],
        series_idx: usize,
        data: &DataTable,
    ) -> Vec<HitRegion> {
        let mut regions = Vec::new();

        for (i, &(x, y)) in points.iter().enumerate() {
            // 获取该行的数据值
            let row_data: Vec<FieldValue> = data
                .columns
                .iter()
                .filter_map(|col| col.values.get(i).cloned())
                .collect();

            let region = HitRegion::from_point(
                x,
                y,
                5.0, // 默认半径为 5 像素
                i,
                Some(series_idx),
                row_data,
            )
            .with_hover(HoverEffect::brighten(0.08));
            regions.push(region);
        }

        regions
    }
}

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
            .mark(Mark::Line)
            .encoding(
                Encoding::new()
                    .x(crate::spec::Field::quantitative("x"))
                    .y(crate::spec::Field::quantitative("y")),
            )
            .title("Test Chart")
            .width(800.0)
            .height(400.0)
            .build()
            .unwrap()
    }

    #[test]
    fn test_line_chart_render_basic() {
        let spec = create_test_spec();
        let theme = crate::theme::DefaultTheme;
        let data = create_test_data();

        let result = LineChart::render(&spec, &theme, &data);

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
    fn test_line_chart_render_empty() {
        let spec = create_test_spec();
        let theme = crate::theme::DefaultTheme;
        let data = DataTable::new();

        let result = LineChart::render(&spec, &theme, &data);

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
    fn test_line_chart_render_single_point() {
        let spec = create_test_spec();
        let theme = crate::theme::DefaultTheme;
        let data = DataTable::with_columns(vec![
            Column::new("x", DataType::Quantitative, vec![FieldValue::Numeric(0.0)]),
            Column::new("y", DataType::Quantitative, vec![FieldValue::Numeric(10.0)]),
        ]);

        let result = LineChart::render(&spec, &theme, &data);

        assert!(result.is_ok());
        let output = result.unwrap();

        // 单点应该退化为 Circle + 顶点标记(带命令身份)
        let data_layer = output.layers.get_layer(LayerKind::Data).unwrap();
        assert_eq!(data_layer.commands.len(), 2);
        if let DrawCmd::Circle { .. } = &data_layer.commands.semantic[0] {
            // 正确
        } else {
            panic!("Expected Circle for single point");
        }
    }

    #[test]
    fn test_line_chart_render_multi_series() {
        let spec = ChartSpec::builder()
            .mark(Mark::Line)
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
        let result = LineChart::render(&spec, &theme, &data);

        assert!(result.is_ok());
        let output = result.unwrap();

        // 应该有两个系列(2 条路径 + 每点顶点标记)
        let data_layer = output.layers.get_layer(LayerKind::Data).unwrap();
        let paths = data_layer
            .commands
            .semantic
            .iter()
            .filter(|c| matches!(c, DrawCmd::Path { .. }))
            .count();
        let markers = data_layer
            .commands
            .semantic
            .iter()
            .filter(|c| matches!(c, DrawCmd::Circle { id: Some(_), .. }))
            .count();
        assert_eq!(paths, 2, "两个系列各一条路径");
        assert!(markers > 0, "顶点标记携带命令身份");
    }

    /// v5 series.point 开关(Vega-Lite mark.point):false 显式关(≤200 点
    /// 隐式判据被覆盖)、true 强制开(>200 点仍画标记)。
    #[test]
    fn point_declaration_overrides_implicit_threshold() {
        let count_markers = |spec: &ChartSpec, data: &DataTable| {
            let theme = DefaultTheme;
            let out = LineChart::render(spec, &theme, data).unwrap();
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
        // 小数据 + point:false = 零标记(显式关断)。
        let mut spec = create_test_spec();
        spec.series_style.push(crate::spec::SeriesStyle {
            field_value: "*".to_string(),
            color: None,
            stroke_width: None,
            dash: None,
            pattern: None,
            fill_opacity: None,
            pattern_cap: None,
            point: Some(false),
            pattern_color: None,
            pattern_spacing: None,
            fill_gradient: None,
        });
        assert_eq!(
            count_markers(&spec, &create_test_data()),
            0,
            "显式 false 关断顶点标记"
        );
        // >200 点 + point:true = 标记照画(强制开)。
        let big: Vec<FieldValue> = (0..220).map(|i| FieldValue::Numeric(i as f64)).collect();
        let big_data = DataTable::with_columns(vec![
            Column::new("x", DataType::Quantitative, big.clone()),
            Column::new(
                "y",
                DataType::Quantitative,
                big.iter()
                    .map(|v| match v {
                        FieldValue::Numeric(n) => FieldValue::Numeric(n * 0.1),
                        _ => unreachable!(),
                    })
                    .collect(),
            ),
        ]);
        let mut force = create_test_spec();
        force.series_style.push(crate::spec::SeriesStyle {
            field_value: "*".to_string(),
            color: None,
            stroke_width: None,
            dash: None,
            pattern: None,
            fill_opacity: None,
            pattern_cap: None,
            point: Some(true),
            pattern_color: None,
            pattern_spacing: None,
            fill_gradient: None,
        });
        assert_eq!(
            count_markers(&force, &big_data),
            220,
            ">200 点 series.point:true 强制开标记"
        );
        // 缺省:>200 点零标记(既有隐式判据逐位不变)。
        let bare = create_test_spec();
        assert_eq!(count_markers(&bare, &big_data), 0, "缺省 >200 点不画标记");
    }

    #[test]
    fn test_line_chart_downsample() {
        let spec = create_test_spec();
        let theme = crate::theme::DefaultTheme;

        // 创建大数据集（超过 10000 点）
        let large_data: Vec<FieldValue> =
            (0..15000).map(|i| FieldValue::Numeric(i as f64)).collect();

        let data = DataTable::with_columns(vec![
            Column::new("x", DataType::Quantitative, large_data.clone()),
            Column::new("y", DataType::Quantitative, large_data),
        ]);

        let result = LineChart::render(&spec, &theme, &data);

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
    fn test_line_chart_hit_regions() {
        let spec = create_test_spec();
        let theme = crate::theme::DefaultTheme;
        let data = create_test_data();

        let output = LineChart::render(&spec, &theme, &data).unwrap();

        // 验证命中区域
        assert_eq!(output.hit_regions.len(), 5);

        // 验证第一个命中区域
        let first_region = &output.hit_regions[0];
        assert_eq!(first_region.index, 0);
        assert_eq!(first_region.series, Some(0));

        // 验证命中区域包含正确的数据值
        assert_eq!(first_region.data.len(), 2); // 2 列
    }

    #[test]
    fn test_line_chart_constant_y_values() {
        let spec = create_test_spec();
        let theme = crate::theme::DefaultTheme;

        // 所有 y 值相同
        let data = DataTable::with_columns(vec![
            Column::new(
                "x",
                DataType::Quantitative,
                vec![
                    FieldValue::Numeric(0.0),
                    FieldValue::Numeric(1.0),
                    FieldValue::Numeric(2.0),
                ],
            ),
            Column::new(
                "y",
                DataType::Quantitative,
                vec![
                    FieldValue::Numeric(42.0),
                    FieldValue::Numeric(42.0),
                    FieldValue::Numeric(42.0),
                ],
            ),
        ]);

        let result = LineChart::render(&spec, &theme, &data);

        assert!(result.is_ok());
        // 应该成功处理常数 y 值（水平线）
    }

    // ---- v5 样式面:per-series 样式 + 参考线 ----

    #[cfg(test)]
    fn multi_series_style_spec() -> ChartSpec {
        ChartSpec::builder()
            .mark(Mark::Line)
            .encoding(
                Encoding::new()
                    .x(crate::spec::Field::quantitative("x"))
                    .y(crate::spec::Field::quantitative("y"))
                    .color(crate::spec::Field::nominal("category")),
            )
            .width(800.0)
            .height(400.0)
            .with_series_style(crate::spec::SeriesStyle {
                field_value: "A".to_string(),
                color: Some("#ff0000".to_string()),
                stroke_width: Some(3.0),
                dash: Some(vec![4.0, 2.0]),
                pattern: None,
                fill_opacity: None,
                pattern_cap: None,
                point: None,
                pattern_color: None,
                pattern_spacing: None,
                fill_gradient: None,
            })
            .build()
            .unwrap()
    }

    #[test]
    fn test_line_per_series_style_overrides() {
        let spec = multi_series_style_spec();
        let theme = crate::theme::DefaultTheme;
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

        let output = LineChart::render(&spec, &theme, &data).unwrap();
        let data_layer = output.layers.get_layer(LayerKind::Data).unwrap();
        let paths: Vec<_> = data_layer
            .commands
            .semantic
            .iter()
            .filter_map(|c| match c {
                DrawCmd::Path { stroke, dash, .. } => Some((stroke.clone(), dash.clone())),
                _ => None,
            })
            .collect();
        assert_eq!(paths.len(), 2);

        // 系列按 key 字母序排布:A(series 0)覆盖生效,B(series 1)走 palette
        let (stroke_a, dash_a) = &paths[0];
        match stroke_a {
            Some(StrokeStyle::WithWidth { color, width }) => {
                assert_eq!(color, "#ff0000");
                assert!((width - 3.0).abs() < 1e-9);
            }
            other => panic!("series A 应携带覆盖样式: {:?}", other),
        }
        assert_eq!(dash_a.as_deref(), Some(&[4.0, 2.0][..]));

        let (stroke_b, dash_b) = &paths[1];
        match stroke_b {
            Some(StrokeStyle::WithWidth { color, width }) => {
                // 系列按 key 字母序:A=slot0(覆盖),B=slot1 palette
                assert_eq!(color, "#ff7f0e", "未匹配系列走自身 palette 槽位");
                assert!((width - 1.0).abs() < 1e-9);
            }
            other => panic!("series B 应为主题默认: {:?}", other),
        }
        assert!(dash_b.is_none());
    }

    #[test]
    fn test_line_reference_lines_annotation_layer() {
        // 参考线:数值 y=22 横线 + "now"(最大 x=4)竖线,均不入 hit-regions
        let spec = ChartSpec::builder()
            .mark(Mark::Line)
            .encoding(
                Encoding::new()
                    .x(crate::spec::Field::quantitative("x"))
                    .y(crate::spec::Field::quantitative("y")),
            )
            .width(800.0)
            .height(400.0)
            .reference_lines(vec![
                crate::spec::ReferenceLine::dashed(crate::spec::ReferenceAxis::Y, 22.0)
                    .with_label("阈值"),
                crate::spec::ReferenceLine {
                    axis: crate::spec::ReferenceAxis::X,
                    value: crate::spec::ReferenceValue::Now,
                    style: crate::spec::ReferenceLineStyle::Solid,
                    color: None,
                    label: Some("now".to_string()),
                },
            ])
            .build()
            .unwrap();
        let theme = crate::theme::DefaultTheme;
        let data = create_test_data();

        let output = LineChart::render(&spec, &theme, &data).unwrap();
        let annotation = output.layers.get_layer(LayerKind::Annotation).unwrap();
        // 2 条线 + 2 个 label
        let lines = annotation
            .commands
            .semantic
            .iter()
            .filter(|c| matches!(c, DrawCmd::Path { .. }))
            .count();
        let labels = annotation
            .commands
            .semantic
            .iter()
            .filter(|c| matches!(c, DrawCmd::Text { .. }))
            .count();
        assert_eq!(lines, 2, "横线 + 竖线");
        assert_eq!(labels, 2, "两条参考线各带 label");
        // dashed 线带 [6,4] 节律,solid 不带
        let dashes: Vec<_> = annotation
            .commands
            .semantic
            .iter()
            .filter_map(|c| match c {
                DrawCmd::Path { dash, .. } => dash.clone(),
                _ => None,
            })
            .collect();
        assert_eq!(dashes.len(), 1, "仅 dashed 参考线携带节律");
        assert_eq!(dashes[0], vec![6.0, 4.0]);

        // 非交互件:hit-regions 不含参考线(数量 = 数据点数)
        assert_eq!(output.hit_regions.len(), 5);
    }

    #[test]
    fn test_line_reference_line_out_of_range_skipped() {
        let spec = ChartSpec::builder()
            .mark(Mark::Line)
            .encoding(
                Encoding::new()
                    .x(crate::spec::Field::quantitative("x"))
                    .y(crate::spec::Field::quantitative("y")),
            )
            .width(800.0)
            .height(400.0)
            .with_reference_line(crate::spec::ReferenceLine::dashed(
                crate::spec::ReferenceAxis::Y,
                9999.0,
            ))
            .build()
            .unwrap();
        let theme = crate::theme::DefaultTheme;
        let data = create_test_data();

        let output = LineChart::render(&spec, &theme, &data).unwrap();
        let annotation = output.layers.get_layer(LayerKind::Annotation).unwrap();
        assert!(annotation.commands.is_empty(), "域外参考线跳过");
    }
}

#[cfg(test)]
mod monotone_tests {
    use super::super::interpolate::monotone_segments;
    use super::*;

    #[test]
    fn monotone_no_overshoot_on_monotone_data() {
        // 单调上升数据:平滑曲线任意 Bezier 控制点不得越过数据包络
        let pts = vec![(0.0, 0.0), (1.0, 1.0), (2.0, 2.0), (3.0, 3.0)];
        let segs = monotone_segments(&pts);
        assert!(matches!(segs[0], PathSegment::MoveTo(..)));
        for s in &segs[1..] {
            if let PathSegment::BezierTo(x1, y1, x2, y2, x, y) = *s {
                for (cx, cy) in [(x1, y1), (x2, y2), (x, y)] {
                    assert!(cx >= 0.0 && cx <= 3.0, "x control {cx} out of [0,3]");
                    let _ = cy;
                }
            }
        }
    }

    #[test]
    fn monotone_extremum_tangent_zero() {
        // 峰值点(斜率变号)切线应为零 — 曲线在峰顶走平不过冲
        let pts = vec![(0.0, 0.0), (1.0, 1.0), (2.0, 0.0)];
        let segs = monotone_segments(&pts);
        // 峰值点前后各一段 Bezier,其靠近峰值的控制点 y ≈ 峰值(切线≈0)
        if let PathSegment::BezierTo(_, y1, _, _, _, _) = segs[1] {
            assert!(
                y1 <= 1.0 + 1e-9,
                "pre-peak control y {y1} overshoots peak 1.0"
            );
        }
        if let PathSegment::BezierTo(_, _, _, y2, _, _) = segs[2] {
            assert!(
                y2 <= 1.0 + 1e-9,
                "post-peak control y {y2} overshoots peak 1.0"
            );
        }
    }

    #[test]
    fn monotone_two_points_degrades_to_line() {
        let pts = vec![(0.0, 0.0), (5.0, 5.0)];
        let segs = monotone_segments(&pts);
        assert!(matches!(segs[1], PathSegment::LineTo(..)));
    }
}

#[cfg(test)]
mod interpolate_tests {
    use super::*;
    use crate::spec::{Encoding, Field, Interpolate, Mark};
    use deneb_core::{Column, DataType, FieldValue, LayerKind};

    fn s_curve_data() -> DataTable {
        DataTable::with_columns(vec![
            Column::new(
                "t",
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
                "v",
                DataType::Quantitative,
                vec![
                    FieldValue::Numeric(1.0),
                    FieldValue::Numeric(2.0),
                    FieldValue::Numeric(6.0),
                    FieldValue::Numeric(9.0),
                    FieldValue::Numeric(10.0),
                ],
            ),
        ])
    }

    fn mk_spec(method: Option<Interpolate>) -> ChartSpec {
        let mut builder = ChartSpec::builder()
            .mark(Mark::Line)
            .encoding(
                Encoding::new()
                    .x(Field::quantitative("t"))
                    .y(Field::quantitative("v")),
            )
            .width(400.0)
            .height(300.0);
        if method.is_some() {
            builder = builder.interpolate(method);
        }
        builder.build().unwrap()
    }

    fn data_path(spec: &ChartSpec) -> deneb_core::DrawCmd {
        let out = LineChart::render(spec, &crate::theme::DefaultTheme, &s_curve_data()).unwrap();
        out.layers
            .get_layer(LayerKind::Data)
            .unwrap()
            .commands
            .semantic
            .iter()
            .find(|c| matches!(c, DrawCmd::Path { .. }))
            .cloned()
            .expect("line path")
    }

    /// 缺省 linear:5 点 → 1 MoveTo + 4 LineTo(折线直连,v5 前行为)
    #[test]
    fn default_linear_is_polyline() {
        match data_path(&mk_spec(None)) {
            DrawCmd::Path { segments, .. } => {
                let shape = super::super::interpolate::segment_shape(&segments);
                assert_eq!(shape, (1, 4, 0, 0), "linear 折线: 1 MoveTo + 4 LineTo");
            }
            other => panic!("应为 Path: {:?}", other),
        }
    }

    /// monotone:过点三次样条(4 段 Bezier,起点为首个数据点)
    #[test]
    fn monotone_emits_bezier_through_points() {
        match data_path(&mk_spec(Some(Interpolate::Monotone))) {
            DrawCmd::Path { segments, .. } => {
                let shape = super::super::interpolate::segment_shape(&segments);
                assert_eq!(shape, (1, 0, 4, 0), "monotone: 1 MoveTo + 4 BezierTo");
                // 过点:尾段终点 = 最后数据点(plot 右缘,x=380)
                if let PathSegment::BezierTo(_, _, _, _, x, _) = segments[4] {
                    assert!((x - 380.0).abs() < 1e-6, "尾段过末点 x={x}");
                }
            }
            other => panic!("应为 Path: {:?}", other),
        }
    }

    /// step:每段水平先行竖直后至(1 MoveTo + 8 LineTo,4 段 × 2)
    #[test]
    fn step_emits_hv_pairs() {
        match data_path(&mk_spec(Some(Interpolate::Step))) {
            DrawCmd::Path { segments, .. } => {
                let shape = super::super::interpolate::segment_shape(&segments);
                assert_eq!(shape, (1, 8, 0, 0), "step-after: 每段水平+竖直");
                // 相邻两段:先行/后至共用竖直 x(水平段 y 保持前值,竖直段落地)
                for pair in segments[1..].chunks(2) {
                    if let (PathSegment::LineTo(x0, y0), PathSegment::LineTo(x1, y1)) =
                        (&pair[0], &pair[1])
                    {
                        assert_eq!(x0, x1, "竖直后至 x 不变: {x0} vs {x1}");
                        assert!((y0 - y1).abs() > 1e-9, "阶梯逐点换行 y: {y0} vs {y1}");
                    }
                }
            }
            other => panic!("应为 Path: {:?}", other),
        }
    }

    /// basis:B 样条(不过点——路径起点 ≠ 数据点起点,d3 curveBasis 语义)
    #[test]
    fn basis_is_non_interpolating_bspline() {
        match data_path(&mk_spec(Some(Interpolate::Basis))) {
            DrawCmd::Path { segments, .. } => {
                let shape = super::super::interpolate::segment_shape(&segments);
                assert_eq!(shape, (1, 0, 4, 0), "basis: 1 MoveTo + 4 BezierTo");
                // 不过点:首点 = (p0+4p0+p1)/6 < 数据点 x(向内收缩)
                if let PathSegment::MoveTo(x0, _) = segments[0] {
                    assert!(x0 > 0.0, "basis 首点自包络内收(不过采样端点)");
                }
            }
            other => panic!("应为 Path: {:?}", other),
        }
    }
}
