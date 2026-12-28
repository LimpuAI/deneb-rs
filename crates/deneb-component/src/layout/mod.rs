//! 通用布局引擎
//!
//! 负责计算图表内部各元素的位置和尺寸。

pub mod number_format;

pub use number_format::{format_with_spec, parse_spec, FormatKind, FormatSpec};

use crate::spec::{AxisPosition, BarMode, ChartSpec, Field, Mark};
use deneb_core::{BandScale, LinearScale, Scale, TimeScale};

/// 轴方向
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Orientation {
    /// 顶部
    Top,
    /// 底部
    Bottom,
    /// 左侧
    Left,
    /// 右侧
    Right,
}

/// 绘图区域
#[derive(Clone, Debug, PartialEq)]
pub struct PlotArea {
    /// X 坐标
    pub x: f64,
    /// Y 坐标
    pub y: f64,
    /// 宽度
    pub width: f64,
    /// 高度
    pub height: f64,
}

/// 轴布局
#[derive(Clone, Debug)]
pub struct AxisLayout {
    /// 轴的方向
    pub orientation: Orientation,
    /// 轴线位置（像素坐标）
    pub position: f64,
    /// 刻度位置（像素坐标列表）
    pub tick_positions: Vec<f64>,
    /// 刻度原始值（数据坐标;与 tick_positions 一一对应——
    /// number-format 轴面重渲染标签的消费源）
    pub tick_values: Vec<f64>,
    /// 刻度标签文本
    pub tick_labels: Vec<String>,
    /// 轴可见性（v5 轴配置 axis-style.show；false 时轴线/刻度/标签不渲染，
    /// grid 仍由 tick_positions 驱动 — 缺省 true）
    pub show: bool,
    /// 刻度标签旋转角度（度；None = 0）
    pub label_rotate: Option<f64>,
}

impl AxisLayout {
    /// 构造（show 缺省 true）
    fn new(
        orientation: Orientation,
        position: f64,
        tick_positions: Vec<f64>,
        tick_values: Vec<f64>,
        tick_labels: Vec<String>,
    ) -> Self {
        Self {
            orientation,
            position,
            tick_positions,
            tick_values,
            tick_labels,
            show: true,
            label_rotate: None,
        }
    }
}

/// 布局计算结果
#[derive(Clone, Debug)]
pub struct LayoutResult {
    /// 绘图区域（不含 margin）
    pub plot_area: PlotArea,
    /// X 轴配置
    pub x_axis: Option<AxisLayout>,
    /// Y 轴配置
    pub y_axis: Option<AxisLayout>,
}

/// 计算刻度数量和大小的辅助
pub struct TickCalculator;

impl TickCalculator {
    /// "漂亮"刻度步长档位（1/2/5/10 × 10^n 单源——线性刻度与 nice-domain
    /// 上界共用同一梯级，保证轴刻度与值域上界落在同一档位体系）
    fn nice_step(rough_step: f64) -> f64 {
        let power_of_10 = 10.0f64.powf(rough_step.log10().floor());
        let normalized_step = rough_step / power_of_10;
        let nice_step = if normalized_step < 1.5 {
            1.0
        } else if normalized_step < 3.0 {
            2.0
        } else if normalized_step < 7.0 {
            5.0
        } else {
            10.0
        };
        nice_step * power_of_10
    }

    /// 根据数据范围和可用像素宽度计算合适的刻度
    /// 返回 (刻度值列表, 格式化标签列表)
    pub fn calculate_linear_ticks(min: f64, max: f64, max_ticks: usize) -> (Vec<f64>, Vec<String>) {
        if min >= max {
            // 范围无效，返回单个刻度
            return (vec![min], vec![Self::format_number(min)]);
        }

        let range = max - min;

        // 计算步长：选择"漂亮"的数字 (1, 2, 5, 10, 20, 50, ...)
        let rough_step = range / max_ticks as f64;
        let step = Self::nice_step(rough_step);

        // 计算刻度起始值（对齐到步长的整数倍）
        let start = (min / step).floor() * step;
        let end = (max / step).ceil() * step;

        // 生成刻度
        let mut ticks = Vec::new();
        let mut current = start;
        while current <= end + 1e-10 {
            // 加小量避免浮点误差
            ticks.push(current);
            current += step;
        }

        // 格式化标签
        let labels: Vec<String> = ticks.iter().map(|&v| Self::format_number(v)).collect();

        (ticks, labels)
    }

    /// 时间刻度计算
    pub fn calculate_time_ticks(min: f64, max: f64, max_ticks: usize) -> (Vec<f64>, Vec<String>) {
        // 简化实现：使用线性刻度，然后格式化为时间
        let (ticks, _) = Self::calculate_linear_ticks(min, max, max_ticks);
        let labels: Vec<String> = ticks.iter().map(|&v| Self::format_timestamp(v)).collect();
        (ticks, labels)
    }

    /// 格式化数字：整数不带小数点，浮点数保留必要精度
    pub fn format_number(value: f64) -> String {
        if value.fract() == 0.0 && value.abs() < 1e10 {
            // 整数
            format!("{}", value as i64)
        } else if value.abs() < 1e-6 || value.abs() >= 1e10 {
            // 科学计数法
            format!("{:.2e}", value)
        } else if value.abs() < 0.01 {
            // 小数，保留足够精度
            format!("{:.6}", value)
                .trim_end_matches('0')
                .trim_end_matches('.')
                .to_string()
        } else if value.abs() >= 1000.0 {
            // 大数字，保留合适精度
            format!("{:.2}", value)
                .trim_end_matches('0')
                .trim_end_matches('.')
                .to_string()
        } else {
            // 普通浮点数
            format!("{:.2}", value)
                .trim_end_matches('0')
                .trim_end_matches('.')
                .to_string()
        }
    }

    /// 格式化时间戳
    fn format_timestamp(timestamp: f64) -> String {
        // 简化实现：只显示秒数
        // 实际应用中应该使用 chrono 库格式化为可读时间
        format!("{:.0}", timestamp)
    }

    /// 计算离散刻度（用于序数和名义数据）
    pub fn calculate_discrete_ticks(categories: &[String]) -> (Vec<f64>, Vec<String>) {
        let count = categories.len();
        let ticks: Vec<f64> = (0..count).map(|i| i as f64).collect();
        let labels = categories.to_vec();
        (ticks, labels)
    }
}

/// spec 边距解析单点（v5 per-chart margin）：`spec.margin` 覆盖优先，
/// 缺省回落主题 margin。全部 margin 消费点（布局/轴标题带）经此取值，
/// 禁散落 `theme.margin()` 直读副本。
pub fn effective_margin<T: crate::theme::Theme>(
    spec: &ChartSpec,
    theme: &T,
) -> crate::theme::Margin {
    spec.margin.clone().unwrap_or_else(|| theme.margin())
}

/// y 轴值域上界策略单源（v5 nice-domain 面：数据 max 恰在刻度档位时
/// 无 headroom，柱顶数值标注会被压回柱体）。
///
/// 优先级：显式 `axis.y.max` > nice 档位上界 > 精确数据 max。
/// - `axis.y.max`（有限值）直接作为域上界（声明 < 数据 max = 截断语义）；
/// - 否则 nice 开关（`axis.y.nice` None/Some(true) 缺省开）：数据 max 以
///   TickCalculator 同源档位（5 档 hint）向上取整；恰在档位上（无
///   headroom）时 ×1.1 兜底，保证柱顶上方有净空；
/// - 数据 max ≤ 0 / 非有限：原样返回（nice 只抬正值上界）。
pub fn resolve_y_domain_max(spec: &ChartSpec, data_max: f64) -> f64 {
    let y_style = spec.axis_config.as_ref().and_then(|cfg| cfg.y.as_ref());
    apply_y_domain_policy(y_style, data_max)
}

/// [`resolve_y_domain_max`] 的策略原语（供布局轴刻度与图表 scale 两侧
/// 消费同一份策略——禁散落副本）。
pub fn apply_y_domain_policy(y_style: Option<&crate::spec::AxisStyle>, data_max: f64) -> f64 {
    if let Some(style) = y_style {
        if let Some(max) = style.max {
            if max.is_finite() {
                return max;
            }
        }
        if matches!(style.nice, Some(false)) {
            return data_max;
        }
    }
    nice_ceiling(data_max)
}

