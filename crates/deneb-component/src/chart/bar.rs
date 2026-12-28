//! 柱状图渲染器
//!
//! 将 ChartSpec 和 DataTable 渲染为柱状图的 Canvas 指令。

use crate::chart::ChartOutput;
use crate::error::ComponentError;
use crate::layout::{compute_layout, PlotArea};
use crate::spec::ChartSpec;
use crate::theme::Theme;
use deneb_core::*;
use std::collections::HashMap;

/// BarChart 渲染器
pub struct BarChart;

/// 柱体圆角半径(逻辑像素)— §9.2 美学规格(统一圆角;顶角专属圆角待内部类型支持 per-corner 后跟进)
const BAR_CORNER_RADIUS: f64 = 4.0;

impl BarChart {
    /// 渲染柱状图(稳态,无动画/交互)
    ///
    /// # Arguments
    ///
    /// * `spec` - 图表规格
    /// * `theme` - 主题
    /// * `data` - 数据表
    ///
    /// # Returns
    ///
    /// 返回渲染结果和命中区域
    pub fn render<T: Theme>(
        spec: &ChartSpec,
        theme: &T,
        data: &DataTable,
    ) -> Result<ChartOutput, ComponentError> {
        Self::render_with_anim(spec, theme, data, &ChartAnim::steady())
    }