/// 基于「数据跨度」的 nice 上界：价格型/窄幅区间（K 线、均线）按
/// `max / 5` 选档会把 17,000–18,000 抬到 20,000，导致图形只占底部一小段；
/// 以 `range / 5` 选档并按 max 对齐档位，保留 headroom 同时贴合数据跨度。
pub fn apply_y_domain_policy_range(
    y_style: Option<&crate::spec::AxisStyle>,
    data_min: f64,
    data_max: f64,
) -> f64 {
    if let Some(style) = y_style {
        if let Some(max) = style.max {
            if max.is_finite() {
                return max;
            }
        }
        if matches!(style.nice, Some(false)) {
            return data_max;
        }
    }
    if !data_max.is_finite() || data_max <= 0.0 {
        return data_max;
    }
    let span = (data_max - data_min).abs();
    if !span.is_finite() || span <= 0.0 {
        return nice_ceiling(data_max);
    }
    let step = TickCalculator::nice_step(span / 5.0);
    if !step.is_finite() || step <= 0.0 {
        return nice_ceiling(data_max);
    }
    let ceil = (data_max / step).ceil() * step;
    if ceil > data_max + step * 1e-6 {
        ceil
    } else {
        data_max + step * 0.1
    }
}

/// d3 式 nice 上界：数据 max 向上取整到刻度档位；恰在档位上（已无
/// headroom）时 ×1.1 兜底。非正/非有限值原样返回。
fn nice_ceiling(data_max: f64) -> f64 {
    if !data_max.is_finite() || data_max <= 0.0 {
        return data_max;
    }
    let step = TickCalculator::nice_step(data_max / 5.0); // ≈5 档刻度 hint
    let ceil = (data_max / step).ceil() * step;
    if ceil > data_max + step * 1e-6 {
        ceil
    } else {
        data_max * 1.1
    }
}

/// nice-domain 值域策略覆盖的 mark 闭集（全族接通）。与 chart 侧
/// `resolve_y_domain_max` 消费者一一对应（bar/line/area/scatter +
/// waterfall/histogram/strip/box_plot/candlestick）。新增 mark 接
/// 策略时 chart scale 与本闭集必须同轮接线（布局 y 刻度与 scale 两侧
/// 同策略），禁只改一侧。
pub(crate) fn y_domain_policy_mark(mark: &Mark) -> bool {
    matches!(
        mark,
        Mark::Bar
            | Mark::Line
            | Mark::Area
            | Mark::Scatter
            | Mark::Waterfall
            | Mark::Histogram
            | Mark::Strip
            | Mark::BoxPlot
            | Mark::Candlestick
    )
}

/// bar + color 缺省堆叠多系列 y 域（单源——布局刻度与 chart scale 两侧
/// 同消费，禁散落副本）。
///
/// 堆叠域 = 类目内系列值累加的包络：正值上堆、负值下堆（d3/VL
/// stack="zero" 语义），返回 (域下界, 域上界)。非堆叠形态返回 None：
/// bar 族外 mark / 无 color 编码 / 显式 `bar-mode: group` / 同类目单系列
/// （累加和退化为原始值域）。
pub(crate) fn bar_stack_domain_range(
    spec: &ChartSpec,
    data: &deneb_core::DataTable,
    field: &Field,
    is_horizontal: bool,
) -> Option<(f64, f64)> {
    if is_horizontal || spec.mark != Mark::Bar || matches!(spec.bar_mode, Some(BarMode::Group)) {
        return None;
    }
    // 仅 y 字段消费（x 字段走类目带,无堆叠语义）
    let y_field = spec.encoding.y.as_ref()?;
    if y_field.name != field.name {
        return None;
    }
    let color_field = spec.encoding.color.as_ref()?;
    let y_column = data.get_column(&y_field.name)?;
    let x_column = data.get_column(&spec.encoding.x.as_ref()?.name)?;
    let color_column = data.get_column(&color_field.name)?;

    // 系列数 ≥2 才有堆叠形态（单系列类目 = 原始值域）
    let mut distinct = std::collections::HashSet::new();
    for value in &color_column.values {
        if let Some(text) = value.as_text() {
            distinct.insert(text.to_string());
            if distinct.len() > 1 {
                break;
            }
        }
    }
    if distinct.len() < 2 {
        return None;
    }

    // 类目累加(跨系列求和):正值/负值双池(d3 stack 语义——正值上堆定
    // 域上界,负值下堆定域下界)
    let mut pos: std::collections::HashMap<String, f64> = std::collections::HashMap::new();
    let mut neg: std::collections::HashMap<String, f64> = std::collections::HashMap::new();
    for row in 0..data.row_count() {
        let Some(x) = x_column.get(row).and_then(|v| v.as_text()) else {
            continue;
        };
        let Some(v) = y_column.get(row).and_then(|v| v.as_numeric()) else {
            continue;
        };
        let key = x.to_string();
        if v >= 0.0 {
            *pos.entry(key.clone()).or_insert(0.0) += v;
        } else {
            *neg.entry(key).or_insert(0.0) += v;
        }
    }
    let max_pos = pos.values().fold(0.0f64, |acc: f64, &v| acc.max(v));
    let min_neg = neg.values().fold(0.0f64, |acc: f64, &v| acc.min(v));
    Some((min_neg, max_pos))
}

/// 计算布局
pub fn compute_layout<T: crate::theme::Theme>(
    spec: &ChartSpec,
    theme: &T,
    data: &deneb_core::DataTable,
) -> LayoutResult {
    // v5 per-chart 边距覆盖(spec.margin > 主题 margin — sparkline 极小边距
    // 不被主题默认 30/20/40/50 吃掉)
    let mut padding = effective_margin(spec, theme);
    // v6 parts.legend.position：显式左/右/下方图例需要留出对应边带空间。
    if let Some(position) = spec
        .parts
        .as_ref()
        .and_then(|p| p.legend.as_ref())
        .and_then(|l| l.position.as_deref())
    {
        let mut series_count = spec
            .encoding
            .color
            .as_ref()
            .and_then(|f| data.get_column(&f.name))
            .map(|c| {
                let mut labels: Vec<String> = Vec::new();
                for v in &c.values {
                    if let Some(text) = v.as_text() {
                        if !labels.iter().any(|l| l == text) {
                            labels.push(text.to_string());
                        }
                    }
                }
                labels.len()
            })
            .unwrap_or(1)
            + spec.layers.len();
        if spec.encoding.color.is_some() && spec.layers.is_empty() {
            series_count += spec.hidden_series.len();
        }
        if spec.legend_visible(series_count) {
            let max_rows = spec
                .parts
                .as_ref()
                .and_then(|p| p.legend.as_ref())
                .and_then(|l| l.max_rows)
                .unwrap_or(1)
                .clamp(1, 6);
            let extra = (max_rows.saturating_sub(1) as f64) * 18.0;
            match position {
                "left" => padding.left = padding.left.max(112.0),
                "right" => padding.right = padding.right.max(112.0),
                "bottom" => padding.bottom = padding.bottom.max(76.0) + extra,
                _ => padding.top += extra,
            }
        }
    }
    // 复合层右轴：右轴刻度/标题需要右侧留白（图例右置已留更大值时保持）
    if spec.layers.iter().any(|l| l.is_right_axis()) {
        let has_title = spec.layers.iter().any(|l| {
            l.is_right_axis()
                && l.axis
                    .as_ref()
                    .and_then(|a| a.title.as_deref())
                    .is_some_and(|t| !t.is_empty())
        });
        padding.right = padding.right.max(if has_title { 76.0 } else { 56.0 });
    }
    // dataZoom 滑块条带留白（底部 x / 右侧 y；滑块贴图表底/右缘绘制）
    let dz_x = spec
        .data_zoom
        .iter()
        .find(|d| d.show && d.axis == crate::spec::DataZoomAxis::X)
        .map(|d| d.effective_size() + 16.0);
    let dz_y = spec
        .data_zoom
        .iter()
        .find(|d| d.show && d.axis == crate::spec::DataZoomAxis::Y)
        .map(|d| d.effective_size() + 16.0);
    if let Some(extra) = dz_x {
        padding.bottom += extra;
    }
    if let Some(extra) = dz_y {
        padding.right += extra;
    }

    // 计算绘图区域
    let plot_area = PlotArea {
        x: padding.left,
        y: padding.top,
        width: spec.width - padding.horizontal(),
        height: spec.height - padding.vertical(),
    };

    // 轴配置解析（v5 样式面）：position 决定轴线落点（右轴/顶轴），
    // show=false 透传给 AxisLayout.show，format 为刻度标签模板。
    let (x_style, y_style) = match &spec.axis_config {
        Some(cfg) => (cfg.x.as_ref(), cfg.y.as_ref()),
        None => (None, None),
    };

    let x_orientation = x_style
        .and_then(|s| s.position)
        .map(|p| match p {
            AxisPosition::Left => Orientation::Left,
            AxisPosition::Right => Orientation::Right,
            AxisPosition::Top => Orientation::Top,
            AxisPosition::Bottom => Orientation::Bottom,
        })
        .unwrap_or(Orientation::Bottom);
    let y_orientation = y_style
        .and_then(|s| s.position)
        .map(|p| match p {
            AxisPosition::Left => Orientation::Left,
            AxisPosition::Right => Orientation::Right,
            AxisPosition::Top => Orientation::Top,
            AxisPosition::Bottom => Orientation::Bottom,
        })
        .unwrap_or(Orientation::Left);

    // 计算 X 轴布局（值域策略仅 y 轴消费——x 传 None 保持精确数据域）
    let x_axis = spec.encoding.x.as_ref().and_then(|x_field| {
        compute_axis_layout::<T>(
            spec,
            x_field,
            data,
            &plot_area,
            x_orientation,
            true,
            theme,
            false,
            None,
            x_style,
        )
    });

    // 计算 Y 轴布局
    // Bar/Histogram/Waterfall/Area 的 Y 轴必须包含 0（长度编码 mark：柱高/
    // 面积填充自 0 基线起量，截断轴会误导且 scale 两侧域失配——area
    // 域含 0 钳制后布局刻度侧必须同构，否则刻度域 (min,max) 与填充域
    // (0,max) 错位）
    let y_include_zero = matches!(
        spec.mark,
        Mark::Bar | Mark::Histogram | Mark::Waterfall | Mark::Area
    );
    // v5 nice-domain 面：值域策略覆盖全部主值轴 mark 族
    // （y_domain_policy_mark 闭集 = chart 侧 resolve_y_domain_max 消费者）——
    // 刻度与 scale 必须同策略，闭集外 marks（pie/radar/heatmap 等）scale
    // 未接策略，这里同样不传，保持精确域一致性。
    let y_domain_style = if y_domain_policy_mark(&spec.mark) {
        y_style
    } else {
        None
    };
    let y_axis = spec
        .encoding
        .y
        .as_ref()
        .and_then(|y_field| {
            compute_axis_layout::<T>(
                spec,
                y_field,
                data,
                &plot_area,
                y_orientation,
                false,
                theme,
                y_include_zero,
                y_domain_style,
                y_style,
            )
        })
        .or_else(|| {
            let has_y_column = spec
                .encoding
                .y
                .as_ref()
                .is_some_and(|f| !f.name.is_empty() && data.get_column(&f.name).is_some());
            if spec.mark == Mark::Candlestick && !has_y_column {
                compute_candlestick_y_axis(spec, data, &plot_area, y_style, y_orientation)
            } else {
                None
            }
        });

    // show / format 后处理（刻度几何不变，仅轴件可见性与标签文案）
    let x_axis = x_axis.map(|mut ax| {
        if let Some(style) = x_style {
            ax.apply_axis_style(style);
        }
        ax
    });
    let y_axis = y_axis.map(|mut ax| {
        if let Some(style) = y_style {
            ax.apply_axis_style(style);
        }
        ax
    });

    LayoutResult {
        plot_area,
        x_axis,
        y_axis,
    }
}

/// 像素坐标上的轴线落点（按方向取绘图区对应边缘）
fn axis_pixel_position(orientation: Orientation, plot_area: &PlotArea) -> f64 {
    match orientation {
        Orientation::Left => plot_area.x,
        Orientation::Right => plot_area.x + plot_area.width,
        Orientation::Top => plot_area.y,
        Orientation::Bottom => plot_area.y + plot_area.height,
    }
}

/// K 线无 encoding.y（OHLC 语义）时由四通道高低点生成价格 Y 轴刻度。
fn compute_candlestick_y_axis(
    spec: &ChartSpec,
    data: &deneb_core::DataTable,
    plot_area: &PlotArea,
    style: Option<&crate::spec::AxisStyle>,
    orientation: Orientation,
) -> Option<AxisLayout> {
    let mut lo = f64::INFINITY;
    let mut hi = f64::NEG_INFINITY;
    for field in [
        spec.encoding.open.as_ref(),
        spec.encoding.high.as_ref(),
        spec.encoding.low.as_ref(),
        spec.encoding.close.as_ref(),
    ]
    .into_iter()
    .flatten()
    {
        if let Some(col) = data.get_column(&field.name) {
            for v in &col.values {
                if let Some(n) = v.as_numeric().filter(|n| n.is_finite()) {
                    lo = lo.min(n);
                    hi = hi.max(n);
                }
            }
        }
    }
    if !lo.is_finite() || !hi.is_finite() {
        return None;
    }
    let (mut min, mut max) = (lo, hi);
    if let Some((omin, omax)) = spec.y_domain_override {
        min = omin;
        max = omax;
    } else {
        max = apply_y_domain_policy(style, max);
    }
    if !(max > min) {
        max = min + 1.0;
    }
    let max_ticks = if let Some(count) = style.and_then(|s| s.tick_count) {
        (count as usize).clamp(2, 20)
    } else {
        (plot_area.height / 30.0) as usize
    };
    let max_ticks = max_ticks.clamp(2, 20);
    let (mut ticks, labels) = TickCalculator::calculate_linear_ticks(min, max, max_ticks);
    ticks.retain(|&t| t <= max + max.abs() * 1e-9);
    let scale = LinearScale::new(min, max, plot_area.y + plot_area.height, plot_area.y);
    let positions: Vec<f64> = ticks.iter().map(|&t| scale.map(t)).collect();
    Some(AxisLayout::new(
        orientation,
        axis_pixel_position(orientation, plot_area),
        positions,
        ticks,
        labels,
    ))
}