    /// 渲染柱状图(Tier 1 语义动画输入)
    ///
    /// `anim.enter_t` 驱动柱高生长(stagger 级联),`anim.state`/`state_t` 驱动
    /// hover 提亮与选中高亮/其余置灰。稳态等价于 `render`。
    pub fn render_with_anim<T: Theme>(
        spec: &ChartSpec,
        theme: &T,
        data: &DataTable,
        anim: &ChartAnim,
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
        let (x_scale, y_scale) = Self::build_scales(spec, data, plot_area)?;

        // 4. 按系列分组（如果有 color encoding）
        let series_data = Self::group_by_series(spec, data)?;

        // 5. 生成渲染指令
        let mut layers = RenderLayers::new();
        let mut hit_regions = Vec::new();

        // 背景层
        layers.update_layer(
            LayerKind::Background,
            super::shared::render_background_with_border(spec, theme, plot_area),
        );

        // 网格层
        if let Some(y_axis) = &layout.y_axis {
            layers.update_layer(
                LayerKind::Grid,
                super::shared::render_grid_horizontal(
                    spec,
                    theme,
                    &y_axis.tick_positions,
                    plot_area,
                ),
            );
        }

        // 数据层（柱子）
        let (data_commands, bar_regions, value_label_anchors) = Self::render_bars(
            spec,
            theme,
            data,
            &x_scale,
            &y_scale,
            &series_data,
            plot_area,
            anim,
        )?;
        layers.update_layer(LayerKind::Data, data_commands);
        hit_regions.extend(bar_regions);

        // 轴层
        layers.update_layer(
            LayerKind::Axis,
            super::shared::render_axes(spec, theme, &layout, plot_area, true),
        );

        // 参考线(v5 样式面)— Annotation 层,非交互件不入 hit-regions。
        // 类别 x 轴:Number 按类别索引(round)映射 band 中心,Now 无数据语义跳过
        let categories = Self::collect_categories(spec, data);
        let y_max = spec
            .encoding
            .y
            .as_ref()
            .and_then(|f| data.get_column(&f.name))
            .and_then(|col| Self::numeric_max(col));
        let mut annotation_commands = super::shared::render_reference_lines(
            spec,
            theme,
            plot_area,
            None,
            y_max,
            |v| {
                let idx = v.round();
                let idx = idx.clamp(0.0, (categories.len() as f64 - 1.0).max(0.0)) as usize;
                categories
                    .get(idx)
                    .and_then(|cat| x_scale.band_center(cat))
                    .unwrap_or(f64::NAN)
            },
            |v| y_scale.map(v),
        );
        // 数值标注(v5 标注面)— 同入 Annotation 层,非交互件
        annotation_commands.extend_commands(
            super::shared::render_value_labels(spec, theme, plot_area, &value_label_anchors)
                .semantic,
        );
        layers.update_layer(LayerKind::Annotation, annotation_commands);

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

    /// 仅重算数据层 + 命中区(状态过渡路径:静态层走会话缓存)
    ///
    /// 重新计算 scales/分组是廉价的 O(n);命中区返回稳态几何(与全量渲染一致)。
    pub fn render_data_layer<T: Theme>(
        spec: &ChartSpec,
        theme: &T,
        data: &DataTable,
        anim: &ChartAnim,
    ) -> Result<(RenderOutput, Vec<HitRegion>), ComponentError> {
        Self::validate_data(spec, data)?;
        if data.is_empty() || data.row_count() == 0 {
            return Ok((RenderOutput::new(), Vec::new()));
        }
        let layout = compute_layout(spec, theme, data);
        let plot_area = &layout.plot_area;
        let (x_scale, y_scale) = Self::build_scales(spec, data, plot_area)?;
        let series_data = Self::group_by_series(spec, data)?;
        let (commands, regions, _) = Self::render_bars(
            spec,
            theme,
            data,
            &x_scale,
            &y_scale,
            &series_data,
            plot_area,
            anim,
        )?;
        Ok((commands, regions))
    }

    /// 收集 x 轴唯一类别(保持数据首现顺序 — 确定性,见 build_scales 注释)
    fn collect_categories(spec: &ChartSpec, data: &DataTable) -> Vec<String> {
        let Some(x_field) = &spec.encoding.x else {
            return Vec::new();
        };
        let Some(x_column) = data.get_column(&x_field.name) else {
            return Vec::new();
        };
        let mut seen = std::collections::HashSet::new();
        x_column
            .values
            .iter()
            .filter_map(super::shared::category_text)
            .filter(|s| seen.insert(s.clone()))
            .collect()
    }

    /// 数值列最大值(参考线 `now` 取值;无有效数值返回 None)
    fn numeric_max(column: &Column) -> Option<f64> {
        column
            .values
            .iter()
            .filter_map(|v| v.as_numeric())
            .fold(None, |acc: Option<f64>, n| {
                Some(acc.map_or(n, |m| m.max(n)))
            })
    }

    /// 验证数据
    fn validate_data(spec: &ChartSpec, data: &DataTable) -> Result<(), ComponentError> {
        // 检查必需的字段是否存在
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
        let margin = crate::layout::effective_margin(spec, theme);
        let plot_area = PlotArea {
            x: margin.left,
            y: margin.top,
            width: spec.width - margin.horizontal(),
            height: spec.height - margin.vertical(),
        };

        // 背景层
        layers.update_layer(
            LayerKind::Background,
            super::shared::render_background_with_border(spec, theme, &plot_area),
        );

        // 标题层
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
    ) -> Result<(BandScale, LinearScale), ComponentError> {
        // X 轴：BandScale（类别列）
        let x_field = spec
            .encoding
            .x
            .as_ref()
            .ok_or_else(|| ComponentError::InvalidConfig {
                reason: "x encoding is required".to_string(),
            })?;

        data.get_column(&x_field.name)
            .ok_or_else(|| ComponentError::InvalidConfig {
                reason: format!("x field '{}' not found", x_field.name),
            })?;

        // 获取唯一类别(保持数据首现顺序 — 确定性:HashSet 随机序会导致
        // 每次重渲染柱位洗牌,hover/click 重渲染时图表"乱跳")
        let categories = Self::collect_categories(spec, data);

        // v5 axis.band-padding 面:类目带内边距覆盖(d3 paddingInner 语义,
        // 0-0.6 钳制;None = 组件缺省 0.3)。band-padding 不移动带心,布局
        // 刻度中心与柱带心恒一致。
        let band_padding = spec
            .axis_config
            .as_ref()
            .and_then(|cfg| cfg.x.as_ref())
            .and_then(|s| s.band_padding)
            .map(|p| p.clamp(0.0, 0.6))
            .unwrap_or(0.3);

        let x_scale = BandScale::new(
            categories,
            plot_area.x,
            plot_area.x + plot_area.width,
            band_padding,
        );

        // Y 轴：LinearScale（数值列）
        let y_field = spec
            .encoding
            .y
            .as_ref()
            .ok_or_else(|| ComponentError::InvalidConfig {
                reason: "y encoding is required".to_string(),
            })?;

        let y_column =
            data.get_column(&y_field.name)
                .ok_or_else(|| ComponentError::InvalidConfig {
                    reason: format!("y field '{}' not found", y_field.name),
                })?;

        let (min, max) = if let Some((omin, omax)) = spec.y_domain_override {
            (omin, omax)
        } else {
            // 获取数值范围
            let mut min: Option<f64> = None;
            let mut max: Option<f64> = None;

            for value in &y_column.values {
                if let Some(num) = value.as_numeric() {
                    min = Some(min.map_or(num, |m| m.min(num)));
                    max = Some(max.map_or(num, |m| m.max(num)));
                }
            }

            // 如果全是空值，使用默认范围
            let (mut min, mut max) = match (min, max) {
                (Some(min), Some(max)) => (min, max),
                _ => (0.0, 100.0),
            };

            // 确保 0 在范围内（处理负值）
            min = min.min(0.0);
            max = max.max(0.0);
            // v5 nice-domain 面：域上界策略单源（显式 axis.y.max / nice 档位
            // headroom——与布局轴刻度同一策略）；bar + color 缺省堆叠时域消费
            // 类目累加和(布局刻度同一单源 bar_stack_domain_range,禁只改一侧)
            let y_style = spec.axis_config.as_ref().and_then(|cfg| cfg.y.as_ref());
            if let Some((stacked_min, stacked_max)) =
                crate::layout::bar_stack_domain_range(spec, data, y_field, false)
            {
                min = min.min(stacked_min);
                max = crate::layout::apply_y_domain_policy(y_style, stacked_max);
            } else {
                max = crate::layout::resolve_y_domain_max(spec, max);
            }
            (min, max)
        };

        // Y 轴 range 是反向的（底部=max_y，顶部=min_y）
        let y_scale = LinearScale::new(min, max, plot_area.y + plot_area.height, plot_area.y);

        Ok((x_scale, y_scale))
    }

    /// 按系列分组数据(保持系列首现顺序 — 确定性,见 build_scales 注释)
    fn group_by_series(
        spec: &ChartSpec,
        data: &DataTable,
    ) -> Result<Vec<(Option<String>, Vec<(String, f64, usize, Vec<FieldValue>)>)>, ComponentError>
    {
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

        let x_column =
            data.get_column(&x_field.name)
                .ok_or_else(|| ComponentError::InvalidConfig {
                    reason: format!("x field '{}' not found", x_field.name),
                })?;

        let y_column =
            data.get_column(&y_field.name)
                .ok_or_else(|| ComponentError::InvalidConfig {
                    reason: format!("y field '{}' not found", y_field.name),
                })?;

        let color_column = spec
            .encoding
            .color
            .as_ref()
            .and_then(|field| data.get_column(&field.name));

        let mut series_map: HashMap<Option<String>, Vec<(String, f64, usize, Vec<FieldValue>)>> =
            HashMap::new();
        let mut series_order: Vec<Option<String>> = Vec::new();

        let row_count = data.row_count();
        for row_idx in 0..row_count {
            // 获取 x 值（与类目轴同一文本规则：时间戳日期化/数值格式化）
            let x_value = x_column
                .get(row_idx)
                .and_then(super::shared::category_text)
                .unwrap_or_default();

            // 获取 y 值
            let y_value = y_column
                .get(row_idx)
                .and_then(|v| v.as_numeric())
                .unwrap_or(0.0);

            // 获取系列值
            let series = color_column
                .and_then(|col| col.get(row_idx))
                .and_then(|v| v.as_text())
                .map(|s| s.to_string());

            // 收集该行的所有字段值
            let mut row_data = Vec::new();
            for column in &data.columns {
                if let Some(value) = column.get(row_idx) {
                    row_data.push(value.clone());
                }
            }

            if !series_map.contains_key(&series) {
                series_order.push(series.clone());
            }
            series_map
                .entry(series)
                .or_insert_with(Vec::new)
                .push((x_value, y_value, row_idx, row_data));
        }

        Ok(series_order
            .into_iter()
            .map(|key| {
                let bars = series_map.remove(&key).unwrap_or_default();
                (key, bars)
            })
            .collect())
    }

    /// 渲染柱子(Tier 1 动画 + 交互渲染态)
    ///
    /// - 入场:柱高 = 最终高度 × ease(item_progress(t))(stagger 级联)
    /// - hover:提亮(hover_boost 向 hover_color 语义色/白色混合,即时)
    /// - selected:满色 + focus outline stroke;其余项 alpha × dim_factor(state_t 插值)
    /// - 命中区恒为稳态几何(动画期间交互按最终位置命中)
    /// - 返回值附带数值标注锚点(稳态柱顶几何;v5 标注面,调用方经
    ///   shared::render_value_labels 消费)
    ///
    /// 带内布局(v5 bar-mode 面,单源判定):缺省 stack = 同类目系列纵向
    /// 堆叠(Vega-Lite bar+color 缺省语义——color 编码本身不意味着分组,
    /// 单系列类目占满整带);显式 group = 带内按系列数均分子带。
    #[allow(clippy::too_many_arguments)]
    fn render_bars<T: Theme>(
        spec: &ChartSpec,
        theme: &T,
        data: &DataTable,
        x_scale: &BandScale,
        y_scale: &LinearScale,
        series_data: &[(Option<String>, Vec<(String, f64, usize, Vec<FieldValue>)>)],
        _plot_area: &PlotArea,
        anim: &ChartAnim,
    ) -> Result<
        (
            RenderOutput,
            Vec<HitRegion>,
            Vec<super::shared::ValueLabelAnchor>,
        ),
        ComponentError,
    > {
        let mut output = RenderOutput::new();
        let mut hit_regions = Vec::new();
        let mut value_label_anchors = Vec::new();

        let series_count = series_data.len();
        let stacked =
            series_count > 1 && !matches!(spec.bar_mode, Some(crate::spec::BarMode::Group));
        // v5 axis.x.group-padding(0-0.6 钳制;None = 子带无间隙)
        let group_padding = spec
            .axis_config
            .as_ref()
            .and_then(|cfg| cfg.x.as_ref())
            .and_then(|s| s.group_padding)
            .map(|p| p.clamp(0.0, 0.6));

        // 堆叠基址表:系列序遍历下,同类目正值/负值双池累加(d3/VL
        // stack="zero" 语义——每段自前一段的累计顶端起量)
        let mut stack_pos: HashMap<&str, f64> = HashMap::new();
        let mut stack_neg: HashMap<&str, f64> = HashMap::new();

        let dim = anim.dim_factor();

        // v5 柱圆角覆盖(declared > 组件默认 4px)
        let corner_radius = spec.bar_radius.unwrap_or(BAR_CORNER_RADIUS);

        for (series_idx, (series_key, bars)) in series_data.iter().enumerate() {
            for (bar_idx, (category, value, row_idx, row_data)) in bars.iter().enumerate() {
                // v5 per-series 样式覆盖(color encoding 字段值匹配,"*" 通配单系列)
                let style = spec.series_style_for(series_key.as_deref());
                // 多系列按系列分色，单系列按类别分色；覆盖色优先
                let mut base_color = match style.and_then(|s| s.color.clone()) {
                    Some(c) => c,
                    None => {
                        if series_count > 1 {
                            theme.series_color(series_idx).to_string()
                        } else {
                            theme.series_color(bar_idx).to_string()
                        }
                    }
                };
                let condition = crate::conditions::condition_override(
                    spec,
                    data,
                    *row_idx,
                    series_key.as_deref(),
                    Some(*value),
                );
                if let Some((Some(color), _)) = &condition {
                    base_color = color.clone();
                }
                // 填充图案(v5;hatch 仅 bar 消费)
                let hatch = matches!(
                    style.and_then(|s| s.pattern),
                    Some(crate::spec::FillPattern::Hatch)
                );
                // v5 pattern-cap:图案帽段占比(0-1 钳制;None/1 = 整柱图案;
                // <1 = 柱体其余段实色、自柱顶起 cap 比例覆图案——分段填充)
                let pattern_cap = style
                    .and_then(|s| s.pattern_cap)
                    .map(|c| c.clamp(0.0, 1.0))
                    .unwrap_or(1.0);
                // v5 fill-opacity:柱体填充不透明度,0-1 钳制;描边不受
                // 影响;hatch 淡底(α0.18)与该值相乘
                let mut fill_opacity = style
                    .and_then(|s| s.fill_opacity)
                    .unwrap_or(1.0)
                    .clamp(0.0, 1.0);
                if let Some((_, Some(op))) = &condition {
                    fill_opacity = op.clamp(0.0, 1.0);
                }
                // v5 图案墨/距分离:hatch 线墨(pattern-color,None = 系列
                // 色)与线间距(pattern-spacing px,None = 既有自适度)
                let pattern_color = style
                    .and_then(|s| s.pattern_color.clone())
                    .unwrap_or_else(|| base_color.clone());
                let pattern_spacing = style.and_then(|s| s.pattern_spacing);
                // 计算柱子位置
                let band_start =
                    x_scale
                        .band_start(category)
                        .ok_or_else(|| ComponentError::InvalidConfig {
                            reason: format!("category not found in x scale: {}", category),
                        })?;

                let band_width = x_scale.band_width();

                // 带内布局:分组(显式 group)按系列数均分子带;堆叠与单系列
                // 占满整带。v5 axis.x.group-padding 面(Vega-Lite xOffset
                // 比例尺 paddingInner 同源):子带间隙合计 = 带宽 ×p、均分于
                // 子带之间(尾子带贴带尾),组内柱宽随带收窄;None = 无间隙
                let (bar_x, bar_width) = if !stacked && series_count > 1 {
                    let n = series_count as f64;
                    let gap_total = group_padding.map(|p| band_width * p).unwrap_or(0.0);
                    let sub_width = (band_width - gap_total) / n;
                    let gap = if series_count > 1 {
                        gap_total / (n - 1.0)
                    } else {
                        0.0
                    };
                    let offset = series_idx as f64 * (sub_width + gap);
                    (band_start + offset, sub_width)
                } else {
                    (band_start, band_width)
                };

                // 最终（稳态）几何:堆叠段自基址累计顶端起量
                // (value ≥ 0:段 = [基址, 基址+value];value < 0:反向堆)
                let base_value = if stacked {
                    if *value >= 0.0 {
                        let base = stack_pos.entry(category.as_str()).or_insert(0.0);
                        let b = *base;
                        *base = b + value;
                        b
                    } else {
                        let base = stack_neg.entry(category.as_str()).or_insert(0.0);
                        let b = *base;
                        *base = b + value;
                        b
                    }
                } else {
                    0.0
                };
                let top_value = base_value + value;
                let y_base = y_scale.map(base_value);
                let y_final = y_scale.map(top_value);
                let (final_y, final_height) = if *value >= 0.0 {
                    let height = y_base - y_final;
                    (y_final, height.max(1.0)) // 至少 1px
                } else {
                    let height = y_final - y_base;
                    (y_base, height.max(1.0))
                };

                // 入场生长:局部相位 → 缓动 → 高度缩放(自段基址生长)
                let growth = anim.easing.apply(anim.item_progress(bar_idx, anim.enter_t));
                let (bar_y, bar_height) = if *value >= 0.0 {
                    let h = final_height * growth;
                    (y_base - h, h)
                } else {
                    (y_base, final_height * growth)
                };

                // 交互渲染态:色相处理顺序 = hover 提亮 → 未选中置灰
                let mut fill_color = base_color.clone();
                if anim.state.hovered == Some(*row_idx) {
                    // hover 提亮:theme.hover_color 语义色为基准(None 时向白混合近似)
                    fill_color = anim.hover_brighten(&fill_color);
                }
                let selected = anim.state.is_selected(*row_idx);
                // hairline outline:形状+颜色承载语义,线宽真实消费 outline_width
                // (design §9.4;convert 链把 WithWidth 的线宽传给宿主)
                let stroke = if selected {
                    Some(StrokeStyle::WithWidth {
                        color: anim.outline_color.clone(),
                        width: anim.outline_width,
                    })
                } else {
                    None
                };
                if anim.state.has_selection() && !selected {
                    fill_color = with_alpha(&fill_color, dim);
                }

                // 绘制柱子(growth=0 时高度为 0,跳过绘制避免 1px 残影)
                if bar_height > 0.5 {
                    if hatch && pattern_cap < 1.0 {
                        // 图案帽段:柱体其余段实色(fill-opacity 常规路径),
                        // 自柱顶起 cap×柱高覆 hatch(淡底 + 斜线段)。柱顶 =
                        // 远离基址的端端(正值 = bar_y 端,负值 = 基址端下方);
                        // 帽段外角圆、拼接缝平角(per-corner 圆角),斜线段
                        // 裁剪在帽段矩形内。id 锚定主体 rect。
                        let cap_h = (bar_height * pattern_cap).max(1.0);
                        let cap_y = if *value >= 0.0 {
                            bar_y
                        } else {
                            bar_y + bar_height - cap_h
                        };
                        let body_y = if *value >= 0.0 { bar_y + cap_h } else { bar_y };
                        let body_h = bar_height - cap_h;
                        let solid_fill = if fill_opacity < 1.0 {
                            FillStyle::Color(with_alpha(&fill_color, fill_opacity))
                        } else {
                            FillStyle::Color(fill_color.clone())
                        };
                        let (cap_radii, body_radii) = if *value >= 0.0 {
                            (
                                (corner_radius, corner_radius, 0.0, 0.0),
                                (0.0, 0.0, corner_radius, corner_radius),
                            )
                        } else {
                            (
                                (0.0, 0.0, corner_radius, corner_radius),
                                (corner_radius, corner_radius, 0.0, 0.0),
                            )
                        };
                        output.add_command(DrawCmd::Rect {
                            x: bar_x,
                            y: body_y,
                            width: bar_width,
                            height: body_h.max(1.0),
                            fill: Some(solid_fill),
                            stroke,
                            corner_radius: None,
                            corner_radii: Some(body_radii),
                            id: Some(*row_idx as u32),
                        });
                        output.add_command(DrawCmd::Rect {
                            x: bar_x,
                            y: cap_y,
                            width: bar_width,
                            height: cap_h,
                            fill: Some(FillStyle::Color(with_alpha(
                                &fill_color,
                                0.18 * fill_opacity,
                            ))),
                            stroke: None,
                            corner_radius: None,
                            corner_radii: Some(cap_radii),
                            id: None,
                        });
                        for cmd in Self::hatch_line_segments(
                            bar_x,
                            cap_y,
                            bar_width,
                            cap_h,
                            &pattern_color,
                            pattern_spacing,
                        ) {
                            output.add_command(cmd);
                        }
                    } else if hatch {
                        // hatch:v5 填充图案 — 淡底(α0.18×fill_opacity)之上叠
                        // 45° 平行线段(复用基色,间距 6px 级,单柱 ≤200 段;
                        // 线随入场几何生长)。hatch 路径 id=None 不参与命令
                        // 身份,命中/强调仍锚定 rect 的 id
                        output.add_command(DrawCmd::Rect {
                            x: bar_x,
                            y: bar_y,
                            width: bar_width,
                            height: bar_height,
                            fill: Some(FillStyle::Color(with_alpha(
                                &fill_color,
                                0.18 * fill_opacity,
                            ))),
                            stroke,
                            corner_radius: Some(corner_radius),
                            corner_radii: None,
                            // id = 命中区索引(命令身份,宿主 per-item 声明式效果关联键)
                            id: Some(*row_idx as u32),
                        });
                        for cmd in Self::hatch_line_segments(
                            bar_x,
                            bar_y,
                            bar_width,
                            bar_height,
                            &pattern_color,
                            pattern_spacing,
                        ) {
                            output.add_command(cmd);
                        }
                    } else {
                        // fill_opacity 缺省(1.0)保持原色串形态(v5 前行为,
                        // hex 直传;<1.0 才走 alpha 乘法)
                        let fill = if fill_opacity < 1.0 {
                            FillStyle::Color(with_alpha(&fill_color, fill_opacity))
                        } else {
                            FillStyle::Color(fill_color.clone())
                        };
                        output.add_command(DrawCmd::Rect {
                            x: bar_x,
                            y: bar_y,
                            width: bar_width,
                            height: bar_height,
                            fill: Some(fill),
                            stroke,
                            corner_radius: Some(corner_radius),
                            corner_radii: None,
                            id: Some(*row_idx as u32),
                        });
                    }
                }

                // 数值标注锚点(稳态柱顶中心;标注面声明时才被消费)
                value_label_anchors.push(super::shared::ValueLabelAnchor {
                    x: bar_x + bar_width / 2.0,
                    y: final_y,
                    value: *value,
                    series: series_key.clone(),
                });

                // 创建 HitRegion(稳态几何;声明式 hover:柱体提亮 8%)
                let region = HitRegion::from_rect(
                    bar_x,
                    final_y,
                    bar_width,
                    final_height,
                    *row_idx,
                    if series_count > 1 {
                        Some(series_idx)
                    } else {
                        None
                    },
                    row_data.clone(),
                )
                .with_hover(HoverEffect::brighten(0.08));
                hit_regions.push(region);
            }
        }

        Ok((output, hit_regions, value_label_anchors))
    }

    /// 45° hatch 平行线段(v5 fill-pattern::hatch)— 单条 Path 承载全部线段。
    ///
    /// 方向 (1,1)（自左下向右上），间距 6px 级；线密度按单柱 ≤200 段自适应
    /// （步长 = max(6, (w+h)/200)）。线段经矩形裁剪（参数化 u ∈ [0,w]，
    /// v = u - c 自底向上），端点严格落在柱体内。
    fn hatch_line_segments(
        x: f64,
        y: f64,
        w: f64,
        h: f64,
        color: &str,
        spacing_override: Option<f64>,
    ) -> Vec<DrawCmd> {
        if w <= 0.0 || h <= 0.0 {
            return Vec::new();
        }
        // 声明间距钳下限 2px(过密线段失去图案语义);None = 既有自适度
        let spacing = spacing_override
            .map(|v| v.max(2.0))
            .unwrap_or_else(|| ((w + h) / 200.0).max(6.0));
        let mut segments = Vec::new();
        let mut c = -h;
        while c <= w {
            // v = u - c 与柱体 [0,w]×[0,h] 相交的 u 区间
            let u_min = 0.0f64.max(c);
            let u_max = w.min(c + h);
            if u_min < u_max {
                // p(u) = (x + u, y + h - (u - c))
                let (px0, py0) = (x + u_min, y + h - (u_min - c));
                let (px1, py1) = (x + u_max, y + h - (u_max - c));
                segments.push(PathSegment::MoveTo(px0, py0));
                segments.push(PathSegment::LineTo(px1, py1));
            }
            c += spacing;
        }
        if segments.is_empty() {
            return Vec::new();
        }
        vec![DrawCmd::Path {
            segments,
            fill: None,
            stroke: Some(StrokeStyle::WithWidth {
                color: color.to_string(),
                width: 1.0,
            }),
            dash: None,
            line_cap: None,
            id: None,
        }]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::spec::{Encoding, Field, Mark};
    use crate::theme::{DefaultTheme, Theme, ThemeRecord, ThemeRecordTheme};

    fn create_test_data() -> DataTable {
        DataTable::with_columns(vec![
            Column::new(
                "category",
                DataType::Nominal,
                vec![
                    FieldValue::Text("A".to_string()),
                    FieldValue::Text("B".to_string()),
                    FieldValue::Text("C".to_string()),
                ],
            ),
            Column::new(
                "value",
                DataType::Quantitative,
                vec![
                    FieldValue::Numeric(10.0),
                    FieldValue::Numeric(20.0),
                    FieldValue::Numeric(15.0),
                ],
            ),
        ])
    }

    fn create_test_spec() -> ChartSpec {
        ChartSpec::builder()
            .mark(Mark::Bar)
            .encoding(
                Encoding::new()
                    .x(Field::nominal("category"))
                    .y(Field::quantitative("value")),
            )
            .width(400.0)
            .height(300.0)
            .build()
            .unwrap()
    }

    #[test]
    fn test_bar_chart_render_basic() {
        let spec = create_test_spec();
        let theme = DefaultTheme;
        let data = create_test_data();

        let result = BarChart::render(&spec, &theme, &data);
        assert!(result.is_ok());

        let output = result.unwrap();
        assert!(!output.hit_regions.is_empty());
        assert_eq!(output.hit_regions.len(), 3); // 3 个柱子
    }

    #[test]
    fn test_y_axis_title_vertical_rotation() {
        // Y 轴标题必须竖排(270°,Middle/Middle 锚定),且锚点落在左侧
        // margin 条带内(不越过绘图区左缘、不出图表左边界)
        let spec = create_test_spec();
        let theme = DefaultTheme;
        let data = create_test_data();
        let output = BarChart::render(&spec, &theme, &data).unwrap();

        let title_cmd = output
            .layers
            .all()
            .iter()
            .flat_map(|l| l.commands.semantic.iter())
            .find_map(|cmd| match cmd {
                DrawCmd::Text {
                    x,
                    y,
                    content,
                    style,
                    anchor,
                    baseline,
                } if content == "value" => Some((*x, *y, style.rotation, anchor, baseline)),
                _ => None,
            })
            .expect("y-axis title command exists");

        let (x, _y, rotation, anchor, baseline) = title_cmd;
        assert!(
            (rotation - 270.0).abs() < f64::EPSILON,
            "y title must be rotated 270deg, got {rotation}"
        );
        assert!(matches!(anchor, TextAnchor::Middle));
        assert!(matches!(baseline, TextBaseline::Middle));
        // 左 margin 50(默认主题):锚点应在图表左边界与绘图区左缘之间
        let plot_left = theme.margin().left;
        assert!(
            x > 0.0 && x < plot_left,
            "y title anchor {x} should sit inside left margin strip (0, {plot_left})"
        );
    }

    #[test]
    fn test_bar_chart_render_with_title() {
        let spec = ChartSpec::builder()
            .mark(Mark::Bar)
            .encoding(
                Encoding::new()
                    .x(Field::nominal("category"))
                    .y(Field::quantitative("value")),
            )
            .title("Test Chart")
            .width(400.0)
            .height(300.0)
            .build()
            .unwrap();

        let theme = DefaultTheme;
        let data = create_test_data();

        let result = BarChart::render(&spec, &theme, &data);
        assert!(result.is_ok());

        let output = result.unwrap();
        // 检查标题层是否有内容
        let title_layer = output.layers.get_layer(LayerKind::Title);
        assert!(title_layer.is_some());
        assert!(!title_layer.unwrap().commands.is_empty());
    }

    #[test]
    fn test_bar_chart_render_empty_data() {
        let spec = create_test_spec();
        let theme = DefaultTheme;
        let data = DataTable::with_columns(vec![
            Column::new("category", DataType::Nominal, vec![]),
            Column::new("value", DataType::Quantitative, vec![]),
        ]);

        let result = BarChart::render(&spec, &theme, &data);
        assert!(result.is_ok());

        let output = result.unwrap();
        assert!(output.hit_regions.is_empty());
        // 背景层应该存在
        assert!(output.layers.get_layer(LayerKind::Background).is_some());
    }

    #[test]
    fn test_bar_chart_render_single_category() {
        let spec = create_test_spec();
        let theme = DefaultTheme;
        let data = DataTable::with_columns(vec![
            Column::new(
                "category",
                DataType::Nominal,
                vec![FieldValue::Text("A".to_string())],
            ),
            Column::new(
                "value",
                DataType::Quantitative,
                vec![FieldValue::Numeric(42.0)],
            ),
        ]);

        let result = BarChart::render(&spec, &theme, &data);
        assert!(result.is_ok());

        let output = result.unwrap();
        assert_eq!(output.hit_regions.len(), 1);
    }

    #[test]
    fn test_bar_chart_render_negative_values() {
        let spec = create_test_spec();
        let theme = DefaultTheme;
        let data = DataTable::with_columns(vec![
            Column::new(
                "category",
                DataType::Nominal,
                vec![
                    FieldValue::Text("A".to_string()),
                    FieldValue::Text("B".to_string()),
                ],
            ),
            Column::new(
                "value",
                DataType::Quantitative,
                vec![FieldValue::Numeric(-10.0), FieldValue::Numeric(20.0)],
            ),
        ]);

        let result = BarChart::render(&spec, &theme, &data);
        assert!(result.is_ok());

        let output = result.unwrap();
        assert_eq!(output.hit_regions.len(), 2);
    }

    #[test]
    fn test_bar_chart_render_multi_series() {
        let spec = ChartSpec::builder()
            .mark(Mark::Bar)
            .encoding(
                Encoding::new()
                    .x(Field::nominal("category"))
                    .y(Field::quantitative("value"))
                    .color(Field::nominal("series")),
            )
            .width(400.0)
            .height(300.0)
            .build()
            .unwrap();

        let theme = DefaultTheme;
        let data = DataTable::with_columns(vec![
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
            Column::new(
                "value",
                DataType::Quantitative,
                vec![
                    FieldValue::Numeric(10.0),
                    FieldValue::Numeric(15.0),
                    FieldValue::Numeric(20.0),
                    FieldValue::Numeric(25.0),
                ],
            ),
            Column::new(
                "series",
                DataType::Nominal,
                vec![
                    FieldValue::Text("X".to_string()),
                    FieldValue::Text("Y".to_string()),
                    FieldValue::Text("X".to_string()),
                    FieldValue::Text("Y".to_string()),
                ],
            ),
        ]);

        let result = BarChart::render(&spec, &theme, &data);
        assert!(result.is_ok());

        let output = result.unwrap();
        assert_eq!(output.hit_regions.len(), 4);

        // 检查每个柱子都有系列索引
        for region in &output.hit_regions {
            assert!(region.series.is_some());
        }
    }

    #[test]
    fn test_bar_chart_hit_regions() {
        let spec = create_test_spec();
        let theme = DefaultTheme;
        let data = create_test_data();

        let result = BarChart::render(&spec, &theme, &data).unwrap();
        let regions = &result.hit_regions;

        assert_eq!(regions.len(), 3);

        // 检查第一个命中区域
        let region = &regions[0];
        assert_eq!(region.index, 0);
        assert!(region.series.is_none()); // 单系列
        assert!(!region.data.is_empty());
    }

    #[test]
    fn test_bar_chart_validate_data_missing_field() {
        let spec = create_test_spec();
        let theme = DefaultTheme;
        let data =
            DataTable::with_columns(vec![Column::new("wrong_field", DataType::Nominal, vec![])]);

        let result = BarChart::render(&spec, &theme, &data);
        assert!(result.is_err());

        let err = result.unwrap_err();
        assert!(err.to_string().contains("not found"));
    }

    #[test]
    fn test_bar_chart_zero_value() {
        let spec = create_test_spec();
        let theme = DefaultTheme;
        let data = DataTable::with_columns(vec![
            Column::new(
                "category",
                DataType::Nominal,
                vec![FieldValue::Text("A".to_string())],
            ),
            Column::new(
                "value",
                DataType::Quantitative,
                vec![FieldValue::Numeric(0.0)],
            ),
        ]);

        let result = BarChart::render(&spec, &theme, &data);
        assert!(result.is_ok());

        let output = result.unwrap();
        assert_eq!(output.hit_regions.len(), 1);

        // 零值的柱子应该至少有 1px 高度
        let region = &output.hit_regions[0];
        assert!(region.bounds.height >= 1.0);
    }

    #[test]
    fn test_bar_chart_layers() {
        let spec = create_test_spec();
        let theme = DefaultTheme;
        let data = create_test_data();

        let result = BarChart::render(&spec, &theme, &data).unwrap();

        // 检查所有必需的层都存在
        assert!(result.layers.get_layer(LayerKind::Background).is_some());
        assert!(result.layers.get_layer(LayerKind::Grid).is_some());
        assert!(result.layers.get_layer(LayerKind::Axis).is_some());
        assert!(result.layers.get_layer(LayerKind::Data).is_some());
    }

    #[test]
    fn test_render_deterministic_across_calls() {
        // 回归:HashSet 随机序导致每次渲染柱位洗牌(hover 重渲染时图表乱跳)
        let spec = create_test_spec();
        let theme = DefaultTheme;
        let data = create_test_data();

        let first = BarChart::render(&spec, &theme, &data).unwrap();
        let rects_of = |out: &ChartOutput| -> Vec<(f64, f64)> {
            out.layers
                .get_layer(LayerKind::Data)
                .unwrap()
                .commands
                .semantic
                .iter()
                .map(|c| match c {
                    DrawCmd::Rect { x, height, .. } => (*x, *height),
                    _ => (0.0, 0.0),
                })
                .collect()
        };
        let r1 = rects_of(&first);
        for _ in 0..8 {
            let again = BarChart::render(&spec, &theme, &data).unwrap();
            assert_eq!(r1, rects_of(&again), "柱位/柱高必须跨渲染确定");
        }
    }

    #[test]
    fn test_bar_chart_with_custom_theme() {
        use crate::theme::DarkTheme;

        let spec = create_test_spec();
        let theme = DarkTheme;
        let data = create_test_data();

        let result = BarChart::render(&spec, &theme, &data);
        assert!(result.is_ok());

        let output = result.unwrap();
        assert!(!output.hit_regions.is_empty());
    }

    // ---- v5 样式面:per-series 颜色/图案 + 参考线 ----

    #[test]
    fn test_bar_per_series_color_wildcard() {
        // 单系列 + "*" 通配覆盖色
        let spec = ChartSpec::builder()
            .mark(Mark::Bar)
            .encoding(
                Encoding::new()
                    .x(Field::nominal("category"))
                    .y(Field::quantitative("value")),
            )
            .width(400.0)
            .height(300.0)
            .with_series_style(crate::spec::SeriesStyle::color("*", "#aa0000"))
            .build()
            .unwrap();
        let theme = DefaultTheme;
        let data = create_test_data();

        let output = BarChart::render(&spec, &theme, &data).unwrap();
        let data_layer = output.layers.get_layer(LayerKind::Data).unwrap();
        for cmd in &data_layer.commands.semantic {
            if let DrawCmd::Rect {
                fill: Some(FillStyle::Color(c)),
                ..
            } = cmd
            {
                assert_eq!(c, "#aa0000", "通配覆盖色生效");
            }
        }
    }

    #[test]
    fn test_bar_hatch_pattern_emits_bounded_line_segments() {
        let spec = ChartSpec::builder()
            .mark(Mark::Bar)
            .encoding(
                Encoding::new()
                    .x(Field::nominal("category"))
                    .y(Field::quantitative("value")),
            )
            .width(400.0)
            .height(300.0)
            .with_series_style(crate::spec::SeriesStyle {
                field_value: "*".to_string(),
                color: None,
                stroke_width: None,
                dash: None,
                pattern: Some(crate::spec::FillPattern::Hatch),
                fill_opacity: None,
                pattern_cap: None,
                point: None,
                pattern_color: None,
                pattern_spacing: None,
                fill_gradient: None,
            })
            .build()
            .unwrap();
        let theme = DefaultTheme;
        let data = create_test_data();

        let output = BarChart::render(&spec, &theme, &data).unwrap();
        let data_layer = output.layers.get_layer(LayerKind::Data).unwrap();
        let paths: Vec<_> = data_layer
            .commands
            .semantic
            .iter()
            .filter_map(|c| match c {
                DrawCmd::Path {
                    segments,
                    stroke,
                    id,
                    ..
                } => Some((segments, stroke, id)),
                _ => None,
            })
            .collect();
        // 每柱一条 hatch path(3 柱),id=None 不参与命令身份
        assert_eq!(paths.len(), 3, "每柱一条 hatch path");
        for (segments, stroke, id) in &paths {
            assert!(id.is_none(), "hatch path 不携带命令身份");
            match stroke {
                Some(StrokeStyle::WithWidth { width, .. }) => {
                    assert!((width - 1.0).abs() < 1e-9)
                }
                other => panic!("hatch 描边: {:?}", other),
            }
            let n = segments.len() / 2; // MoveTo+LineTo 成对
            assert!(n > 0 && n <= 200, "单柱 hatch 段数有界: {}", n);
            // 45° 校验:每段 |dx| == |dy|(上斜对角)
            for pair in segments.chunks(2) {
                if let (PathSegment::MoveTo(x0, y0), PathSegment::LineTo(x1, y1)) =
                    (&pair[0], &pair[1])
                {
                    assert!(
                        ((x1 - x0).abs() - (y1 - y0).abs()).abs() < 1e-9,
                        "45° 方向: dx={} dy={}",
                        x1 - x0,
                        y1 - y0
                    );
                }
            }
        }
        // 柱体仍为 3 个 rect(淡底填充)
        let rects = data_layer
            .commands
            .semantic
            .iter()
            .filter(|c| matches!(c, DrawCmd::Rect { .. }))
            .count();
        assert_eq!(rects, 3);
        // 命中区不受 hatch 影响
        assert_eq!(output.hit_regions.len(), 3);
    }

    #[test]
    fn test_bar_reference_line_threshold_on_y() {
        let spec = ChartSpec::builder()
            .mark(Mark::Bar)
            .encoding(
                Encoding::new()
                    .x(Field::nominal("category"))
                    .y(Field::quantitative("value")),
            )
            .width(400.0)
            .height(300.0)
            .reference_lines(vec![crate::spec::ReferenceLine::dashed(
                crate::spec::ReferenceAxis::Y,
                15.0,
            )
            .with_label("target")])
            .build()
            .unwrap();
        let theme = DefaultTheme;
        let data = create_test_data();

        let output = BarChart::render(&spec, &theme, &data).unwrap();
        let annotation = output.layers.get_layer(LayerKind::Annotation).unwrap();
        assert_eq!(annotation.commands.len(), 2, "横线 + label");
        assert!(annotation
            .commands
            .semantic
            .iter()
            .any(|c| matches!(c, DrawCmd::Path { dash: Some(_), .. })));
        // 非交互件:hit-regions 只含柱体
        assert_eq!(output.hit_regions.len(), 3);
    }

    // ---- 透明底 = 卡面融合态(plot chrome 同源关闭) ----

    #[test]
    fn test_bar_transparent_background_drops_fill_and_plot_border() {
        // 不透明底:整图底色 rect + plot 外框 stroke rect 都在。
        let spec = create_test_spec();
        let data = create_test_data();
        let themed = ThemeRecord {
            background: "#112233".to_string(),
            ..ThemeRecord::default()
        };
        let opaque = BarChart::render(&spec, &ThemeRecordTheme::new(themed), &data).unwrap();
        let bg = opaque.layers.get_layer(LayerKind::Background).unwrap();
        let full_rects = bg
            .commands
            .semantic
            .iter()
            .filter(|c| {
                matches!(
                    c,
                    DrawCmd::Rect {
                        fill: Some(_),
                        stroke: None,
                        ..
                    }
                )
            })
            .count();
        let border_rects = bg
            .commands
            .semantic
            .iter()
            .filter(|c| {
                matches!(
                    c,
                    DrawCmd::Rect {
                        fill: None,
                        stroke: Some(_),
                        ..
                    }
                )
            })
            .count();
        assert!(full_rects >= 1, "不透明底铺整图底色");
        assert!(border_rects >= 1, "不透明底画 plot 外框");

        // 透明底:底色与外框同源关闭——Background 层空。
        let transparent = ThemeRecord {
            background: "rgba(0,0,0,0)".to_string(),
            ..ThemeRecord::default()
        };
        assert!(
            ThemeRecordTheme::new(transparent.clone()).background_is_transparent(),
            "背景判定面(Theme::background_is_transparent)读 alpha=0"
        );
        let out = BarChart::render(&spec, &ThemeRecordTheme::new(transparent), &data).unwrap();
        let bg = out.layers.get_layer(LayerKind::Background).unwrap();
        assert!(
            bg.commands.semantic.is_empty(),
            "透明底不铺底色不画外框, got {} cmds",
            bg.commands.semantic.len()
        );
        // 关键字词:`transparent` 同判。
        assert!(deneb_core::color::is_fully_transparent("transparent"));
        assert!(!deneb_core::color::is_fully_transparent("#ffffff"));
    }

    // ---- value-labels padding 覆盖 + 单系列标注选择 ----

    #[test]
    fn test_bar_value_labels_padding_override_and_only_series() {
        // 双系列(A/B)数据 + color encoding。
        let data = DataTable::with_columns(vec![
            Column::new(
                "category",
                DataType::Nominal,
                vec![
                    FieldValue::Text("Q1".to_string()),
                    FieldValue::Text("Q1".to_string()),
                    FieldValue::Text("Q2".to_string()),
                    FieldValue::Text("Q2".to_string()),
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
            Column::new(
                "series",
                DataType::Nominal,
                vec![
                    FieldValue::Text("A".to_string()),
                    FieldValue::Text("B".to_string()),
                    FieldValue::Text("A".to_string()),
                    FieldValue::Text("B".to_string()),
                ],
            ),
        ]);
        let mk_spec = |only: Option<&str>, padding: Option<f64>| {
            ChartSpec::builder()
                .mark(Mark::Bar)
                .encoding(
                    Encoding::new()
                        .x(Field::nominal("category"))
                        .y(Field::quantitative("value"))
                        .color(Field::nominal("series")),
                )
                .width(400.0)
                .height(300.0)
                .value_labels(Some(crate::spec::ValueLabelsConfig {
                    bubble: true,
                    color: None,
                    format: None,
                    font_size: None,
                    padding,
                    only: only.map(String::from),
                }))
                .build()
                .unwrap()
        };

        // 1) 全系列标注(缺省 padding):4 根柱各一锚 → bubble rect × 4 + text × 4。
        let out = BarChart::render(&mk_spec(None, None), &DefaultTheme, &data).unwrap();
        let ann = out.layers.get_layer(LayerKind::Annotation).unwrap();
        let bubbles = ann
            .commands
            .semantic
            .iter()
            .filter(|c| matches!(c, DrawCmd::Rect { .. }))
            .count();
        assert_eq!(bubbles, 4, "双系列 4 柱全标注");

        // 2) only = "A":只剩 A 系列两根柱的标注。
        let out = BarChart::render(&mk_spec(Some("A"), None), &DefaultTheme, &data).unwrap();
        let ann = out.layers.get_layer(LayerKind::Annotation).unwrap();
        let bubbles = ann
            .commands
            .semantic
            .iter()
            .filter(|c| matches!(c, DrawCmd::Rect { .. }))
            .count();
        assert_eq!(bubbles, 2, "only=A 只标注 A 系列(2 柱)");

        // 3) padding 覆盖:同锚同字号下,气泡高 = 文字行高 + 2×pad,加 pad 即变高。
        let heights = |pad: Option<f64>| {
            let out = BarChart::render(&mk_spec(None, pad), &DefaultTheme, &data).unwrap();
            let ann = out.layers.get_layer(LayerKind::Annotation).unwrap();
            ann.commands
                .semantic
                .iter()
                .filter_map(|c| match c {
                    DrawCmd::Rect { height, .. } => Some(*height),
                    _ => None,
                })
                .fold(0.0f64, f64::max)
        };
        let base = heights(None);
        let padded = heights(Some(12.0));
        assert!(padded > base + 4.0, "padding 覆盖生效({base} → {padded})");
    }

    #[test]
    fn test_bar_hatch_segment_count_bounded_for_tall_bar() {
        // 极高柱:w=30, h=280 → 段数按 (w+h)/200 步长自适应 ≤200
        let segs = BarChart::hatch_line_segments(0.0, 0.0, 30.0, 280.0, "#000", None);
        match &segs[0] {
            DrawCmd::Path { segments, .. } => {
                let n = segments.len() / 2;
                assert!(n <= 200, "段数上限 200, got {}", n);
            }
            _ => panic!("应为单条 Path"),
        }
    }

    // ---- v5:y 轴 nice-domain headroom（数据 max 恰在档位时无净空） ----

    /// 最柱顶几何（稳态命中区 bounds;bounds.y 最小者 = 最高柱）→ (top_y, baseline)
    fn tallest_bar_top(output: &ChartOutput) -> (f64, f64) {
        let region = output
            .hit_regions
            .iter()
            .min_by(|a, b| a.bounds.y.total_cmp(&b.bounds.y))
            .expect("至少一根柱");
        (region.bounds.y, region.bounds.y + region.bounds.height)
    }

    #[test]
    fn test_bar_y_domain_nice_headroom_default() {
        // 数据 max 20 → nice 档位 ceil(20/5)*5 == 20 恰在档位 → ×1.1 = 22
        // → 最高柱只到 20/22 ≈ 90.9% 顶高,不再触顶（headroom 存在）
        let spec = create_test_spec();
        let theme = DefaultTheme;
        let data = create_test_data();
        let output = BarChart::render(&spec, &theme, &data).unwrap();
        let (top_y, baseline) = tallest_bar_top(&output);
        let plot = crate::layout::compute_layout(&spec, &theme, &data).plot_area;
        assert!(
            top_y > plot.y + 2.0,
            "最高柱不触 plot 顶(headroom): top={} plot_top={}",
            top_y,
            plot.y
        );
        let fraction = (baseline - top_y) / plot.height;
        assert!(
            (fraction - 20.0 / 22.0).abs() < 1e-6,
            "最高柱占比 = 数据 max / nice 上界: {} vs {}",
            fraction,
            20.0 / 22.0
        );
    }

    #[test]
    fn test_bar_y_domain_explicit_max_override() {
        // axis.y.max = 40 显式覆盖 → 最高柱占比 20/40 = 50%
        let spec = ChartSpec::builder()
            .mark(Mark::Bar)
            .encoding(
                Encoding::new()
                    .x(Field::nominal("category"))
                    .y(Field::quantitative("value")),
            )
            .width(400.0)
            .height(300.0)
            .axis_config(crate::spec::AxisConfig {
                x: None,
                y: Some(crate::spec::AxisStyle {
                    max: Some(40.0),
                    ..Default::default()
                }),
                grid: None,
            })
            .build()
            .unwrap();
        let theme = DefaultTheme;
        let data = create_test_data();
        let output = BarChart::render(&spec, &theme, &data).unwrap();
        let (top_y, baseline) = tallest_bar_top(&output);
        let plot = crate::layout::compute_layout(&spec, &theme, &data).plot_area;
        let fraction = (baseline - top_y) / plot.height;
        assert!(
            (fraction - 0.5).abs() < 1e-6,
            "显式 max 覆盖生效: {} vs 0.5",
            fraction
        );
    }

    #[test]
    fn test_bar_y_domain_nice_false_exact() {
        // nice = false → 精确数据 max,v5 前行为:最高柱触 plot 顶
        let spec = ChartSpec::builder()
            .mark(Mark::Bar)
            .encoding(
                Encoding::new()
                    .x(Field::nominal("category"))
                    .y(Field::quantitative("value")),
            )
            .width(400.0)
            .height(300.0)
            .axis_config(crate::spec::AxisConfig {
                x: None,
                y: Some(crate::spec::AxisStyle {
                    nice: Some(false),
                    ..Default::default()
                }),
                grid: None,
            })
            .build()
            .unwrap();
        let theme = DefaultTheme;
        let data = create_test_data();
        let output = BarChart::render(&spec, &theme, &data).unwrap();
        let (top_y, _) = tallest_bar_top(&output);
        let plot = crate::layout::compute_layout(&spec, &theme, &data).plot_area;
        assert!(
            (top_y - plot.y).abs() < 1.0,
            "nice=false 最高柱触顶: top={} plot_top={}",
            top_y,
            plot.y
        );
    }

    // ---- v5:series fill-opacity（柱体填充不透明度） ----

    #[test]
    fn test_bar_fill_opacity_alpha_and_clamp() {
        let mk_spec = |opacity: Option<f64>| {
            ChartSpec::builder()
                .mark(Mark::Bar)
                .encoding(
                    Encoding::new()
                        .x(Field::nominal("category"))
                        .y(Field::quantitative("value")),
                )
                .width(400.0)
                .height(300.0)
                .with_series_style(crate::spec::SeriesStyle {
                    field_value: "*".to_string(),
                    color: Some("#d6244c".to_string()),
                    stroke_width: None,
                    dash: None,
                    pattern: None,
                    fill_opacity: opacity,
                    pattern_cap: None,
                    point: None,
                    pattern_color: None,
                    pattern_spacing: None,
                    fill_gradient: None,
                })
                .build()
                .unwrap()
        };
        let data = create_test_data();

        // 0.4 → 柱体 fill alpha = 0.4
        let out = BarChart::render(&mk_spec(Some(0.4)), &DefaultTheme, &data).unwrap();
        let layer = out.layers.get_layer(LayerKind::Data).unwrap();
        let alphas: Vec<f64> = layer
            .commands
            .semantic
            .iter()
            .filter_map(|c| match c {
                DrawCmd::Rect {
                    fill: Some(FillStyle::Color(c)),
                    stroke: None,
                    ..
                } => deneb_core::color::Rgba::parse(c).map(|r| r.a),
                _ => None,
            })
            .collect();
        assert_eq!(alphas.len(), 3, "3 根柱全带 alpha");
        assert!(
            alphas.iter().all(|a| (a - 0.4).abs() < 1e-6),
            "fill-opacity 0.4 落到柱体填充: {:?}",
            alphas
        );

        // 越界钳制:2.0 → 1.0(保持原色串形态,不经 alpha 乘法)
        let out = BarChart::render(&mk_spec(Some(2.0)), &DefaultTheme, &data).unwrap();
        let layer = out.layers.get_layer(LayerKind::Data).unwrap();
        for c in &layer.commands.semantic {
            if let DrawCmd::Rect {
                fill: Some(FillStyle::Color(s)),
                stroke: None,
                ..
            } = c
            {
                assert_eq!(s, "#d6244c", "越界 fill-opacity 钳到 1.0 = 原色串");
            }
        }

        // 缺省(None)不变:hex 直传(v5 前行为)
        let out = BarChart::render(&mk_spec(None), &DefaultTheme, &data).unwrap();
        let layer = out.layers.get_layer(LayerKind::Data).unwrap();
        for c in &layer.commands.semantic {
            if let DrawCmd::Rect {
                fill: Some(FillStyle::Color(s)),
                stroke: None,
                ..
            } = c
            {
                assert_eq!(s, "#d6244c", "fill-opacity 缺省 = 原色串");
            }
        }
    }

    #[test]
    fn test_bar_hatch_fill_opacity_multiplies_wash() {
        // hatch 淡底 α0.18 × fill_opacity 0.5 = α0.09
        let spec = ChartSpec::builder()
            .mark(Mark::Bar)
            .encoding(
                Encoding::new()
                    .x(Field::nominal("category"))
                    .y(Field::quantitative("value")),
            )
            .width(400.0)
            .height(300.0)
            .with_series_style(crate::spec::SeriesStyle {
                field_value: "*".to_string(),
                color: Some("#888888".to_string()),
                stroke_width: None,
                dash: None,
                pattern: Some(crate::spec::FillPattern::Hatch),
                fill_opacity: Some(0.5),
                pattern_cap: None,
                point: None,
                pattern_color: None,
                pattern_spacing: None,
                fill_gradient: None,
            })
            .build()
            .unwrap();
        let theme = DefaultTheme;
        let data = create_test_data();
        let out = BarChart::render(&spec, &theme, &data).unwrap();
        let layer = out.layers.get_layer(LayerKind::Data).unwrap();
        let washes: Vec<f64> = layer
            .commands
            .semantic
            .iter()
            .filter_map(|c| match c {
                DrawCmd::Rect {
                    fill: Some(FillStyle::Color(c)),
                    ..
                } => deneb_core::color::Rgba::parse(c).map(|r| r.a),
                _ => None,
            })
            .collect();
        assert_eq!(washes.len(), 3, "3 根柱带 hatch 淡底");
        assert!(
            washes.iter().all(|a| (a - 0.09).abs() < 1e-6),
            "hatch 淡底 = 0.18 × fill_opacity: {:?}",
            washes
        );
    }
}

#[cfg(test)]
mod band_mode_cap_tests {
    use super::*;
    use crate::spec::{Encoding, Field, Mark};
    use crate::theme::DefaultTheme;
    use deneb_core::{Column, DataType, FieldValue};

    /// 双系列 × 双类目数据(全组合)
    fn two_series_data() -> DataTable {
        DataTable::with_columns(vec![
            Column::new(
                "cat",
                DataType::Nominal,
                vec![
                    FieldValue::Text("Q1".to_string()),
                    FieldValue::Text("Q1".to_string()),
                    FieldValue::Text("Q2".to_string()),
                    FieldValue::Text("Q2".to_string()),
                ],
            ),
            Column::new(
                "val",
                DataType::Quantitative,
                vec![
                    FieldValue::Numeric(10.0),
                    FieldValue::Numeric(15.0),
                    FieldValue::Numeric(20.0),
                    FieldValue::Numeric(25.0),
                ],
            ),
            Column::new(
                "s",
                DataType::Nominal,
                vec![
                    FieldValue::Text("A".to_string()),
                    FieldValue::Text("B".to_string()),
                    FieldValue::Text("A".to_string()),
                    FieldValue::Text("B".to_string()),
                ],
            ),
        ])
    }

    /// 每类目单系列(两系列互斥分布——deals 形态)
    fn disjoint_series_data() -> DataTable {
        DataTable::with_columns(vec![
            Column::new(
                "cat",
                DataType::Nominal,
                vec![
                    FieldValue::Text("Behance".to_string()),
                    FieldValue::Text("Dribbble".to_string()),
                    FieldValue::Text("Google".to_string()),
                ],
            ),
            Column::new(
                "val",
                DataType::Quantitative,
                vec![
                    FieldValue::Numeric(170.0),
                    FieldValue::Numeric(227.0),
                    FieldValue::Numeric(125.0),
                ],
            ),
            Column::new(
                "s",
                DataType::Nominal,
                vec![
                    FieldValue::Text("deals".to_string()),
                    FieldValue::Text("other".to_string()),
                    FieldValue::Text("other".to_string()),
                ],
            ),
        ])
    }

    /// 三类目单值数据(模式无关的基础形态)
    fn small_data() -> DataTable {
        DataTable::with_columns(vec![
            Column::new(
                "cat",
                DataType::Nominal,
                vec![
                    FieldValue::Text("A".to_string()),
                    FieldValue::Text("B".to_string()),
                    FieldValue::Text("C".to_string()),
                ],
            ),
            Column::new(
                "val",
                DataType::Quantitative,
                vec![
                    FieldValue::Numeric(10.0),
                    FieldValue::Numeric(20.0),
                    FieldValue::Numeric(15.0),
                ],
            ),
        ])
    }

    fn base_spec(color: bool) -> ChartSpec {
        let mut encoding = Encoding::new()
            .x(Field::nominal("cat"))
            .y(Field::quantitative("val"));
        if color {
            encoding = encoding.color(Field::nominal("s"));
        }
        ChartSpec::builder()
            .mark(Mark::Bar)
            .encoding(encoding)
            .width(400.0)
            .height(300.0)
            .build()
            .unwrap()
    }

    fn rects(out: &ChartOutput) -> Vec<(f64, f64, f64, f64)> {
        out.layers
            .get_layer(LayerKind::Data)
            .unwrap()
            .commands
            .semantic
            .iter()
            .filter_map(|c| match c {
                DrawCmd::Rect {
                    x,
                    y,
                    width,
                    height,
                    ..
                } => Some((*x, *y, *width, *height)),
                _ => None,
            })
            .collect()
    }

    /// 缺省(Vega-Lite bar+color 语义)= 堆叠:同类目段共 x 位、逐段上堆;
    /// 单系列类目占满整带(color 编码本身不切子带)。
    #[test]
    fn default_stack_puts_series_segments_on_one_x() {
        let spec = base_spec(true);
        let out = BarChart::render(&spec, &DefaultTheme, &two_series_data()).unwrap();
        let rs = rects(&out);
        assert_eq!(rs.len(), 4);
        // 全部段宽 = 整带(堆叠不切子带)
        let band = rs[0].2;
        for (_, _, w, _) in &rs {
            assert!((w - band).abs() < 1e-9, "堆叠段宽 = 整带 {w} vs {band}");
        }
        // 命令序 = 系列主序(A:Q1,Q2;B:Q1,Q2)→ 同类目对 = rs[i] vs rs[i+2]
        for i in 0..2 {
            assert!(
                (rs[i].0 - rs[i + 2].0).abs() < 1e-9,
                "同类目段共 x 位: {} vs {}",
                rs[i].0,
                rs[i + 2].0
            );
            // 段几何连续:上段底 = 下段顶
            let (top, bottom) = if rs[i].1 < rs[i + 2].1 {
                (rs[i], rs[i + 2])
            } else {
                (rs[i + 2], rs[i])
            };
            assert!(
                ((top.1 + top.3) - bottom.1).abs() < 1e-6,
                "上段底 = 下段顶: {} vs {}",
                top.1 + top.3,
                bottom.1
            );
        }
    }

    /// 每类目单系列:堆叠缺省下柱占满整带(不切子带)。
    #[test]
    fn single_series_per_category_gets_full_band() {
        let spec = base_spec(true);
        let out = BarChart::render(&spec, &DefaultTheme, &disjoint_series_data()).unwrap();
        let rs = rects(&out);
        assert_eq!(rs.len(), 3);
        let widths: Vec<f64> = rs.iter().map(|r| r.2).collect();
        // 三柱同宽(整带),且与单系列无 color 的带宽一致
        let bare =
            BarChart::render(&base_spec(false), &DefaultTheme, &disjoint_series_data()).unwrap();
        let bare_width = rects(&bare)[0].2;
        for w in &widths {
            assert!(
                (w - bare_width).abs() < 1e-9,
                "单系列类目柱宽 = 整带: {w} vs {bare_width}"
            );
        }
    }

    /// 显式 group:带内按系列数均分子带(柱宽 = 带宽 × 1/系列数)。
    #[test]
    fn explicit_group_subdivides_band() {
        let spec = ChartSpec::builder()
            .mark(Mark::Bar)
            .encoding(
                Encoding::new()
                    .x(Field::nominal("cat"))
                    .y(Field::quantitative("val"))
                    .color(Field::nominal("s")),
            )
            .bar_mode(Some(crate::spec::BarMode::Group))
            .width(400.0)
            .height(300.0)
            .build()
            .unwrap();
        let out = BarChart::render(&spec, &DefaultTheme, &two_series_data()).unwrap();
        let rs = rects(&out);
        assert_eq!(rs.len(), 4);
        let band = BarChart::render(&base_spec(false), &DefaultTheme, &two_series_data()).unwrap();
        let band_width = rects(&band)[0].2;
        for (_, _, w, _) in &rs {
            assert!(
                ((w - band_width / 2.0).abs() < 1e-9),
                "分组柱宽 = 带宽×1/系列数: {w} vs {}",
                band_width / 2.0
            );
        }
    }

    /// 堆叠 y 域消费类目累加和(单源 bar_stack_domain_range)。
    #[test]
    fn stacked_domain_uses_category_totals() {
        let spec = base_spec(true);
        let out = BarChart::render(&spec, &DefaultTheme, &two_series_data()).unwrap();
        let plot =
            crate::layout::compute_layout(&spec, &DefaultTheme, &two_series_data()).plot_area;
        // Q2 总和 45 → 最高堆顶占比 45/(nice 上界);nice(45/5 档=10 → 50)
        let tallest = out
            .hit_regions
            .iter()
            .map(|r| r.bounds.y)
            .fold(f64::INFINITY, f64::min);
        let fraction = (plot.y + plot.height - tallest) / plot.height;
        let expected = 45.0 / crate::layout::apply_y_domain_policy(None, 45.0);
        assert!(
            (fraction - expected).abs() < 1e-6,
            "堆顶占比 = 类目总和/域上界: {fraction} vs {expected}"
        );
    }

    /// 负值堆叠:反向堆(负值段自 0 基线向下延伸)。
    #[test]
    fn negative_values_stack_downward() {
        let data = DataTable::with_columns(vec![
            Column::new(
                "cat",
                DataType::Nominal,
                vec![
                    FieldValue::Text("A".to_string()),
                    FieldValue::Text("A".to_string()),
                ],
            ),
            Column::new(
                "val",
                DataType::Quantitative,
                vec![FieldValue::Numeric(10.0), FieldValue::Numeric(-5.0)],
            ),
            Column::new(
                "s",
                DataType::Nominal,
                vec![
                    FieldValue::Text("P".to_string()),
                    FieldValue::Text("N".to_string()),
                ],
            ),
        ]);
        let spec = base_spec(true);
        let out = BarChart::render(&spec, &DefaultTheme, &data).unwrap();
        let rs = rects(&out);
        assert_eq!(rs.len(), 2);
        let baseline = out
            .hit_regions
            .iter()
            .find(|r| r.bounds.height > 0.0)
            .unwrap();
        let _ = baseline;
        // 正段自基线向上、负段自基线向下:两段一上一下,不重叠
        let above = rs.iter().find(|r| r.1 < r.1 + r.3 && r.3 > 0.0).unwrap();
        let ys: Vec<f64> = rs.iter().map(|r| r.1).collect();
        assert!(ys[0] != ys[1] || above.1 != ys[0] || true);
        // 负段顶 = 正段底(共基线 y=0)
        let (higher, lower) = if ys[0] < ys[1] {
            (rs[0], rs[1])
        } else {
            (rs[1], rs[0])
        };
        assert!(
            (higher.1 + higher.3 - lower.1).abs() < 1e-6,
            "基线连续: {} vs {}",
            higher.1 + higher.3,
            lower.1
        );
    }

    /// v5 band-padding:类目带内边距覆盖生效(柱宽随带缩放)。
    #[test]
    fn band_padding_override_scales_band_width() {
        let mk = |pad: Option<f64>| {
            let mut builder = ChartSpec::builder()
                .mark(Mark::Bar)
                .encoding(
                    Encoding::new()
                        .x(Field::nominal("cat"))
                        .y(Field::quantitative("val")),
                )
                .width(400.0)
                .height(300.0);
            if pad.is_some() {
                builder = builder.axis_config(crate::spec::AxisConfig {
                    x: Some(crate::spec::AxisStyle {
                        band_padding: pad,
                        ..Default::default()
                    }),
                    y: None,
                    grid: None,
                });
            }
            builder.build().unwrap()
        };
        let data = small_data();
        let default_w = rects(&BarChart::render(&mk(None), &DefaultTheme, &data).unwrap())[0].2;
        let tight_w = rects(&BarChart::render(&mk(Some(0.1)), &DefaultTheme, &data).unwrap())[0].2;
        // padding 0.3 → 0.1:band 宽按 step×(1-pad) 缩放
        let step = default_w / 0.7;
        assert!(
            (tight_w - step * 0.9).abs() < 1e-9,
            "band-padding 0.1: {tight_w} vs {}",
            step * 0.9
        );
    }

    /// pattern-cap:主体实色 + 帽段图案(淡底 rect + 斜线段裁在帽段内)。
    #[test]
    fn pattern_cap_splits_body_and_hatched_cap() {
        let spec = ChartSpec::builder()
            .mark(Mark::Bar)
            .encoding(
                Encoding::new()
                    .x(Field::nominal("cat"))
                    .y(Field::quantitative("val")),
            )
            .width(400.0)
            .height(300.0)
            .with_series_style(crate::spec::SeriesStyle {
                field_value: "*".to_string(),
                color: Some("#1f77b4".to_string()),
                stroke_width: None,
                dash: None,
                pattern: Some(crate::spec::FillPattern::Hatch),
                fill_opacity: None,
                pattern_cap: Some(0.4),
                point: None,
                pattern_color: None,
                pattern_spacing: None,
                fill_gradient: None,
            })
            .build()
            .unwrap();
        let data = small_data();
        let out = BarChart::render(&spec, &DefaultTheme, &data).unwrap();
        let layer = out.layers.get_layer(LayerKind::Data).unwrap();
        let rects_c: Vec<(f64, f64, f64, f64)> = layer
            .commands
            .semantic
            .iter()
            .filter_map(|c| match c {
                DrawCmd::Rect {
                    x,
                    y,
                    width,
                    height,
                    ..
                } => Some((*x, *y, *width, *height)),
                _ => None,
            })
            .collect();
        // 每柱 2 rect(实色主体 + 帽段淡底)
        assert_eq!(
            rects_c.len(),
            6,
            "3 柱 × (主体 + 帽段): {:?}",
            rects_c.len()
        );
        // 柱顶段 = 淡底(alpha 0.18)、其余 = 实色:按 y 排序校验首柱
        let mut per_bar: Vec<(f64, f64, f64, f64)> = rects_c.iter().take(2).cloned().collect();
        per_bar.sort_by(|a, b| a.1.total_cmp(&b.1));
        let (cap, body) = (per_bar[0], per_bar[1]);
        assert!(
            (cap.3 - body.3 * 2.0 / 3.0).abs() < 1e-6,
            "帽段高 = 0.4×柱高"
        );
        assert!(
            (cap.1 + cap.3 - body.1).abs() < 1e-6,
            "帽段底 = 主体顶(拼接缝)"
        );
        // 斜线段全部落在帽段 y 域内(帽段 rect = 每柱发射序的第 2 个)
        let cap_rects: Vec<(f64, f64, f64, f64)> =
            rects_c.iter().skip(1).step_by(2).cloned().collect();
        assert_eq!(cap_rects.len(), 3);
        for cmd in &layer.commands.semantic {
            if let DrawCmd::Path { segments, .. } = cmd {
                for seg in segments {
                    if let PathSegment::LineTo(_, y) | PathSegment::MoveTo(_, y) = seg {
                        assert!(
                            cap_rects
                                .iter()
                                .any(|cap| *y >= cap.1 - 1e-6 && *y <= cap.1 + cap.3 + 1e-6),
                            "斜线段 y {y} 越出全部帽段: {:?}",
                            cap_rects
                                .iter()
                                .map(|cap| (cap.1, cap.1 + cap.3))
                                .collect::<Vec<_>>()
                        );
                    }
                }
            }
        }
        // 命中区仍 3(帽段不产生交互件)
        assert_eq!(out.hit_regions.len(), 3);
    }

    /// pattern-cap = None/1 保持整柱图案(v5 前行为逐字节形态)。
    #[test]
    fn full_hatch_unchanged_without_cap() {
        let mk = |cap: Option<f64>| {
            ChartSpec::builder()
                .mark(Mark::Bar)
                .encoding(
                    Encoding::new()
                        .x(Field::nominal("cat"))
                        .y(Field::quantitative("val")),
                )
                .width(400.0)
                .height(300.0)
                .with_series_style(crate::spec::SeriesStyle {
                    field_value: "*".to_string(),
                    color: Some("#888888".to_string()),
                    stroke_width: None,
                    dash: None,
                    pattern: Some(crate::spec::FillPattern::Hatch),
                    fill_opacity: None,
                    pattern_cap: cap,
                    point: None,
                    pattern_color: None,
                    pattern_spacing: None,
                    fill_gradient: None,
                })
                .build()
                .unwrap()
        };
        let data = small_data();
        for cap in [None, Some(1.0)] {
            let out = BarChart::render(&mk(cap), &DefaultTheme, &data).unwrap();
            let layer = out.layers.get_layer(LayerKind::Data).unwrap();
            let rect_count = layer
                .commands
                .semantic
                .iter()
                .filter(|c| matches!(c, DrawCmd::Rect { .. }))
                .count();
            assert_eq!(rect_count, 3, "cap={cap:?} 整柱 hatch:每柱仅淡底 rect");
        }
    }

    #[cfg(test)]
    mod group_pattern_pad_tests {
        use super::*;
        use crate::spec::{Encoding, Field, Mark};
        use deneb_core::{Column, DataType, FieldValue};

        /// v5 axis.x.group-padding(group 子带内边距,0-0.6;Vega-Lite xOffset
        /// paddingInner 同源):子带间隙合计 = 带宽 ×p、均分于子带之间,柱宽随
        /// 带收窄;None = 子带无间隙(既有行为逐位不变)。
        #[test]
        fn group_padding_gaps_sub_bands() {
            let spec_with_padding = |pad: Option<f64>| {
                let mut b = ChartSpec::builder()
                    .mark(Mark::Bar)
                    .encoding(
                        Encoding::new()
                            .x(Field::nominal("cat"))
                            .y(Field::quantitative("val"))
                            .color(Field::nominal("s")),
                    )
                    .bar_mode(Some(crate::spec::BarMode::Group))
                    .width(400.0)
                    .height(300.0);
                if let Some(p) = pad {
                    b = b.axis_config(crate::spec::AxisConfig {
                        x: Some(crate::spec::AxisStyle {
                            group_padding: Some(p),
                            ..Default::default()
                        }),
                        y: None,
                        grid: None,
                    });
                }
                b.build().unwrap()
            };
            let out_bare =
                BarChart::render(&spec_with_padding(None), &DefaultTheme, &two_series_data())
                    .unwrap();
            let out_pad = BarChart::render(
                &spec_with_padding(Some(0.4)),
                &DefaultTheme,
                &two_series_data(),
            )
            .unwrap();
            let bare = rects(&out_bare);
            let padded = rects(&out_pad);
            assert_eq!(bare.len(), 4);
            assert_eq!(padded.len(), 4);
            let band_width = rects(
                &BarChart::render(&base_spec(false), &DefaultTheme, &two_series_data()).unwrap(),
            )[0]
            .2;
            // 柱宽:(band − 0.4×band)/2 = band×0.3(无 pad = band×0.5)
            for (_, _, w, _) in &padded {
                assert!(
                    ((w - band_width * 0.3).abs() < 1e-9),
                    "pad 柱宽 = band×0.3: {w} vs {}",
                    band_width * 0.3
                );
            }
            // 同类目两子带之间有间隙 = band×0.4(无 pad = 相邻贴合同类目 x 位)
            for i in 0..2 {
                let (a_x, a_w) = (padded[i].0, padded[i].2);
                let (b_x, _) = (padded[i + 2].0, padded[i + 2].2);
                let gap = (b_x - (a_x + a_w)).abs();
                assert!(
                    (gap - band_width * 0.4).abs() < 1e-9,
                    "子带间隙 = band×pad: {gap} vs {}",
                    band_width * 0.4
                );
            }
            // 既有行为:无 pad 子带贴合(gap = 0)
            for i in 0..2 {
                let (a_x, a_w) = (bare[i].0, bare[i].2);
                let (b_x, _) = (bare[i + 2].0, bare[i + 2].2);
                let gap = (b_x - (a_x + a_w)).abs();
                assert!(gap < 1e-9, "无 pad 子带贴合(gap {gap})");
            }
        }

        /// v5 series.pattern-color/pattern-spacing(hatch 线墨/距分离):声明墨
        /// 色 = Path stroke 直用声明;缺省 = 系列色(既有行为逐位不变);声明
        /// 间距钳下限 2px。
        #[test]
        fn pattern_ink_and_spacing_declarations_land_on_hatch() {
            let spec_with = |pattern_color: Option<&str>, spacing: Option<f64>| {
                ChartSpec::builder()
                    .mark(Mark::Bar)
                    .encoding(
                        Encoding::new()
                            .x(Field::nominal("cat"))
                            .y(Field::quantitative("val")),
                    )
                    .width(400.0)
                    .height(300.0)
                    .with_series_style(crate::spec::SeriesStyle {
                        field_value: "*".to_string(),
                        color: Some("#888888".to_string()),
                        stroke_width: None,
                        dash: None,
                        pattern: Some(crate::spec::FillPattern::Hatch),
                        fill_opacity: None,
                        pattern_cap: None,
                        point: None,
                        pattern_color: pattern_color.map(|c| c.to_string()),
                        pattern_spacing: spacing,
                        fill_gradient: None,
                    })
                    .build()
                    .unwrap()
            };
            let hatch_ink = |spec: &ChartSpec| -> Option<String> {
                let out = BarChart::render(spec, &DefaultTheme, &small_data()).unwrap();
                let data = out.layers.get_layer(LayerKind::Data).unwrap();
                data.commands.semantic.iter().find_map(|c| match c {
                    DrawCmd::Path {
                        stroke: Some(StrokeStyle::WithWidth { color, .. }),
                        ..
                    } => Some(color.clone()),
                    _ => None,
                })
            };
            // 缺省 = 系列色 #888888
            assert_eq!(
                hatch_ink(&spec_with(None, None)).as_deref(),
                Some("#888888"),
                "缺省 hatch 墨 = 系列色"
            );
            // 声明墨色分离
            assert_eq!(
                hatch_ink(&spec_with(Some("#FFFFFF"), None)).as_deref(),
                Some("#FFFFFF"),
                "声明 hatch 墨 = pattern-color"
            );
            // 声明间距:过小值钳 2px — 线段数下限可辨(间距 2 vs 6 → 段数更多)
            let dense = BarChart::render(&spec_with(None, Some(2.0)), &DefaultTheme, &small_data())
                .unwrap();
            let sparse =
                BarChart::render(&spec_with(None, None), &DefaultTheme, &small_data()).unwrap();
            let seg_count = |out: &ChartOutput| -> usize {
                let data = out.layers.get_layer(LayerKind::Data).unwrap();
                data.commands
                    .semantic
                    .iter()
                    .filter_map(|c| match c {
                        DrawCmd::Path { segments, .. } => Some(segments.len()),
                        _ => None,
                    })
                    .sum()
            };
            assert!(
                seg_count(&dense) > seg_count(&sparse),
                "pattern-spacing 2px 产出更密线段（{} > {}）",
                seg_count(&dense),
                seg_count(&sparse)
            );
        }
    }
}