/// 计算轴布局
///
/// `domain_style`：值域策略来源（v5 nice-domain 面——仅 y 轴传轴样式，
/// x 传 None 保持精确数据域）。策略消费 [`apply_y_domain_policy`] 单源。
#[allow(clippy::too_many_arguments)]
#[allow(clippy::too_many_arguments)]
fn compute_axis_layout<T: crate::theme::Theme>(
    spec: &ChartSpec,
    field: &Field,
    data: &deneb_core::DataTable,
    plot_area: &PlotArea,
    orientation: Orientation,
    is_horizontal: bool,
    _theme: &T,
    include_zero: bool,
    domain_style: Option<&crate::spec::AxisStyle>,
    visual_style: Option<&crate::spec::AxisStyle>,
) -> Option<AxisLayout> {
    // 从数据中获取列
    let column = data.get_column(&field.name)?;

    if column.is_empty() {
        return None;
    }

    // 计算刻度
    let (tick_positions, tick_values, tick_labels) = match field.data_type {
        deneb_core::DataType::Quantitative => {
            if let Some((min, max)) = get_numeric_range(column) {
                // 共享域覆盖（复合层编排）：刻度域与各层 scale 同源
                let (mut min, mut max) = if let Some((omin, omax)) = spec.y_domain_override {
                    (omin, omax)
                } else {
                    // Bar chart Y 轴必须包含 0，避免误导性截断
                    let mut min = if include_zero { min.min(0.0) } else { min };
                    let mut max = if include_zero { max.max(0.0) } else { max };
                    // v5 nice-domain 面：域上界策略（显式 max / nice 档位）
                    max = apply_y_domain_policy(domain_style, max);
                    // bar + color 缺省堆叠：刻度域消费类目累加和（与 chart
                    // scale 同一单源 bar_stack_domain_range,禁只改一侧）
                    if spec.y_domain_override.is_none() {
                        if let Some((stacked_min, stacked_max)) =
                            bar_stack_domain_range(spec, data, field, is_horizontal)
                        {
                            min = min.min(stacked_min);
                            max = apply_y_domain_policy(domain_style, stacked_max);
                        }
                    }
                    (min, max)
                };
                // v5 axis.values 面（Vega-Lite axis.values）：显式刻度值
                // 列表取代 nice 刻度梯；值域扩至覆盖声明值（域不裁刻度—
                // 声明值越出数据域时域随声明扩）
                let declared = domain_style
                    .and_then(|s| s.values.as_ref())
                    .filter(|v| !v.is_empty())
                    .map(|v| {
                        let mut vs = v.clone();
                        vs.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
                        vs.dedup_by(|a, b| (*a - *b).abs() < 1e-12);
                        vs
                    });
                if let Some(values) = declared {
                    for &v in &values {
                        min = min.min(v);
                        max = max.max(v);
                    }
                    let scale = if is_horizontal {
                        LinearScale::new(min, max, plot_area.x, plot_area.x + plot_area.width)
                    } else {
                        LinearScale::new(min, max, plot_area.y + plot_area.height, plot_area.y)
                    };
                    let labels: Vec<String> = values
                        .iter()
                        .map(|&v| TickCalculator::format_number(v))
                        .collect();
                    let positions: Vec<f64> = values.iter().map(|&v| scale.map(v)).collect();
                    (positions, values, labels)
                } else {
                    let max_ticks = if let Some(count) = visual_style.and_then(|s| s.tick_count) {
                        (count as usize).clamp(2, 20)
                    } else if is_horizontal {
                        (plot_area.width / 50.0) as usize
                    } else {
                        (plot_area.height / 30.0) as usize
                    };
                    let max_ticks = max_ticks.clamp(2, 20);
                    let (mut ticks, labels) =
                        TickCalculator::calculate_linear_ticks(min, max, max_ticks);
                    // 显式值域上界（axis.max 声明）时刻度钳制在域内——越域刻度
                    // 外插出绘图区（max=14500 声明产生 y<plot 顶的 15000 刻度）
                    let domain_cap = max;
                    ticks.retain(|&t| t <= domain_cap + domain_cap.abs() * 1e-9);
                    // 映射到像素空间
                    let scale = if is_horizontal {
                        LinearScale::new(min, max, plot_area.x, plot_area.x + plot_area.width)
                    } else {
                        LinearScale::new(min, max, plot_area.y + plot_area.height, plot_area.y)
                    };

                    let positions: Vec<f64> = ticks.iter().map(|&v| scale.map(v)).collect();
                    (positions, ticks, labels)
                }
            } else {
                return None;
            }
        }
        deneb_core::DataType::Temporal if crate::chart::shared::categorical_x_mark(&spec.mark) => {
            // 类别型新闻/K 线等日期列：JSON/CSV 会把 ISO 日期解析成 Timestamp，
            // 但图形以等宽类目带排布；轴刻度必须同用 BandScale + 日期标签，
            // 否则时间轴刻度与烛台/柱中心错位。
            let mut seen = std::collections::HashSet::new();
            let mut entries: Vec<(String, Option<f64>)> = Vec::new();
            for v in &column.values {
                let Some(cat) = crate::chart::shared::category_text(v) else {
                    continue;
                };
                if seen.insert(cat.clone()) {
                    entries.push((cat, v.as_timestamp()));
                }
            }
            if entries.is_empty() {
                return None;
            }
            let categories: Vec<String> = entries.iter().map(|(c, _)| c.clone()).collect();
            let (range_min, range_max) = if is_horizontal {
                (plot_area.x, plot_area.x + plot_area.width)
            } else {
                (plot_area.y, plot_area.y + plot_area.height)
            };
            let scale = BandScale::new(categories.clone(), range_min, range_max, 0.1);
            let n = categories.len();
            let max_ticks = if let Some(count) = visual_style.and_then(|s| s.tick_count) {
                (count as usize).clamp(2, 12)
            } else if is_horizontal {
                (plot_area.width / 80.0) as usize
            } else {
                (plot_area.height / 40.0) as usize
            };
            let max_ticks = max_ticks.clamp(2, 12);
            let indices: Vec<usize> = if n <= max_ticks {
                (0..n).collect()
            } else {
                (0..max_ticks)
                    .map(|i| i * (n - 1) / (max_ticks - 1))
                    .collect()
            };
            let positions: Vec<f64> = indices
                .iter()
                .map(|&i| scale.band_center(&categories[i]).unwrap_or(0.0))
                .collect();
            let pattern = visual_style.and_then(|s| s.time_format.as_deref());
            let labels: Vec<String> = indices
                .iter()
                .map(|&i| match (pattern, entries[i].1) {
                    (Some(p), Some(ts)) => format_timestamp_pattern(ts, p),
                    _ => entries[i].0.clone(),
                })
                .collect();
            let tick_values: Vec<f64> = (0..labels.len()).map(|i| i as f64).collect();
            (positions, tick_values, labels)
        }
        deneb_core::DataType::Temporal => {
            if let Some((min, max)) = get_numeric_range(column) {
                let max_ticks = if let Some(count) = visual_style.and_then(|s| s.tick_count) {
                    (count as usize).clamp(2, 12)
                } else if is_horizontal {
                    (plot_area.width / 80.0) as usize
                } else {
                    (plot_area.height / 40.0) as usize
                };
                let max_ticks = max_ticks.clamp(2, 12);
                let (mut ticks, mut labels) =
                    TickCalculator::calculate_time_ticks(min, max, max_ticks);
                if let Some(pattern) = visual_style.and_then(|s| s.time_format.as_deref()) {
                    labels = ticks
                        .iter()
                        .map(|t| format_timestamp_pattern(*t, pattern))
                        .collect();
                    let _ = &mut ticks;
                }

                // 映射到像素空间
                let scale = if is_horizontal {
                    TimeScale::new(min, max, plot_area.x, plot_area.x + plot_area.width)
                } else {
                    TimeScale::new(min, max, plot_area.y + plot_area.height, plot_area.y)
                };

                let positions: Vec<f64> = ticks.iter().map(|&v| scale.map(v)).collect();
                (positions, ticks, labels)
            } else {
                return None;
            }
        }
        deneb_core::DataType::Nominal | deneb_core::DataType::Ordinal => {
            // 获取唯一类别(保持数据首现顺序 — 确定性:HashSet 随机序会导致
            // 跨渲染刻度标签洗牌,同 bar.rs 修过的 bug)
            let mut seen = std::collections::HashSet::new();
            let categories: Vec<String> = column
                .values
                .iter()
                .filter_map(|v| v.as_text().map(|s| s.to_string()))
                .filter(|s| seen.insert(s.clone()))
                .collect();

            if categories.is_empty() {
                return None;
            }

            let (_ticks, labels) = TickCalculator::calculate_discrete_ticks(&categories);

            // 使用 BandScale 映射到像素空间(padding 不移动带心,刻度中心
            // 与 bar 带心恒一致;bar 带宽走 axis.band-padding 面)
            let scale = BandScale::new(
                categories.clone(),
                if is_horizontal {
                    plot_area.x
                } else {
                    plot_area.y
                },
                if is_horizontal {
                    plot_area.x + plot_area.width
                } else {
                    plot_area.y + plot_area.height
                },
                0.1,
            );

            let positions: Vec<f64> = categories
                .iter()
                .map(|cat| scale.band_center(cat).unwrap_or(0.0))
                .collect();

            let tick_values: Vec<f64> = (0..labels.len()).map(|i| i as f64).collect();
            (positions, tick_values, labels)
        }
    };

    // 计算轴线位置
    let position = axis_pixel_position(orientation, plot_area);

    Some(AxisLayout::new(
        orientation,
        position,
        tick_positions,
        tick_values,
        tick_labels,
    ))
}

impl AxisLayout {
    /// 应用 v5 轴配置（show 可见性 + format 模板 + number-format 数值格式
    /// + title 标题面）
    ///
    /// 标签组合单点：`number-format`（d3-format 子集）渲染刻度原始值，
    /// `format` 模板以前后缀包裹——`标签 = 模板.replace("{}", 数值渲染)`，
    /// 两面正交、各自可缺省（模板缺省直用数值渲染 / 数值格式缺省沿用
    /// 既有标签文案；tick_values 缺位时安全回落既有文案）。
    fn apply_axis_style(&mut self, style: &crate::spec::AxisStyle) {
        if let Some(show) = style.show {
            self.show = show;
        }
        if let Some(number_format) = &style.number_format {
            // 非法说明符回落既有标签（渲染层零 panic——闭文法校验在上游,
            // 但 wasm 直连面仍可能送达任意串）
            if parse_spec(number_format).is_some() {
                self.tick_labels = self
                    .tick_values
                    .iter()
                    .zip(self.tick_labels.iter())
                    .map(|(&value, fallback)| {
                        format_with_spec(value, number_format).unwrap_or(fallback.clone())
                    })
                    .collect();
            }
        }
        if let Some(format) = &style.format {
            self.tick_labels = self
                .tick_labels
                .iter()
                .map(|label| format.replace("{}", label))
                .collect();
        }
        if let Some(unit) = style.unit.as_deref().filter(|u| !u.is_empty()) {
            self.tick_labels = self
                .tick_labels
                .iter()
                .map(|label| format!("{label}{unit}"))
                .collect();
        }
        if let Some(rotate) = style.label_rotate.filter(|r| r.is_finite()) {
            self.label_rotate = Some(rotate);
        }
    }
}

/// `%Y/%m/%d/%H/%M/%S/%%` 时间格式（UTC；deneb 无 chrono 依赖）
pub fn format_timestamp_pattern(timestamp: f64, pattern: &str) -> String {
    let total = timestamp.floor() as i64;
    let days = total.div_euclid(86_400);
    let secs = total.rem_euclid(86_400);
    let (year, month, day) = civil_from_days(days);
    let hour = secs / 3600;
    let minute = (secs % 3600) / 60;
    let second = secs % 60;
    let mut out = String::new();
    let mut chars = pattern.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '%' {
            match chars.next() {
                Some('Y') => out.push_str(&format!("{year:04}")),
                Some('m') => out.push_str(&format!("{month:02}")),
                Some('d') => out.push_str(&format!("{day:02}")),
                Some('H') => out.push_str(&format!("{hour:02}")),
                Some('M') => out.push_str(&format!("{minute:02}")),
                Some('S') => out.push_str(&format!("{second:02}")),
                Some('%') => out.push('%'),
                Some(other) => {
                    out.push('%');
                    out.push(other);
                }
                None => out.push('%'),
            }
        } else {
            out.push(c);
        }
    }
    out
}

/// 天数 → (year, month, day)（Howard Hinnant civil_from_days）
fn civil_from_days(days: i64) -> (i64, i64, i64) {
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let mut y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = mp + if mp < 10 { 3 } else { -9 };
    if m <= 2 {
        y += 1;
    }
    (y, m, d)
}

/// 获取数值列的范围
fn get_numeric_range(column: &deneb_core::Column) -> Option<(f64, f64)> {
    let mut min: Option<f64> = None;
    let mut max: Option<f64> = None;

    for value in &column.values {
        if let Some(num) = value.as_numeric() {
            min = Some(min.map_or(num, |m: f64| m.min(num)));
            max = Some(max.map_or(num, |m: f64| m.max(num)));
        } else if let Some(ts) = value.as_timestamp() {
            min = Some(min.map_or(ts, |m: f64| m.min(ts)));
            max = Some(max.map_or(ts, |m: f64| m.max(ts)));
        }
    }

    match (min, max) {
        (Some(min), Some(max)) => Some((min, max)),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::spec::{Encoding, Mark};
    use crate::theme::Margin;
    use deneb_core::{Column, DataType, FieldValue, LayerKind};

    #[test]
    fn test_margin() {
        let margin = Margin::new(10.0, 20.0, 30.0, 40.0);
        assert_eq!(margin.horizontal(), 60.0);
        assert_eq!(margin.vertical(), 40.0);
    }

    #[test]
    fn test_tick_calculate_linear_ticks_basic() {
        let (ticks, labels) = TickCalculator::calculate_linear_ticks(0.0, 100.0, 5);
        assert_eq!(ticks, vec![0.0, 20.0, 40.0, 60.0, 80.0, 100.0]);
        assert_eq!(labels, vec!["0", "20", "40", "60", "80", "100"]);
    }

    #[test]
    fn test_tick_calculate_linear_ticks_small_range() {
        let (ticks, labels) = TickCalculator::calculate_linear_ticks(0.001, 0.009, 5);
        // 应该选择 0.002 作为步长
        assert_eq!(ticks, vec![0.0, 0.002, 0.004, 0.006, 0.008, 0.01]);
        assert!(labels[1].contains("002") || labels[1] == "0.002");
    }

    #[test]
    fn test_tick_calculate_linear_ticks_negative() {
        let (ticks, _labels) = TickCalculator::calculate_linear_ticks(-50.0, 50.0, 5);
        // 范围 100，要求 5 个刻度，步长约为 20
        // 从 -60 开始（对齐到 20 的倍数）
        assert_eq!(ticks, vec![-60.0, -40.0, -20.0, 0.0, 20.0, 40.0, 60.0]);
    }

    #[test]
    fn test_tick_calculate_linear_ticks_invalid_range() {
        let (ticks, labels) = TickCalculator::calculate_linear_ticks(100.0, 100.0, 5);
        assert_eq!(ticks, vec![100.0]);
        assert_eq!(labels, vec!["100"]);
    }

    #[test]
    fn test_tick_format_number() {
        assert_eq!(TickCalculator::format_number(42.0), "42");
        assert_eq!(TickCalculator::format_number(3.14159), "3.14");
        assert_eq!(TickCalculator::format_number(0.0001234), "0.000123");
        assert_eq!(TickCalculator::format_number(1000000.0), "1000000");
    }

    #[test]
    fn test_tick_calculate_discrete_ticks() {
        let categories = vec!["A".to_string(), "B".to_string(), "C".to_string()];
        let (ticks, labels) = TickCalculator::calculate_discrete_ticks(&categories);
        assert_eq!(ticks, vec![0.0, 1.0, 2.0]);
        assert_eq!(labels, categories);
    }

    #[test]
    fn test_compute_layout_basic() {
        let theme = crate::theme::DefaultTheme;
        let spec = ChartSpec::builder()
            .mark(Mark::Line)
            .encoding(
                Encoding::new()
                    .x(crate::spec::Field::quantitative("x"))
                    .y(crate::spec::Field::quantitative("y")),
            )
            .width(800.0)
            .height(400.0)
            .build()
            .unwrap();

        let data = deneb_core::DataTable::with_columns(vec![
            Column::new(
                "x",
                DataType::Quantitative,
                vec![
                    FieldValue::Numeric(0.0),
                    FieldValue::Numeric(50.0),
                    FieldValue::Numeric(100.0),
                ],
            ),
            Column::new(
                "y",
                DataType::Quantitative,
                vec![
                    FieldValue::Numeric(0.0),
                    FieldValue::Numeric(50.0),
                    FieldValue::Numeric(100.0),
                ],
            ),
        ]);

        let layout = compute_layout(&spec, &theme, &data);

        // 验证绘图区域
        assert_eq!(layout.plot_area.x, 50.0); // left padding
        assert_eq!(layout.plot_area.y, 30.0); // top padding
        assert_eq!(layout.plot_area.width, 730.0); // 800 - 50 - 20
        assert_eq!(layout.plot_area.height, 330.0); // 400 - 30 - 40

        // 验证轴存在
        assert!(layout.x_axis.is_some());
        assert!(layout.y_axis.is_some());

        // 验证 X 轴
        let x_axis = layout.x_axis.unwrap();
        assert_eq!(x_axis.orientation, Orientation::Bottom);
        assert_eq!(x_axis.position, 360.0); // 30 + 330

        // 验证 Y 轴
        let y_axis = layout.y_axis.unwrap();
        assert_eq!(y_axis.orientation, Orientation::Left);
        assert_eq!(y_axis.position, 50.0);
    }

    #[test]
    fn test_get_numeric_range() {
        let column = Column::new(
            "value",
            DataType::Quantitative,
            vec![
                FieldValue::Numeric(10.0),
                FieldValue::Numeric(20.0),
                FieldValue::Numeric(15.0),
            ],
        );

        let range = get_numeric_range(&column);
        assert_eq!(range, Some((10.0, 20.0)));
    }

    #[test]
    fn test_get_numeric_range_with_nulls() {
        let column = Column::new(
            "value",
            DataType::Quantitative,
            vec![
                FieldValue::Numeric(10.0),
                FieldValue::Null,
                FieldValue::Numeric(20.0),
            ],
        );

        let range = get_numeric_range(&column);
        assert_eq!(range, Some((10.0, 20.0)));
    }

    #[test]
    fn test_get_numeric_range_empty() {
        let column = Column::new("value", DataType::Quantitative, vec![]);
        let range = get_numeric_range(&column);
        assert!(range.is_none());
    }

    #[test]
    fn test_get_numeric_range_timestamp() {
        let column = Column::new(
            "time",
            DataType::Temporal,
            vec![FieldValue::Timestamp(1000.0), FieldValue::Timestamp(2000.0)],
        );

        let range = get_numeric_range(&column);
        assert_eq!(range, Some((1000.0, 2000.0)));
    }

    #[test]
    fn test_layout_result_clone() {
        let layout = LayoutResult {
            plot_area: PlotArea {
                x: 10.0,
                y: 20.0,
                width: 100.0,
                height: 200.0,
            },
            x_axis: None,
            y_axis: None,
        };

        let layout2 = layout.clone();
        assert_eq!(layout.plot_area, layout2.plot_area);
    }

    // ---- v5 轴配置:position / show / format ----

    fn axis_test_data() -> deneb_core::DataTable {
        deneb_core::DataTable::with_columns(vec![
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
                    FieldValue::Numeric(10.0),
                    FieldValue::Numeric(20.0),
                    FieldValue::Numeric(15.0),
                ],
            ),
        ])
    }

    fn axis_test_spec(axis_config: Option<crate::spec::AxisConfig>) -> ChartSpec {
        let mut builder = ChartSpec::builder()
            .mark(Mark::Line)
            .encoding(
                crate::spec::Encoding::new()
                    .x(crate::spec::Field::quantitative("x"))
                    .y(crate::spec::Field::quantitative("y")),
            )
            .width(400.0)
            .height(300.0);
        if let Some(cfg) = axis_config {
            builder = builder.axis_config(cfg);
        }
        builder.build().unwrap()
    }

    #[test]
    fn test_axis_config_y_right_position() {
        let spec = axis_test_spec(Some(crate::spec::AxisConfig {
            x: None,
            y: Some(crate::spec::AxisStyle {
                show: None,
                position: Some(AxisPosition::Right),
                format: None,
                max: None,
                nice: None,
                number_format: None,
                title: None,
                band_padding: None,
                values: None,
                group_padding: None,
                tick_count: None,
                label_rotate: None,
                time_format: None,
                unit: None,
            }),
            grid: None,
        }));
        let theme = crate::theme::DefaultTheme;
        let data = axis_test_data();

        let layout = compute_layout(&spec, &theme, &data);
        let y_axis = layout.y_axis.unwrap();
        assert_eq!(y_axis.orientation, Orientation::Right);
        assert_eq!(y_axis.position, layout.plot_area.x + layout.plot_area.width);
        // 缺省 x 轴不受影响
        assert_eq!(layout.x_axis.unwrap().orientation, Orientation::Bottom);
    }

    #[test]
    fn test_axis_config_x_top_position() {
        let spec = axis_test_spec(Some(crate::spec::AxisConfig {
            x: Some(crate::spec::AxisStyle {
                show: None,
                position: Some(AxisPosition::Top),
                format: None,
                max: None,
                nice: None,
                number_format: None,
                title: None,
                band_padding: None,
                values: None,
                group_padding: None,
                tick_count: None,
                label_rotate: None,
                time_format: None,
                unit: None,
            }),
            y: None,
            grid: None,
        }));
        let theme = crate::theme::DefaultTheme;
        let data = axis_test_data();

        let layout = compute_layout(&spec, &theme, &data);
        let x_axis = layout.x_axis.unwrap();
        assert_eq!(x_axis.orientation, Orientation::Top);
        assert_eq!(x_axis.position, layout.plot_area.y);
        assert_eq!(layout.y_axis.unwrap().orientation, Orientation::Left);
    }

    #[test]
    fn test_axis_config_show_false_flags_layout() {
        let spec = axis_test_spec(Some(crate::spec::AxisConfig {
            x: Some(crate::spec::AxisStyle {
                show: Some(false),
                position: None,
                format: None,
                max: None,
                nice: None,
                number_format: None,
                title: None,
                band_padding: None,
                values: None,
                group_padding: None,
                tick_count: None,
                label_rotate: None,
                time_format: None,
                unit: None,
            }),
            y: None,
            grid: None,
        }));
        let theme = crate::theme::DefaultTheme;
        let data = axis_test_data();

        let layout = compute_layout(&spec, &theme, &data);
        // 轴件隐藏但 tick 几何保留(grid 消费)
        let x_axis = layout.x_axis.unwrap();
        assert!(!x_axis.show);
        assert!(!x_axis.tick_positions.is_empty());
    }

    #[test]
    fn test_axis_config_format_template() {
        let spec = axis_test_spec(Some(crate::spec::AxisConfig {
            x: None,
            y: Some(crate::spec::AxisStyle {
                show: None,
                position: None,
                format: Some("{} KPA".to_string()),
                max: None,
                nice: None,
                number_format: None,
                title: None,
                band_padding: None,
                values: None,
                group_padding: None,
                tick_count: None,
                label_rotate: None,
                time_format: None,
                unit: None,
            }),
            grid: None,
        }));
        let theme = crate::theme::DefaultTheme;
        let data = axis_test_data();

        let layout = compute_layout(&spec, &theme, &data);
        let y_axis = layout.y_axis.unwrap();
        assert!(y_axis.tick_labels.iter().all(|l| l.ends_with(" KPA")));
        assert!(y_axis.tick_labels.iter().any(|l| l == "20 KPA"));
    }

    #[test]
    fn test_axis_config_absent_defaults() {
        let spec = axis_test_spec(None);
        let theme = crate::theme::DefaultTheme;
        let data = axis_test_data();

        let layout = compute_layout(&spec, &theme, &data);
        assert_eq!(
            layout.x_axis.as_ref().unwrap().orientation,
            Orientation::Bottom
        );
        assert_eq!(
            layout.y_axis.as_ref().unwrap().orientation,
            Orientation::Left
        );
        assert!(layout.x_axis.as_ref().unwrap().show);
    }

    // ---- v5:y 轴 nice-domain 值域策略单源 ----

    #[test]
    fn test_y_domain_policy_ladder_and_headroom_fallback() {
        // 缺省(无轴样式)nice 开:档位向上取整
        assert_eq!(apply_y_domain_policy(None, 580.0), 600.0); // 档位 100
        assert_eq!(apply_y_domain_policy(None, 45.0), 50.0); // 档位 10
        assert_eq!(apply_y_domain_policy(None, 11835.0), 12000.0); // 档位 2000
                                                                   // 恰在档位上(无 headroom)→ ×1.1 兜底
        assert!((apply_y_domain_policy(None, 500.0) - 550.0).abs() < 1e-9);
        assert!((apply_y_domain_policy(None, 20.0) - 22.0).abs() < 1e-9);
        // 非正/非有限原样返回
        assert_eq!(apply_y_domain_policy(None, 0.0), 0.0);
        assert_eq!(apply_y_domain_policy(None, -5.0), -5.0);
        assert!(
            apply_y_domain_policy(None, f64::NAN).is_nan(),
            "NaN 原样返回"
        );
    }

    #[test]
    fn test_y_domain_policy_explicit_max_and_nice_off() {
        use crate::spec::AxisStyle;
        // 显式 max 优先于 nice(声明 > 数据 max 也原样生效)
        let explicit = AxisStyle {
            max: Some(120.0),
            ..Default::default()
        };
        assert_eq!(apply_y_domain_policy(Some(&explicit), 200.0), 120.0);
        assert_eq!(apply_y_domain_policy(Some(&explicit), 90.0), 120.0);
        // 非有限 max 被忽略 → nice 兜底
        let bad_max = AxisStyle {
            max: Some(f64::INFINITY),
            ..Default::default()
        };
        assert_eq!(apply_y_domain_policy(Some(&bad_max), 45.0), 50.0);
        // nice = false → 精确数据 max(v5 前行为)
        let exact = AxisStyle {
            nice: Some(false),
            ..Default::default()
        };
        assert_eq!(apply_y_domain_policy(Some(&exact), 45.0), 45.0);
        // nice=false 时显式 max 仍生效(优先级:显式 max > nice 开关)
        let both = AxisStyle {
            max: Some(60.0),
            nice: Some(false),
            ..Default::default()
        };
        assert_eq!(apply_y_domain_policy(Some(&both), 45.0), 60.0);
    }

    #[test]
    fn test_resolve_y_domain_max_reads_y_axis_only() {
        use crate::spec::{AxisConfig, AxisStyle};
        // x 轴声明的 max 不影响 y 域策略;y 无声明 → 缺省 nice
        let spec = ChartSpec::builder()
            .mark(Mark::Bar)
            .encoding(
                crate::spec::Encoding::new()
                    .x(crate::spec::Field::quantitative("x"))
                    .y(crate::spec::Field::quantitative("y")),
            )
            .width(400.0)
            .height(300.0)
            .axis_config(AxisConfig {
                x: Some(AxisStyle {
                    max: Some(3.0),
                    ..Default::default()
                }),
                y: None,
                grid: None,
            })
            .build()
            .unwrap();
        assert!((resolve_y_domain_max(&spec, 20.0) - 22.0).abs() < 1e-9);
        // y 声明 max → 覆盖
        let spec = ChartSpec::builder()
            .mark(Mark::Bar)
            .encoding(
                crate::spec::Encoding::new()
                    .x(crate::spec::Field::quantitative("x"))
                    .y(crate::spec::Field::quantitative("y")),
            )
            .width(400.0)
            .height(300.0)
            .axis_config(AxisConfig {
                x: None,
                y: Some(AxisStyle {
                    max: Some(80.0),
                    ..Default::default()
                }),
                grid: None,
            })
            .build()
            .unwrap();
        assert_eq!(resolve_y_domain_max(&spec, 20.0), 80.0);
    }

    /// 布局刻度与策略一致：y 域上界 = nice 结果时,刻度位置不越 plot 顶。
    #[test]
    fn test_y_axis_ticks_follow_nice_domain() {
        // axis_test_data y max = 20 → 域上界 22(×1.1 档)
        let spec = axis_test_spec(None);
        let theme = crate::theme::DefaultTheme;
        let data = axis_test_data();
        let layout = compute_layout(&spec, &theme, &data);
        let y_axis = layout.y_axis.unwrap();
        assert!(
            y_axis
                .tick_positions
                .iter()
                .all(|&p| p >= layout.plot_area.y - 1e-6),
            "刻度位置不低于 plot 顶: {:?}",
            y_axis.tick_positions
        );
    }

    /// 策略闭集钉——布局侧 `y_domain_policy_mark` 与 chart 侧
    /// `resolve_y_domain_max` 消费者一一对应（七族接通，其余 mark 不接）。
    #[test]
    fn test_y_domain_policy_mark_closure() {
        use Mark::{Area, Bar, BoxPlot, Candlestick, Histogram, Line, Scatter, Strip, Waterfall};
        for mark in [
            Bar,
            Line,
            Area,
            Scatter,
            Waterfall,
            Histogram,
            Strip,
            BoxPlot,
            Candlestick,
        ] {
            assert!(y_domain_policy_mark(&mark), "{mark:?} 应接 y 域策略");
        }
        for mark in [
            Mark::Pie,
            Mark::Radar,
            Mark::Heatmap,
            Mark::Sankey,
            Mark::Chord,
            Mark::Contour,
        ] {
            assert!(!y_domain_policy_mark(&mark), "{mark:?} 不应接 y 域策略");
        }
    }

    // ---- v5 轴面扩:number-format / title / band-padding / 堆叠域 ----

    /// number-format 与 format 模板正交组合:标签 = 模板.replace("{}", 数值渲染)。
    #[test]
    fn test_axis_number_format_composes_with_template() {
        use crate::spec::AxisConfig;
        let mk = |number_format: Option<&str>| {
            axis_test_spec(Some(AxisConfig {
                x: None,
                y: Some(crate::spec::AxisStyle {
                    format: Some("${}".to_string()),
                    number_format: number_format.map(String::from),
                    max: Some(10000.0),
                    ..Default::default()
                }),
                grid: None,
            }))
        };
        let theme = crate::theme::DefaultTheme;
        let data = deneb_core::DataTable::with_columns(vec![
            deneb_core::Column::new(
                "x",
                deneb_core::DataType::Quantitative,
                vec![
                    deneb_core::FieldValue::Numeric(0.0),
                    deneb_core::FieldValue::Numeric(1.0),
                    deneb_core::FieldValue::Numeric(2.0),
                ],
            ),
            deneb_core::Column::new(
                "y",
                deneb_core::DataType::Quantitative,
                vec![
                    deneb_core::FieldValue::Numeric(15000.0),
                    deneb_core::FieldValue::Numeric(7500.0),
                    deneb_core::FieldValue::Numeric(500.0),
                ],
            ),
        ]);
        // 缺省(仅模板):既有缺省渲染(无千分位)
        let layout = compute_layout(&mk(None), &theme, &data);
        assert!(layout
            .y_axis
            .unwrap()
            .tick_labels
            .iter()
            .any(|l| l == "$10000"));
        // `,,`(千分位)+ 模板:$15,000
        let layout = compute_layout(&mk(Some(",")), &theme, &data);
        let labels = layout.y_axis.unwrap().tick_labels;
        assert!(labels.iter().any(|l| l == "$10,000"), "{labels:?}");
        // `~s`:15k
        let layout = compute_layout(&mk(Some("~s")), &theme, &data);
        assert!(layout
            .y_axis
            .unwrap()
            .tick_labels
            .iter()
            .any(|l| l == "$10k"));
        // 非法说明符:回落既有缺省渲染(不 panic、不空标签)
        let layout = compute_layout(&mk(Some("bogus")), &theme, &data);
        assert!(layout
            .y_axis
            .unwrap()
            .tick_labels
            .iter()
            .any(|l| l == "$10000"));
    }

    /// 显式 axis.max 声明时刻度钳制在值域内(越域刻度不再外插出绘图区)。
    #[test]
    fn test_axis_ticks_clamped_to_declared_max() {
        use crate::spec::AxisConfig;
        let spec = axis_test_spec(Some(AxisConfig {
            x: None,
            y: Some(crate::spec::AxisStyle {
                max: Some(14500.0),
                ..Default::default()
            }),
            grid: None,
        }));
        let theme = crate::theme::DefaultTheme;
        let data = deneb_core::DataTable::with_columns(vec![
            deneb_core::Column::new(
                "x",
                deneb_core::DataType::Quantitative,
                vec![
                    deneb_core::FieldValue::Numeric(0.0),
                    deneb_core::FieldValue::Numeric(1.0),
                ],
            ),
            deneb_core::Column::new(
                "y",
                deneb_core::DataType::Quantitative,
                vec![
                    deneb_core::FieldValue::Numeric(11035.0),
                    deneb_core::FieldValue::Numeric(9288.0),
                ],
            ),
        ]);
        let layout = compute_layout(&spec, &theme, &data);
        let y_axis = layout.y_axis.unwrap();
        assert!(
            y_axis.tick_values.iter().all(|&v| v <= 14500.0 + 1e-9),
            "刻度值不越声明域: {:?}",
            y_axis.tick_values
        );
        // 刻度像素位置全在 plot 内(不高于 plot 顶)
        assert!(
            y_axis
                .tick_positions
                .iter()
                .all(|&p| p >= layout.plot_area.y - 1e-6),
            "刻度不外插出绘图区顶: {:?}",
            y_axis.tick_positions
        );
    }

    /// v5 axis title 面:空串隐藏 field-name 回落、非空覆盖、缺省沿用。
    #[test]
    fn test_axis_title_hide_override_and_default() {
        use crate::spec::{AxisConfig, AxisStyle};
        let data = deneb_core::DataTable::with_columns(vec![
            deneb_core::Column::new(
                "x",
                deneb_core::DataType::Nominal,
                vec![
                    deneb_core::FieldValue::Text("A".to_string()),
                    deneb_core::FieldValue::Text("B".to_string()),
                ],
            ),
            deneb_core::Column::new(
                "val",
                deneb_core::DataType::Quantitative,
                vec![
                    deneb_core::FieldValue::Numeric(10.0),
                    deneb_core::FieldValue::Numeric(20.0),
                ],
            ),
        ]);
        let mk = |title: Option<&str>| {
            let mut builder = ChartSpec::builder()
                .mark(Mark::Bar)
                .encoding(
                    crate::spec::Encoding::new()
                        .x(crate::spec::Field::nominal("x"))
                        .y(crate::spec::Field::quantitative("val")),
                )
                .width(400.0)
                .height(300.0);
            if title.is_some() {
                builder = builder.axis_config(AxisConfig {
                    x: None,
                    y: Some(AxisStyle {
                        title: title.map(String::from),
                        ..Default::default()
                    }),
                    grid: None,
                });
            }
            builder.build().unwrap()
        };
        let theme = crate::theme::DefaultTheme;
        let title_texts = |spec: &ChartSpec| {
            let out = crate::chart::BarChart::render(spec, &theme, &data).unwrap();
            let texts: Vec<String> = out
                .layers
                .get_layer(LayerKind::Axis)
                .unwrap()
                .commands
                .semantic
                .iter()
                .filter_map(|c| match c {
                    deneb_core::DrawCmd::Text { content, style, .. } if style.rotation != 0.0 => {
                        Some(content.clone())
                    }
                    _ => None,
                })
                .collect();
            texts
        };
        // 缺省:字段名 "val" 竖排入画
        assert_eq!(title_texts(&mk(None)), vec!["val".to_string()]);
        // 空串:隐藏(禁字段名回落)
        assert!(
            title_texts(&mk(Some(""))).is_empty(),
            "title 空串必须隐藏轴标题"
        );
        // 非空:覆盖
        assert_eq!(title_texts(&mk(Some("Rate"))), vec!["Rate".to_string()]);
    }

    /// bar_stack_domain_range:堆叠形态返回类目累加包络;非堆叠形态 None。
    #[test]
    fn test_bar_stack_domain_range_shapes() {
        use crate::spec::{BarMode, Encoding};
        let data = deneb_core::DataTable::with_columns(vec![
            deneb_core::Column::new(
                "cat",
                deneb_core::DataType::Nominal,
                vec![
                    deneb_core::FieldValue::Text("Q1".to_string()),
                    deneb_core::FieldValue::Text("Q1".to_string()),
                    deneb_core::FieldValue::Text("Q2".to_string()),
                    deneb_core::FieldValue::Text("Q2".to_string()),
                ],
            ),
            deneb_core::Column::new(
                "val",
                deneb_core::DataType::Quantitative,
                vec![
                    deneb_core::FieldValue::Numeric(10.0),
                    deneb_core::FieldValue::Numeric(-4.0),
                    deneb_core::FieldValue::Numeric(20.0),
                    deneb_core::FieldValue::Numeric(25.0),
                ],
            ),
            deneb_core::Column::new(
                "s",
                deneb_core::DataType::Nominal,
                vec![
                    deneb_core::FieldValue::Text("A".to_string()),
                    deneb_core::FieldValue::Text("B".to_string()),
                    deneb_core::FieldValue::Text("A".to_string()),
                    deneb_core::FieldValue::Text("B".to_string()),
                ],
            ),
        ]);
        let mk = |mode: Option<BarMode>| {
            ChartSpec::builder()
                .mark(Mark::Bar)
                .encoding(
                    Encoding::new()
                        .x(crate::spec::Field::nominal("cat"))
                        .y(crate::spec::Field::quantitative("val"))
                        .color(crate::spec::Field::nominal("s")),
                )
                .bar_mode(mode)
                .width(400.0)
                .height(300.0)
                .build()
                .unwrap()
        };
        let y = mk(None).encoding.y.clone().unwrap();
        // 堆叠缺省:Q1 正和 10、Q2 正和 45、负和 -4
        assert_eq!(
            bar_stack_domain_range(&mk(None), &data, &y, false),
            Some((-4.0, 45.0))
        );
        // 显式 group:非堆叠形态
        assert_eq!(
            bar_stack_domain_range(&mk(Some(BarMode::Group)), &data, &y, false),
            None
        );
        // x 轴(水平)不消费
        let x = mk(None).encoding.x.clone().unwrap();
        assert_eq!(bar_stack_domain_range(&mk(None), &data, &x, true), None);
    }

    /// 两侧同策略：布局 y 刻度上界与 waterfall scale 上界消费同一
    /// 策略（显式 axis.y.max 同值落到刻度域与 scale 域）。
    #[test]
    fn test_layout_y_axis_respects_explicit_max_for_new_families() {
        use crate::spec::{AxisConfig, AxisStyle};
        let spec = ChartSpec::builder()
            .mark(Mark::Waterfall)
            .encoding(
                crate::spec::Encoding::new()
                    .x(crate::spec::Field::nominal("category"))
                    .y(crate::spec::Field::quantitative("value")),
            )
            .width(400.0)
            .height(300.0)
            .axis_config(AxisConfig {
                x: None,
                y: Some(AxisStyle {
                    max: Some(60.0),
                    ..Default::default()
                }),
                grid: None,
            })
            .build()
            .unwrap();
        let data = deneb_core::DataTable::with_columns(vec![
            deneb_core::Column::new(
                "category",
                deneb_core::DataType::Nominal,
                vec![
                    deneb_core::FieldValue::Text("A".to_string()),
                    deneb_core::FieldValue::Text("B".to_string()),
                ],
            ),
            deneb_core::Column::new(
                "value",
                deneb_core::DataType::Quantitative,
                vec![
                    deneb_core::FieldValue::Numeric(10.0),
                    deneb_core::FieldValue::Numeric(20.0),
                ],
            ),
        ]);
        let layout = compute_layout(&spec, &crate::theme::DefaultTheme, &data);
        let y_axis = layout
            .y_axis
            .expect("waterfall 声明了 y encoding,应有 y 轴");
        // 显式 max 截断语义:刻度值不越声明上界
        let max_tick: f64 = y_axis
            .tick_labels
            .iter()
            .filter_map(|l| l.trim().parse::<f64>().ok())
            .fold(f64::NEG_INFINITY, f64::max);
        assert!(
            max_tick <= 60.0 + 1e-6,
            "刻度值应不越显式 max=60: {:?}",
            y_axis.tick_labels
        );
    }

    /// v5 axis.values（Vega-Lite axis.values）：显式刻度值列表取代 nice
    /// 刻度梯（声明值逐位即刻度），值域扩至覆盖声明值（数据 max 12000 <
    /// 声明 14500 → 域上界抬到 14500，位置单调落在绘图区内）；标签面
    /// number-format 模板照常组合。
    #[test]
    fn axis_values_replace_tick_ladder_and_cover_domain() {
        let data = deneb_core::DataTable::with_columns(vec![
            Column::new(
                "x",
                DataType::Quantitative,
                (0..3).map(|i| FieldValue::Numeric(i as f64)).collect(),
            ),
            Column::new(
                "y",
                DataType::Quantitative,
                vec![
                    FieldValue::Numeric(4000.0),
                    FieldValue::Numeric(12000.0),
                    FieldValue::Numeric(7500.0),
                ],
            ),
        ]);
        let values = vec![4000.0, 7500.0, 11000.0, 14500.0];
        let spec = ChartSpec::builder()
            .mark(Mark::Line)
            .encoding(
                crate::spec::Encoding::new()
                    .x(crate::spec::Field::quantitative("x"))
                    .y(crate::spec::Field::quantitative("y")),
            )
            .width(400.0)
            .height(300.0)
            .axis_config(crate::spec::AxisConfig {
                y: Some(crate::spec::AxisStyle {
                    values: Some(values.clone()),
                    number_format: Some(",".to_string()),
                    ..Default::default()
                }),
                x: None,
                grid: None,
            })
            .build()
            .unwrap();
        let theme = crate::theme::DefaultTheme;
        let layout = compute_layout(&spec, &theme, &data);
        let y_axis = layout.y_axis.expect("y 轴必在");
        assert_eq!(y_axis.tick_values, values, "刻度 = 声明值列表（逐位）");
        assert_eq!(
            y_axis.tick_labels,
            vec!["4,000", "7,500", "11,000", "14,500"],
            "number-format 与声明刻度组合"
        );
        // 位置单调升（y 轴像素向下递减，但有序性必须保持）且首尾落在
        // 绘图区带内（域覆盖声明值 → 无越域外插）。
        let positions = &y_axis.tick_positions;
        assert!(
            positions.windows(2).all(|w| w[0] > w[1]),
            "y 像素位置单调（向下）"
        );
        let plot = &layout.plot_area;
        for &p in positions {
            assert!(
                p >= plot.y - 1e-6 && p <= plot.y + plot.height + 1e-6,
                "刻度位 {p} 落在绘图区 [{}, {}]",
                plot.y,
                plot.y + plot.height
            );
        }
    }

    #[test]
    fn test_axis_tick_count_unit_rotation_and_time_format() {
        let theme = crate::theme::DefaultTheme;
        let data = axis_test_data();
        let style = crate::spec::AxisStyle {
            show: Some(true),
            tick_count: Some(4),
            label_rotate: Some(-25.0),
            unit: Some("k".into()),
            ..Default::default()
        };
        let spec = axis_test_spec(Some(crate::spec::AxisConfig {
            x: None,
            y: Some(style),
            grid: None,
        }));
        let layout = compute_layout(&spec, &theme, &data);
        let y_axis = layout.y_axis.unwrap();
        assert!(
            y_axis.tick_labels.len() <= 5,
            "tickCount=4 bounds y ticks: {:?}",
            y_axis.tick_labels
        );
        assert!(y_axis.tick_labels.iter().all(|l| l.ends_with('k')));
        assert_eq!(y_axis.label_rotate, Some(-25.0));

        let time_data = deneb_core::DataTable::with_columns(vec![
            Column::new(
                "t",
                DataType::Temporal,
                vec![
                    FieldValue::Timestamp(1_767_225_600.0),
                    FieldValue::Timestamp(1_768_000_000.0),
                    FieldValue::Timestamp(1_768_780_800.0),
                ],
            ),
            Column::new(
                "y",
                DataType::Quantitative,
                vec![
                    FieldValue::Numeric(1.0),
                    FieldValue::Numeric(3.0),
                    FieldValue::Numeric(2.0),
                ],
            ),
        ]);
        let time_style = crate::spec::AxisStyle {
            show: Some(true),
            tick_count: Some(4),
            time_format: Some("%Y-%m-%d".into()),
            ..Default::default()
        };
        let time_spec = ChartSpec::builder()
            .mark(Mark::Line)
            .encoding(
                crate::spec::Encoding::new()
                    .x(crate::spec::Field::temporal("t"))
                    .y(crate::spec::Field::quantitative("y")),
            )
            .width(500.0)
            .height(300.0)
            .axis_config(crate::spec::AxisConfig {
                x: Some(time_style),
                y: None,
                grid: None,
            })
            .build()
            .unwrap();
        let time_layout = compute_layout(&time_spec, &theme, &time_data);
        let x_axis = time_layout.x_axis.unwrap();
        assert!(
            x_axis.tick_labels.len() <= 5,
            "tickCount=4 bounds temporal ticks: {:?}",
            x_axis.tick_labels
        );
        assert!(
            x_axis
                .tick_labels
                .iter()
                .all(|l| l.len() == 10 && l.as_bytes()[4] == b'-' && l.as_bytes()[7] == b'-'),
            "timeFormat renders YYYY-MM-DD: {:?}",
            x_axis.tick_labels
        );
    }

    #[test]
    fn test_legend_max_rows_reserves_padding_for_bottom_legend() {
        let theme = crate::theme::DefaultTheme;
        let data = deneb_core::DataTable::with_columns(vec![
            Column::new(
                "x",
                DataType::Quantitative,
                vec![FieldValue::Numeric(0.0), FieldValue::Numeric(1.0)],
            ),
            Column::new(
                "y",
                DataType::Quantitative,
                vec![FieldValue::Numeric(10.0), FieldValue::Numeric(20.0)],
            ),
            Column::new(
                "s",
                DataType::Nominal,
                vec![FieldValue::Text("A".into()), FieldValue::Text("B".into())],
            ),
        ]);
        let build = |max_rows: u32| {
            let mut spec = ChartSpec::builder()
                .mark(Mark::Line)
                .encoding(
                    crate::spec::Encoding::new()
                        .x(crate::spec::Field::quantitative("x"))
                        .y(crate::spec::Field::quantitative("y"))
                        .color(crate::spec::Field::nominal("s")),
                )
                .width(400.0)
                .height(300.0)
                .build()
                .unwrap();
            spec.parts = Some(crate::spec::PartsConfig {
                legend: Some(crate::spec::LegendPartConfig {
                    show: Some(true),
                    position: Some("bottom".into()),
                    max_rows: Some(max_rows),
                    click_toggle: Some(true),
                }),
                ..Default::default()
            });
            compute_layout(&spec, &theme, &data)
        };
        let one = build(1);
        let three = build(3);
        let delta = one.plot_area.height - three.plot_area.height;
        assert!(
            (delta - 36.0).abs() < 1e-6,
            "two extra legend rows reserve 36px: delta={delta}"
        );
    }
}
