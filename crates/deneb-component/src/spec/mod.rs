//! ChartSpec builder API
//!
//! 提供声明式图表规格定义，启发自 Vega-Lite。

use crate::theme::Margin;
use deneb_core::DataType;
use std::fmt;

/// Mark 类型
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Mark {
    /// 折线
    Line,
    /// 柱状
    Bar,
    /// 散点
    Scatter,
    /// 面积
    Area,
    /// 饼图
    Pie,
    /// 直方图
    Histogram,
    /// 箱线图
    BoxPlot,
    /// 瀑布图
    Waterfall,
    /// K 线图
    Candlestick,
    /// 雷达图
    Radar,
    /// 热力图
    Heatmap,
    /// 条带图
    Strip,
    /// 桑基图
    Sankey,
    /// 和弦图
    Chord,
    /// 等高线图
    Contour,
    /// 矩形树图（两层 squarified）
    Treemap,
    /// 日历热力图
    Calendar,
    /// 平行坐标
    Parallel,
    /// 网络图（force / circular）
    Network,
}

impl fmt::Display for Mark {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Mark::Line => write!(f, "line"),
            Mark::Bar => write!(f, "bar"),
            Mark::Scatter => write!(f, "scatter"),
            Mark::Area => write!(f, "area"),
            Mark::Pie => write!(f, "pie"),
            Mark::Histogram => write!(f, "histogram"),
            Mark::BoxPlot => write!(f, "boxplot"),
            Mark::Waterfall => write!(f, "waterfall"),
            Mark::Candlestick => write!(f, "candlestick"),
            Mark::Radar => write!(f, "radar"),
            Mark::Heatmap => write!(f, "heatmap"),
            Mark::Strip => write!(f, "strip"),
            Mark::Sankey => write!(f, "sankey"),
            Mark::Chord => write!(f, "chord"),
            Mark::Contour => write!(f, "contour"),
            Mark::Treemap => write!(f, "treemap"),
            Mark::Calendar => write!(f, "calendar"),
            Mark::Parallel => write!(f, "parallel"),
            Mark::Network => write!(f, "network"),
        }
    }
}

/// 聚合函数
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Aggregate {
    /// 求和
    Sum,
    /// 平均值
    Mean,
    /// 中位数
    Median,
    /// 最小值
    Min,
    /// 最大值
    Max,
    /// 计数
    Count,
}

impl fmt::Display for Aggregate {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Aggregate::Sum => write!(f, "sum"),
            Aggregate::Mean => write!(f, "mean"),
            Aggregate::Median => write!(f, "median"),
            Aggregate::Min => write!(f, "min"),
            Aggregate::Max => write!(f, "max"),
            Aggregate::Count => write!(f, "count"),
        }
    }
}

/// 字段编码定义
#[derive(Clone, Debug, PartialEq)]
pub struct Field {
    /// 字段名
    pub name: String,
    /// 数据类型
    pub data_type: DataType,
    /// 聚合函数
    pub aggregate: Option<Aggregate>,
    /// 显示标题
    pub title: Option<String>,
}

impl Field {
    /// 创建定量字段
    pub fn quantitative(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            data_type: DataType::Quantitative,
            aggregate: None,
            title: None,
        }
    }

    /// 创建时间字段
    pub fn temporal(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            data_type: DataType::Temporal,
            aggregate: None,
            title: None,
        }
    }

    /// 创建名义字段
    pub fn nominal(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            data_type: DataType::Nominal,
            aggregate: None,
            title: None,
        }
    }

    /// 创建序数字段
    pub fn ordinal(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            data_type: DataType::Ordinal,
            aggregate: None,
            title: None,
        }
    }

    /// 设置聚合函数
    pub fn with_aggregate(mut self, agg: Aggregate) -> Self {
        self.aggregate = Some(agg);
        self
    }

    /// 设置标题
    pub fn with_title(mut self, title: impl Into<String>) -> Self {
        self.title = Some(title.into());
        self
    }
}

/// 编码通道
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Encoding {
    /// X 通道
    pub x: Option<Field>,
    /// Y 通道
    pub y: Option<Field>,
    /// 颜色通道
    pub color: Option<Field>,
    /// 大小通道
    pub size: Option<Field>,
    /// 开盘价通道（K 线图）
    pub open: Option<Field>,
    /// 最高价通道（K 线图）
    pub high: Option<Field>,
    /// 最低价通道（K 线图）
    pub low: Option<Field>,
    /// 收盘价通道（K 线图）
    pub close: Option<Field>,
    /// 角度通道（饼图）
    pub theta: Option<Field>,
    /// 渐变终点色
    pub color2: Option<Field>,
}

impl Encoding {
    /// 创建新的编码
    pub fn new() -> Self {
        Self::default()
    }

    /// 设置 X 通道
    pub fn x(mut self, field: Field) -> Self {
        self.x = Some(field);
        self
    }

    /// 设置 Y 通道
    pub fn y(mut self, field: Field) -> Self {
        self.y = Some(field);
        self
    }

    /// 设置颜色通道
    pub fn color(mut self, field: Field) -> Self {
        self.color = Some(field);
        self
    }

    /// 设置大小通道
    pub fn size(mut self, field: Field) -> Self {
        self.size = Some(field);
        self
    }

    /// 设置开盘价通道
    pub fn open(mut self, field: Field) -> Self {
        self.open = Some(field);
        self
    }

    /// 设置最高价通道
    pub fn high(mut self, field: Field) -> Self {
        self.high = Some(field);
        self
    }

    /// 设置最低价通道
    pub fn low(mut self, field: Field) -> Self {
        self.low = Some(field);
        self
    }

    /// 设置收盘价通道
    pub fn close(mut self, field: Field) -> Self {
        self.close = Some(field);
        self
    }

    /// 设置角度通道
    pub fn theta(mut self, field: Field) -> Self {
        self.theta = Some(field);
        self
    }

    /// 设置渐变终点色
    pub fn color2(mut self, field: Field) -> Self {
        self.color2 = Some(field);
        self
    }
}

/// 图表规格
#[derive(Clone, Debug, PartialEq)]
pub struct ChartSpec {
    /// Mark 类型
    pub mark: Mark,
    /// 编码配置
    pub encoding: Encoding,
    /// 标题
    pub title: Option<String>,
    /// 宽度
    pub width: f64,
    /// 高度
    pub height: f64,
    /// per-series 样式覆盖（v5 样式面；空 = 主题默认）
    pub series_style: Vec<SeriesStyle>,
    /// 参考线（v5 样式面；空 = 无）
    pub reference_lines: Vec<ReferenceLine>,
    /// 轴配置（v5 样式面；None = 主题默认布局）
    pub axis_config: Option<AxisConfig>,
    /// 数值标注（v5 标注面；None = 不标注；柱/线消费，Annotation 层）
    pub value_labels: Option<ValueLabelsConfig>,
    /// 柱圆角覆盖 px（v5；None = 组件默认 4px）
    pub bar_radius: Option<f64>,
    /// per-chart 边距覆盖（v5；None = 主题 margin；sparkline 极小边距）
    pub margin: Option<Margin>,
    /// 图例显隐（v5；None = ≥2 系列自动；false 恒隐；true 恒显）
    pub legend: Option<bool>,
    /// 轴刻度/标签字号覆盖 px（v5；None = 主题档）
    pub font_size: Option<f64>,
    /// 实时模式（v5；true = update-data 不重播入场，数据直切）
    pub live: bool,
    /// line/area 路径插值词表（v5；None = linear 直连）
    pub interpolate: Option<Interpolate>,
    /// bar + color 多系列带内布局（v5；None = Stack——Vega-Lite bar+color
    /// 缺省堆叠，单系列类目占满整带；Some(Group) = 显式分组）
    pub bar_mode: Option<BarMode>,
    /// 稳定 datum 身份字段（None = 行索引）
    pub key_field: Option<String>,
    /// parallel 维度字段列表
    pub dimensions: Vec<String>,
    /// network 布局（"force" | "circular"；None = force）
    pub network_layout: Option<String>,
    /// 语义 parts 配置（None = 旧行为）
    pub parts: Option<PartsConfig>,
    /// 更新/换图过渡配置（None = 旧行为）
    pub transition: Option<TransitionConfig>,
    /// tooltip 配置（None = 默认 item model）
    pub tooltip: Option<TooltipConfig>,
    /// zoom 配置（None = 关闭）
    pub zoom: Option<ZoomConfig>,
    /// 预设名（解析在 wit 层，本层保存用于诊断/测试）
    pub preset: Option<String>,
    /// 叠加图层（主 mark 之上按声明顺序绘制；空 = 单层图）
    pub layers: Vec<OverlayLayer>,
    /// 共享 y 值域覆盖（复合层编排用；Some = 图表 scale 与布局刻度共用该域）
    pub y_domain_override: Option<(f64, f64)>,
    /// 富注解（水位线 / 对齐线 / 区间带 / 点标注等）
    pub annotations: Vec<Annotation>,
    /// 量化色阶配置（热力图/数值着色）
    pub color_scale: Option<ColorScaleConfig>,
    /// 全局标签规则（valueLabels 的声明式筛选/定位）
    pub label_rules: Vec<LabelRule>,
    /// 条件样式规则（按值/谓词覆盖颜色/透明度）
    pub conditions: Vec<ConditionRule>,
    /// 聚合特殊点标记（max/min/avg/... 或指定值）
    pub mark_points: Vec<MarkPoint>,
    /// 聚合特殊线标记（max/min/avg/... 或指定值）
    pub mark_lines: Vec<MarkLine>,
    /// dataZoom 滑块配置（x/y 轴）
    pub data_zoom: Vec<DataZoomConfig>,
    /// 外部预置视口（归一化 0..1）
    pub viewport: Option<SpecViewport>,
    /// 外部预置 hover 行索引
    pub hovered: Option<usize>,
    /// 外部预置选中行索引集合
    pub selected: Vec<usize>,
    /// 外部预置隐藏系列
    pub hidden_series: Vec<String>,
    /// 外部聚焦系列（过滤为单系列视图）
    pub focused_series: Option<String>,
}

impl ChartSpec {
    /// 清空外部交互状态字段后的结构副本（用于结构等价比较）
    pub fn without_external_state(&self) -> Self {
        let mut out = self.clone();
        out.viewport = None;
        out.hovered = None;
        out.selected.clear();
        out.hidden_series.clear();
        out.focused_series = None;
        out
    }

    /// 忽略外部交互状态后的结构等价：仅状态变化不应重播入场/过渡
    pub fn structural_eq(&self, other: &Self) -> bool {
        self.without_external_state() == other.without_external_state()
    }
}

/// 叠加图层（bar+line / line+area 等组合图）
///
/// 每层与主图共用 x 轴与绘图区；`axis.position` 为 right 时使用独立右轴
/// 值域，其余共享主 y 轴值域（左轴）。
#[derive(Clone, Debug, PartialEq)]
pub struct OverlayLayer {
    /// 图层标识（图例与诊断键）
    pub key: String,
    /// 图层 mark（bar / line / area / scatter）
    pub mark: Mark,
    /// 图层 y 字段（None = 主图 y 字段）
    pub y_field: Option<String>,
    /// 图层 color 分组字段（None = 无分组）
    pub color_field: Option<String>,
    /// 图层 per-series 样式覆盖（空 = 无覆盖）
    pub series_style: Vec<SeriesStyle>,
    /// 图层 y 轴样式（position=right = 右轴独立值域）
    pub axis: Option<AxisStyle>,
    /// 图层数值标注（None = 不标注）
    pub value_labels: Option<ValueLabelsConfig>,
    /// 图层路径插值（None = 继承主图）
    pub interpolate: Option<Interpolate>,
    /// 图例/tooltip 显示名（None = key）
    pub tooltip_label: Option<String>,
    /// 区间带上界/误差棒上界字段（band / errorbar 图层消费）
    pub y_field_to: Option<String>,
    /// 图层类型：区间带（RangeBand）
    pub band: bool,
    /// 图层类型：误差棒（ErrorBar）
    pub error_bar: bool,
    /// 图层标签规则
    pub label_rules: Vec<LabelRule>,
}

impl OverlayLayer {
    /// 该层是否使用独立右轴
    pub fn is_right_axis(&self) -> bool {
        matches!(
            self.axis.as_ref().and_then(|a| a.position),
            Some(AxisPosition::Right)
        )
    }

    /// 图例/tooltip 显示名
    pub fn display_name(&self) -> &str {
        self.tooltip_label
            .as_deref()
            .filter(|s| !s.is_empty())
            .unwrap_or(&self.key)
    }
}

/// 富注解项（水位线 / 对齐线 / 区间带 / 点标注 / 文本标注）
#[derive(Clone, Debug, PartialEq)]
pub struct Annotation {
    /// 类型：line | band | point | label | callout
    pub kind: String,
    /// line/band 所属轴：x | y
    pub axis: Option<String>,
    /// line 取值或 band 区间起点
    pub value: Option<f64>,
    /// band 区间终点
    pub value_to: Option<f64>,
    /// point/label 的 x 数值坐标
    pub x: Option<f64>,
    /// point/label 的 y 数值坐标
    pub y: Option<f64>,
    /// x 轴类目名（nominal x 对齐线/点标注）
    pub category: Option<String>,
    /// 标签/气泡文本
    pub text: Option<String>,
    /// 覆盖颜色（CSS 色串，宿主已解析 token）
    pub color: Option<String>,
    /// band 填充不透明度（0-1，缺省 0.12）
    pub fill_opacity: Option<f64>,
    /// 线宽覆盖
    pub stroke_width: Option<f64>,
    /// 虚线节律
    pub dash: Option<Vec<f64>>,
    /// 标签位置：start | center | end | top | right | bottom | left
    pub position: Option<String>,
    /// 稳定注解 id（事件回调/诊断键）
    pub id: Option<String>,
}

impl Annotation {
    /// 稳定标识（缺省由 kind + 文本/值合成）
    pub fn stable_id(&self) -> String {
        if let Some(id) = self.id.as_deref().filter(|s| !s.is_empty()) {
            return id.to_string();
        }
        match self.kind.as_str() {
            "line" | "band" => format!(
                "{}-{}-{}",
                self.kind,
                self.axis.as_deref().unwrap_or("y"),
                self.value
                    .map(|v| format!("{v}"))
                    .unwrap_or_else(|| self.category.clone().unwrap_or_default())
            ),
            _ => format!(
                "{}-{}-{}",
                self.kind,
                self.category.clone().unwrap_or_default(),
                self.text
                    .clone()
                    .unwrap_or_else(|| self.value.map(|v| format!("{v}")).unwrap_or_default())
            ),
        }
    }
}

/// 量化色阶配置
#[derive(Clone, Debug, PartialEq)]
pub struct ColorScaleConfig {
    /// continuous | quantize | quantile | threshold
    pub kind: String,
    /// 显式值域下界
    pub domain_min: Option<f64>,
    /// 显式值域上界
    pub domain_max: Option<f64>,
    /// quantize 分段数
    pub steps: Option<u32>,
    /// threshold 分界值列表
    pub thresholds: Vec<f64>,
    /// 显式颜色停靠点（低→高）；空 = 主题派生
    pub colors: Vec<String>,
    /// 缺失值颜色
    pub missing_color: Option<String>,
}

/// 标签规则（valueLabels 的声明式筛选/定位）
#[derive(Clone, Debug, PartialEq)]
pub struct LabelRule {
    /// all | first | last | min | max | top | series | condition
    pub mode: String,
    /// top 模式的数量
    pub count: Option<u32>,
    /// series 模式的系列键 / condition 模式字段名
    pub field: Option<String>,
    /// above | below | left | right | inside | auto
    pub position: Option<String>,
    /// 单规则数值模板（覆盖 valueLabels.format）
    pub format: Option<String>,
    /// condition 阈值
    pub threshold: Option<f64>,
    /// condition 运算符：gt|gte|lt|lte|eq|ne
    pub operator: Option<String>,
    /// 单规则文字色覆盖
    pub color: Option<String>,
}

/// 条件样式规则
#[derive(Clone, Debug, PartialEq)]
pub struct ConditionRule {
    /// 判定字段（缺省 = y 字段；可为数据表任意数值列）
    pub field: Option<String>,
    /// 运算符：gt|gte|lt|lte|eq|ne|between
    pub operator: String,
    /// 阈值/区间下界
    pub value: f64,
    /// between 上界
    pub value_to: Option<f64>,
    /// 命中后的覆盖色
    pub color: Option<String>,
    /// 命中后的透明度（fill_opacity）
    pub opacity: Option<f64>,
    /// 仅匹配的系列键（None/* = 全部）
    pub series: Option<String>,
}

/// 归一化视口（0..1）
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SpecViewport {
    /// x 起点
    pub x_min: f64,
    /// x 终点
    pub x_max: f64,
    /// y 起点
    pub y_min: f64,
    /// y 终点
    pub y_max: f64,
}

// ---- v6 headless parts / transition / tooltip / zoom ----

/// 过渡类型
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TransitionKind {
    /// 旧行为（更新重播 enter / live 直切）
    None,
    /// 数据/spec 更新插值
    Update,
    /// update + 跨图型 morph
    Morph,
}

impl Default for TransitionKind {
    fn default() -> Self {
        Self::None
    }
}

/// datum 配对方式
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MatchKind {
    Key,
    Index,
}

impl Default for MatchKind {
    fn default() -> Self {
        Self::Key
    }
}

/// 过渡配置
#[derive(Clone, Debug, PartialEq)]
pub struct TransitionConfig {
    pub kind: TransitionKind,
    pub duration_ms: Option<u32>,
    pub easing: Option<String>,
    pub stagger_ms: Option<f64>,
    pub match_kind: MatchKind,
}

impl Default for TransitionConfig {
    fn default() -> Self {
        Self {
            kind: TransitionKind::None,
            duration_ms: None,
            easing: None,
            stagger_ms: None,
            match_kind: MatchKind::Key,
        }
    }
}

/// tooltip 触发方式
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TooltipTrigger {
    None,
    Item,
    Axis,
}

impl Default for TooltipTrigger {
    fn default() -> Self {
        Self::Item
    }
}

/// tooltip 行模板
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TooltipRowTemplate {
    pub label: Option<String>,
    pub value: Option<String>,
    pub format: Option<String>,
}

/// tooltip 配置
#[derive(Clone, Debug, PartialEq)]
pub struct TooltipConfig {
    pub trigger: TooltipTrigger,
    pub title: Option<String>,
    pub rows: Vec<TooltipRowTemplate>,
    pub value_format: Option<String>,
    pub share: bool,
    pub path: Option<String>,
}

impl Default for TooltipConfig {
    fn default() -> Self {
        Self {
            trigger: TooltipTrigger::Item,
            title: None,
            rows: Vec::new(),
            value_format: None,
            share: false,
            path: None,
        }
    }
}

/// zoom 配置
#[derive(Clone, Debug, PartialEq)]
pub struct ZoomConfig {
    pub enabled: bool,
    pub x: bool,
    pub y: bool,
    pub pinch: bool,
    pub pan: bool,
    pub min_span: f64,
    pub reset_on_double_click: bool,
}

impl Default for ZoomConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            x: true,
            y: true,
            pinch: true,
            pan: true,
            min_span: 0.02,
            reset_on_double_click: true,
        }
    }
}

/// 单 part 开关
#[derive(Clone, Debug, PartialEq)]
pub struct PartToggle {
    pub show: bool,
}

/// 图例语义配置
#[derive(Clone, Debug, Default, PartialEq)]
pub struct LegendPartConfig {
    pub show: Option<bool>,
    pub position: Option<String>,
    /// 最大行数（top/bottom 横向图例换行上限）
    pub max_rows: Option<u32>,
    /// 点击图例是否切换系列显隐（缺省 true）
    pub click_toggle: Option<bool>,
}

/// 语义 parts 配置；字段 None = 沿用旧 axis_config/legend 行为
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PartsConfig {
    pub axis_x: Option<AxisStyle>,
    pub axis_y: Option<AxisStyle>,
    pub grid: Option<GridStyle>,
    pub legend: Option<LegendPartConfig>,
    pub title: Option<PartToggle>,
    pub annotations: Option<PartToggle>,
}

impl PartsConfig {
    pub fn axis_x_visible(&self) -> bool {
        self.axis_x.as_ref().and_then(|s| s.show).unwrap_or(true)
    }
    pub fn axis_y_visible(&self) -> bool {
        self.axis_y.as_ref().and_then(|s| s.show).unwrap_or(true)
    }
    pub fn grid_visible(&self) -> bool {
        self.grid.as_ref().and_then(|g| g.show).unwrap_or(true)
    }
    pub fn title_visible(&self) -> bool {
        self.title.as_ref().map(|t| t.show).unwrap_or(true)
    }
    pub fn annotations_visible(&self) -> bool {
        self.annotations.as_ref().map(|a| a.show).unwrap_or(true)
    }
    pub fn legend_visible(&self, default: bool) -> bool {
        self.legend.as_ref().and_then(|l| l.show).unwrap_or(default)
    }
}

/// 特殊标记的富标签配置（宿主可定制文本模板/格式/位置/配色）
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MarkLabelConfig {
    /// 标签文本模板；占位符 `{value}` `{series}` `{field}` `{kind}` `{x}`
    pub text: Option<String>,
    /// 数值格式（d3-format 子集；缺省按默认数值格式）
    pub format: Option<String>,
    /// 位置：inside | top | right | bottom | left | auto
    pub position: Option<String>,
    /// 文字色（CSS 色串，宿主已解析 token）
    pub color: Option<String>,
    /// 气泡底色（None = 无气泡/符号自带底色）
    pub background: Option<String>,
    /// 字号覆盖
    pub font_size: Option<f64>,
    /// 气泡内边距覆盖
    pub padding: Option<f64>,
}

/// 聚合特殊点标记（max/min/avg/median/sum/first/last/value）
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MarkPoint {
    /// 稳定 id（事件/诊断键）
    pub id: Option<String>,
    /// 聚合类型或 "value"
    pub kind: String,
    /// 聚合字段（None = 编码 y 字段）
    pub field: Option<String>,
    /// 限定系列（按 color encoding 字段匹配）
    pub series: Option<String>,
    /// kind=value 时的数值（y 坐标）
    pub value: Option<f64>,
    /// kind=value 时的 x 数值坐标
    pub x: Option<f64>,
    /// kind=value 时的 x 类目名
    pub category: Option<String>,
    /// 符号：pin | circle | diamond
    pub symbol: Option<String>,
    /// 标记色
    pub color: Option<String>,
    /// 符号尺寸
    pub size: Option<f64>,
    /// 标签配置
    pub label: Option<MarkLabelConfig>,
}

/// 聚合特殊线标记（max/min/avg/median/sum/first/last/value）
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MarkLine {
    /// 稳定 id
    pub id: Option<String>,
    /// 聚合类型或 "value"
    pub kind: String,
    /// 聚合字段（None = 编码 y 字段 / x 轴时 x 字段）
    pub field: Option<String>,
    /// 限定系列
    pub series: Option<String>,
    /// kind=value 时的数值
    pub value: Option<f64>,
    /// 线所在轴：x | y（缺省 y）
    pub axis: Option<String>,
    /// 线色
    pub color: Option<String>,
    /// 虚线节律
    pub dash: Option<Vec<f64>>,
    /// 线宽
    pub stroke_width: Option<f64>,
    /// 起点圆点
    pub start_dot: bool,
    /// 终点箭头
    pub end_arrow: bool,
    /// 标签位置：start | end | top | bottom | left | right
    pub label_position: Option<String>,
    /// 标签配置
    pub label: Option<MarkLabelConfig>,
}

/// dataZoom 滑块轴
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DataZoomAxis {
    /// x 轴（横向底部滑块）
    X,
    /// y 轴（纵向右侧滑块）
    Y,
}

/// dataZoom 滑块配置
#[derive(Clone, Debug, PartialEq)]
pub struct DataZoomConfig {
    /// 轴
    pub axis: DataZoomAxis,
    /// 是否显示
    pub show: bool,
    /// 初始窗口起点（0..1）
    pub start: f64,
    /// 初始窗口终点（0..1）
    pub end: f64,
    /// 滑块厚度（px；None = 默认）
    pub size: Option<f64>,
    /// 是否渲染缩略预览
    pub mini_chart: Option<bool>,
    /// 选中区/滑块强调色
    pub color: Option<String>,
    /// 轨道底色
    pub background: Option<String>,
}

impl DataZoomConfig {
    /// 有效厚度（px）
    pub fn effective_size(&self) -> f64 {
        let default = match self.axis {
            DataZoomAxis::X => 42.0,
            DataZoomAxis::Y => 28.0,
        };
        self.size.unwrap_or(default).clamp(16.0, 120.0)
    }
}

/// 面积填充渐变的停止点（相对 0..1）
#[derive(Clone, Debug, PartialEq)]
pub struct FillGradient {
    /// 渐变停止点
    pub stops: Vec<deneb_core::GradientStop>,
    /// 是否横向（缺省纵向 top→bottom）
    pub horizontal: bool,
}

/// ChartSpec Builder
pub struct ChartSpecBuilder {
    mark: Option<Mark>,
    encoding: Encoding,
    title: Option<String>,
    width: f64,
    height: f64,
    series_style: Vec<SeriesStyle>,
    reference_lines: Vec<ReferenceLine>,
    axis_config: Option<AxisConfig>,
    value_labels: Option<ValueLabelsConfig>,
    bar_radius: Option<f64>,
    margin: Option<Margin>,
    legend: Option<bool>,
    font_size: Option<f64>,
    live: bool,
    interpolate: Option<Interpolate>,
    bar_mode: Option<BarMode>,
    key_field: Option<String>,
    dimensions: Vec<String>,
    network_layout: Option<String>,
    parts: Option<PartsConfig>,
    transition: Option<TransitionConfig>,
    tooltip: Option<TooltipConfig>,
    zoom: Option<ZoomConfig>,
    preset: Option<String>,
    layers: Vec<OverlayLayer>,
    y_domain_override: Option<(f64, f64)>,
}

impl Default for ChartSpec {
    fn default() -> Self {
        Self {
            mark: Mark::Bar,
            encoding: Encoding::new(),
            title: None,
            width: 400.0,
            height: 300.0,
            series_style: Vec::new(),
            reference_lines: Vec::new(),
            axis_config: None,
            value_labels: None,
            bar_radius: None,
            margin: None,
            legend: None,
            font_size: None,
            live: false,
            interpolate: None,
            bar_mode: None,
            key_field: None,
            dimensions: Vec::new(),
            network_layout: None,
            parts: None,
            transition: None,
            tooltip: None,
            zoom: None,
            preset: None,
            layers: Vec::new(),
            y_domain_override: None,
            annotations: Vec::new(),
            color_scale: None,
            label_rules: Vec::new(),
            conditions: Vec::new(),
            mark_points: Vec::new(),
            mark_lines: Vec::new(),
            data_zoom: Vec::new(),
            viewport: None,
            hovered: None,
            selected: Vec::new(),
            hidden_series: Vec::new(),
            focused_series: None,
        }
    }
}

impl ChartSpecBuilder {
    /// 创建新的 builder
    pub fn new() -> Self {
        Self {
            mark: None,
            encoding: Encoding::new(),
            title: None,
            width: 400.0,
            height: 300.0,
            series_style: Vec::new(),
            reference_lines: Vec::new(),
            axis_config: None,
            value_labels: None,
            bar_radius: None,
            margin: None,
            legend: None,
            font_size: None,
            live: false,
            interpolate: None,
            bar_mode: None,
            key_field: None,
            dimensions: Vec::new(),
            network_layout: None,
            parts: None,
            transition: None,
            tooltip: None,
            zoom: None,
            preset: None,
            layers: Vec::new(),
            y_domain_override: None,
        }
    }

    /// 设置 mark 类型
    pub fn mark(mut self, mark: Mark) -> Self {
        self.mark = Some(mark);
        self
    }

    /// 设置编码
    pub fn encoding(mut self, encoding: Encoding) -> Self {
        self.encoding = encoding;
        self
    }

    /// 设置标题
    pub fn title(mut self, title: impl Into<String>) -> Self {
        self.title = Some(title.into());
        self
    }

    /// 设置宽度
    pub fn width(mut self, width: f64) -> Self {
        self.width = width;
        self
    }

    /// 设置高度
    pub fn height(mut self, height: f64) -> Self {
        self.height = height;
        self
    }

    /// 设置 per-series 样式覆盖
    pub fn series_style(mut self, styles: Vec<SeriesStyle>) -> Self {
        self.series_style = styles;
        self
    }

    /// 追加单条 per-series 样式覆盖
    pub fn with_series_style(mut self, style: SeriesStyle) -> Self {
        self.series_style.push(style);
        self
    }

    /// 设置参考线
    pub fn reference_lines(mut self, lines: Vec<ReferenceLine>) -> Self {
        self.reference_lines = lines;
        self
    }

    /// 追加单条参考线
    pub fn with_reference_line(mut self, line: ReferenceLine) -> Self {
        self.reference_lines.push(line);
        self
    }

    /// 设置轴配置
    pub fn axis_config(mut self, config: AxisConfig) -> Self {
        self.axis_config = Some(config);
        self
    }

    /// 设置数值标注(v5 标注面;None = 不标注)
    pub fn value_labels(mut self, config: Option<ValueLabelsConfig>) -> Self {
        self.value_labels = config;
        self
    }

    /// 设置柱圆角覆盖 px(v5;None = 组件默认 4px)
    pub fn bar_radius(mut self, radius: Option<f64>) -> Self {
        self.bar_radius = radius;
        self
    }

    /// 设置 per-chart 边距覆盖 px(v5;None = 主题 margin)
    pub fn margin_override(mut self, margin: Option<(f64, f64, f64, f64)>) -> Self {
        self.margin =
            margin.map(|(top, right, bottom, left)| Margin::new(top, right, bottom, left));
        self
    }

    /// 设置图例显隐(v5;None = ≥2 系列自动;false 恒隐;true 恒显)
    pub fn legend(mut self, legend: Option<bool>) -> Self {
        self.legend = legend;
        self
    }

    /// 设置轴刻度/标签字号覆盖 px(v5;None = 主题档)
    pub fn font_size(mut self, size: Option<f64>) -> Self {
        self.font_size = size;
        self
    }

    /// 设置实时模式(v5;true = update-data 不重播入场,数据直切)
    pub fn live(mut self, live: bool) -> Self {
        self.live = live;
        self
    }

    /// 设置 line/area 路径插值词表(v5;None = linear 直连)
    pub fn interpolate(mut self, interpolate: Option<Interpolate>) -> Self {
        self.interpolate = interpolate;
        self
    }

    /// 设置 bar + color 多系列带内布局(v5;None = Stack 缺省堆叠)
    pub fn bar_mode(mut self, mode: Option<BarMode>) -> Self {
        self.bar_mode = mode;
        self
    }

    /// 设置稳定 datum 身份字段
    pub fn key_field(mut self, key: Option<String>) -> Self {
        self.key_field = key;
        self
    }

    /// 设置 parallel 维度字段
    pub fn dimensions(mut self, dims: Vec<String>) -> Self {
        self.dimensions = dims;
        self
    }

    /// 设置 network 布局
    pub fn network_layout(mut self, layout: Option<String>) -> Self {
        self.network_layout = layout;
        self
    }

    /// 设置语义 parts 配置
    pub fn parts(mut self, parts: Option<PartsConfig>) -> Self {
        self.parts = parts;
        self
    }

    /// 设置过渡配置
    pub fn transition(mut self, transition: Option<TransitionConfig>) -> Self {
        self.transition = transition;
        self
    }

    /// 设置 tooltip 配置
    pub fn tooltip(mut self, tooltip: Option<TooltipConfig>) -> Self {
        self.tooltip = tooltip;
        self
    }

    /// 设置 zoom 配置
    pub fn zoom(mut self, zoom: Option<ZoomConfig>) -> Self {
        self.zoom = zoom;
        self
    }

    /// 设置 preset 名
    pub fn preset(mut self, preset: Option<String>) -> Self {
        self.preset = preset;
        self
    }

    /// 设置叠加图层
    pub fn layers(mut self, layers: Vec<OverlayLayer>) -> Self {
        self.layers = layers;
        self
    }

    /// 覆盖共享 y 值域（复合层编排用）
    pub fn y_domain_override(mut self, domain: Option<(f64, f64)>) -> Self {
        self.y_domain_override = domain;
        self
    }

    /// 构建 ChartSpec
    pub fn build(self) -> Result<ChartSpec, crate::error::ComponentError> {
        // 验证 mark 必须设置
        let mark = self
            .mark
            .ok_or_else(|| crate::error::ComponentError::InvalidConfig {
                reason: "mark is required".to_string(),
            })?;

        // 验证 encoding.x 和 encoding.y 必须设置
        if self.encoding.x.is_none() {
            return Err(crate::error::ComponentError::InvalidConfig {
                reason: "encoding.x is required".to_string(),
            });
        }

        if self.encoding.y.is_none() {
            return Err(crate::error::ComponentError::InvalidConfig {
                reason: "encoding.y is required".to_string(),
            });
        }

        // 验证 width > 0
        if self.width <= 0.0 {
            return Err(crate::error::ComponentError::InvalidConfig {
                reason: format!("width must be positive, got {}", self.width),
            });
        }

        // 验证 height > 0
        if self.height <= 0.0 {
            return Err(crate::error::ComponentError::InvalidConfig {
                reason: format!("height must be positive, got {}", self.height),
            });
        }

        Ok(ChartSpec {
            mark,
            encoding: self.encoding,
            title: self.title,
            width: self.width,
            height: self.height,
            series_style: self.series_style,
            reference_lines: self.reference_lines,
            axis_config: self.axis_config,
            value_labels: self.value_labels,
            bar_radius: self.bar_radius,
            margin: self.margin,
            legend: self.legend,
            font_size: self.font_size,
            live: self.live,
            interpolate: self.interpolate,
            bar_mode: self.bar_mode,
            key_field: self.key_field,
            dimensions: self.dimensions,
            network_layout: self.network_layout,
            parts: self.parts,
            transition: self.transition,
            tooltip: self.tooltip,
            zoom: self.zoom,
            preset: self.preset,
            layers: self.layers,
            y_domain_override: self.y_domain_override,
            ..Default::default()
        })
    }
}

impl Default for ChartSpecBuilder {
    fn default() -> Self {
        Self::new()
    }
}

/// bar + color 多系列带内布局闭集（v5 样式面）
///
/// Vega-Lite 对照：bar + color 编码缺省即堆叠（stack）；分组需显式通道
/// 声明。本枚举即 deneb 的显式分组声明入口——color 编码本身不意味着分组。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BarMode {
    /// 同类目系列纵向堆叠（缺省；单系列类目占满整带——d3/VL stack="zero"）
    Stack,
    /// 同类目系列横向分组（带内按系列数均分子带——d3 ordinal 分组）
    Group,
}

impl fmt::Display for BarMode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            BarMode::Stack => write!(f, "stack"),
            BarMode::Group => write!(f, "group"),
        }
    }
}

/// line/area 路径插值词表（v5；Vega-Lite interpolate 子集，缺省 linear）
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Interpolate {
    /// 采样点直连（缺省——v5 前行为）
    Linear,
    /// Fritsch-Carlson 单调三次样条（过点、零过冲）
    Monotone,
    /// 阶梯（step-after：x 先行 y 后至）
    Step,
    /// 均匀三次 B 样条（d3 curveBasis 语义，不过点）
    Basis,
}

impl fmt::Display for Interpolate {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Interpolate::Linear => write!(f, "linear"),
            Interpolate::Monotone => write!(f, "monotone"),
            Interpolate::Step => write!(f, "step"),
            Interpolate::Basis => write!(f, "basis"),
        }
    }
}

/// 填充图案闭集（v5 样式面；solid 缺省，hatch 仅 bar 消费）
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FillPattern {
    /// 纯色填充（缺省）
    Solid,
    /// 45° 密集平行线近似（bar；复用 stroke 色，间距 6px 级，单柱 ≤200 段）
    Hatch,
}

/// per-series 样式覆盖（v5 样式面）
///
/// 按 color encoding 字段值匹配系列；`field_value: "*"` 通配任意系列
/// （单系列图表的唯一入口）。
#[derive(Clone, Debug, PartialEq)]
pub struct SeriesStyle {
    /// color encoding 字段值匹配键；"*" = 任意系列
    pub field_value: String,
    /// 覆盖 palette 槽位色
    pub color: Option<String>,
    /// 覆盖主题默认线宽（px；line/area 描边消费）
    pub stroke_width: Option<f64>,
    /// 虚线节律（px；None = 实线；line/area 描边消费）
    pub dash: Option<Vec<f64>>,
    /// 填充图案（当前 bar 消费 hatch）
    pub pattern: Option<FillPattern>,
    /// 填充不透明度（0-1；None = 1；bar 柱体/area 面填充消费——
    /// 描边不受影响；hatch 淡底与该值相乘）
    pub fill_opacity: Option<f64>,
    /// 填充图案帽段占比（0-1；hatch 自柱顶覆盖该比例、柱体其余段实色；
    /// None/1 = 整柱图案——分段填充原语：实色主体 + 图案帽段）
    pub pattern_cap: Option<f64>,
    /// 顶点标记显隐开关（Vega-Lite mark.point）：None = 既有隐式判据
    /// （line ≤200 点画标记；area 恒不画）；false 显式关；true 强制开
    /// （line/area 同享）
    pub point: Option<bool>,
    /// 填充图案线墨色（hatch 斜线段；None = 系列色——图案墨与体色分离）
    pub pattern_color: Option<String>,
    /// 填充图案线间距（px；None = 既有自适度——(w+h)/200 下限 6）
    pub pattern_spacing: Option<f64>,
    /// 面积/填充渐变色（None = 缺省面积渐变）
    pub fill_gradient: Option<FillGradient>,
}

impl SeriesStyle {
    /// 仅指定颜色的便捷构造
    pub fn color(field_value: impl Into<String>, color: impl Into<String>) -> Self {
        Self {
            field_value: field_value.into(),
            color: Some(color.into()),
            stroke_width: None,
            dash: None,
            pattern: None,
            fill_opacity: None,
            pattern_cap: None,
            point: None,
            pattern_color: None,
            pattern_spacing: None,
            fill_gradient: None,
        }
    }
}

/// 参考线取值：数值 = 轴数据坐标；Now = 数据最大值（x 轴取最大 x，y 轴取最大 y）
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ReferenceValue {
    /// 数值坐标
    Number(f64),
    /// 数据最大值（x 轴取最大 x，y 轴取最大 y）
    Now,
}

/// 参考线所属轴
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReferenceAxis {
    /// X 轴（竖线）
    X,
    /// Y 轴（横线）
    Y,
}

/// 参考线线型
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReferenceLineStyle {
    /// 虚线（[6,4] 节律）
    Dashed,
    /// 实线
    Solid,
}

/// 参考线（v5 样式面；非交互件 — 不入 hit-regions）
#[derive(Clone, Debug, PartialEq)]
pub struct ReferenceLine {
    /// 所属轴：X = 竖线，Y = 横线
    pub axis: ReferenceAxis,
    /// 取值
    pub value: ReferenceValue,
    /// 线型（dashed = [6,4] 节律；solid = 实线）
    pub style: ReferenceLineStyle,
    /// 覆盖前景色（缺省 foreground）
    pub color: Option<String>,
    /// 可选标签（绘制在线端）
    pub label: Option<String>,
}

impl ReferenceLine {
    /// 数值参考线便捷构造（dashed）
    pub fn dashed(axis: ReferenceAxis, value: f64) -> Self {
        Self {
            axis,
            value: ReferenceValue::Number(value),
            style: ReferenceLineStyle::Dashed,
            color: None,
            label: None,
        }
    }

    /// 设置标签
    pub fn with_label(mut self, label: impl Into<String>) -> Self {
        self.label = Some(label.into());
        self
    }
}

/// 轴位置闭集（v5 轴配置；缺省 x=bottom / y=left）
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AxisPosition {
    /// 左侧（y 轴缺省）
    Left,
    /// 右侧
    Right,
    /// 顶部
    Top,
    /// 底部（x 轴缺省）
    Bottom,
}

/// 单轴样式（v5 轴配置；全 None = 主题默认）
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AxisStyle {
    /// 隐藏/显示轴线+刻度+标签（grid 不受影响）
    pub show: Option<bool>,
    /// 轴位置
    pub position: Option<AxisPosition>,
    /// 刻度标签模板，`{}` 占位刻度值（如 "{} KPA"）
    pub format: Option<String>,
    /// 轴值域上限覆盖（数据坐标；当前 y 轴消费，nice-domain 面）。
    /// 声明 < 数据 max 时域截断（超界数据越出绘图区，命中区稳态几何仍全量）
    pub max: Option<f64>,
    /// nice-domain 开关（当前 y 轴消费）。None/Some(true) = 值域上限向
    /// 刻度档位向上取整（数据 max 恰在档位时 ×1.1 headroom 兜底——柱顶
    /// 数值标注有净空）；Some(false) = 精确数据 max（v5 前行为）
    pub nice: Option<bool>,
    /// 刻度数值格式符（d3-format 子集：`,` 千分位 / `.N` 小数位 /
    /// `~` 去尾零 / `s` SI 缩写 / `%`；与 format 模板正交——标签 =
    /// 模板.replace("{}", 本格式符渲染值）；None = 既有缺省渲染
    pub number_format: Option<String>,
    /// 轴标题（空串 = 隐藏标题、禁 field-name 回落；非空 = 覆盖标题文本；
    /// None = 既有行为：字段 title ∨ 字段名）
    pub title: Option<String>,
    /// 类目 band 内边距覆盖（0-0.6；d3 paddingInner 语义——band 宽 =
    /// step ×(1-padding)；None = 组件缺省 0.3。当前 bar x 带消费）
    pub band_padding: Option<f64>,
    /// 显式刻度值列表（Vega-Lite axis.values；数值轴）：声明即取代 nice
    /// 刻度梯（标签面 number-format/format 模板照常组合），值域扩至覆盖
    /// 声明值。None/空 = 既有刻度梯
    pub values: Option<Vec<f64>>,
    /// group 子带内边距（0-0.6；Vega-Lite xOffset 比例尺 paddingInner
    /// 同源——组内子带间隙合计 = 带宽 ×p、均分于子带间；None = 子带无
    /// 间隙。当前 bar group 模式消费）
    pub group_padding: Option<f64>,
    /// 期望刻度数量覆盖（近似 max ticks；None = 自适应）
    pub tick_count: Option<u32>,
    /// 刻度标签旋转角度（度；None = 0）
    pub label_rotate: Option<f64>,
    /// 时间轴标签格式（%Y/%m/%d/%H:%M 子集；None = 默认为秒数）
    pub time_format: Option<String>,
    /// 刻度标签后缀单位
    pub unit: Option<String>,
}

/// 轴配置（v5 样式面）
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AxisConfig {
    /// X 轴样式
    pub x: Option<AxisStyle>,
    /// Y 轴样式
    pub y: Option<AxisStyle>,
    /// 网格可见性(show=false 全隐网格线;None = 显示 — 轴件显隐独立;
    /// x/y 每轴声明恒胜本全局档)
    pub grid: Option<GridStyle>,
}

/// 网格样式(v5;虚线节律走 theme.grid_dash)
#[derive(Clone, Debug, Default, PartialEq)]
pub struct GridStyle {
    /// 隐藏/显示网格线(轴刻度几何不变;全局档)
    pub show: Option<bool>,
    /// x 轴网格(x 刻度竖线)可见性;None = 随全局 `show`。
    /// 直角坐标系专用(radar 同心环不属轴网格)。
    pub x: Option<bool>,
    /// y 轴网格(y 刻度横线)可见性;None = 随全局 `show`。
    pub y: Option<bool>,
}

impl AxisConfig {
    /// 网格可见性判定(v5 grid 面):None/Some(true) = 显示;
    /// Some(false) = 全隐(轴件显隐独立)。
    pub fn grid_visible(&self) -> bool {
        self.grid.as_ref().and_then(|g| g.show).unwrap_or(true)
    }

    /// 每轴网格判定单源:该轴显式声明(Some)恒胜全局 `show`;
    /// 都缺席 = 显示。`x = true` → x 刻度竖线,`y = true` → y 刻度横线。
    fn grid_axis_visible(&self, axis: Option<bool>) -> bool {
        axis.or_else(|| self.grid.as_ref().and_then(|g| g.show))
            .unwrap_or(true)
    }

    /// x 轴网格(x 刻度竖线)可见性。
    pub fn grid_x_visible(&self) -> bool {
        self.grid_axis_visible(self.grid.as_ref().and_then(|g| g.x))
    }

    /// y 轴网格(y 刻度横线)可见性。
    pub fn grid_y_visible(&self) -> bool {
        self.grid_axis_visible(self.grid.as_ref().and_then(|g| g.y))
    }
}

impl ChartSpec {
    /// 创建 builder
    pub fn builder() -> ChartSpecBuilder {
        ChartSpecBuilder::new()
    }

    /// 按 color encoding 字段值解析 per-series 样式覆盖（首个匹配生效）
    ///
    /// `key` = 系列键（color encoding 字段值；单系列为 None）。
    /// 精确匹配优先于 `"*"` 通配。
    pub fn series_style_for(&self, key: Option<&str>) -> Option<&SeriesStyle> {
        let exact = key.and_then(|k| self.series_style.iter().find(|s| s.field_value == k));
        exact.or_else(|| self.series_style.iter().find(|s| s.field_value == "*"))
    }

    /// 图例点击是否切换系列显隐（parts.legend.click_toggle，缺省 true）
    pub fn legend_click_toggle(&self) -> bool {
        self.parts
            .as_ref()
            .and_then(|p| p.legend.as_ref())
            .and_then(|l| l.click_toggle)
            .unwrap_or(true)
    }

    /// 图例显隐判定（v5 legend 面）：`Some(false)` 恒隐；`Some(true)` 恒显
    /// （单系列图例也画）；`None` = 缺省（≥2 系列自动，既有语义）。
    pub fn legend_visible(&self, series_count: usize) -> bool {
        match self.legend {
            Some(false) => false,
            Some(true) => true,
            None => series_count >= 2,
        }
    }
}

/// 数值标注配置（v5 标注面；presence 即 show）
///
/// 柱（柱顶上方）/线（点上方）消费，Annotation 层发射，非交互件
/// （不入 hit-regions）。`bubble` = 圆角矩形底 + 反色文字（文字取主题
/// 背景色 — 气泡底色为 accent 语义，与背景对比即反色）；plain = 纯文字。
#[derive(Clone, Debug, PartialEq)]
pub struct ValueLabelsConfig {
    /// 气泡底（圆角矩形 + 反色文字）；false = 纯文字
    pub bubble: bool,
    /// 覆盖色（bubble = 气泡底色，plain = 文字色；缺省前景色）
    pub color: Option<String>,
    /// 数值模板，`{}` 占位数值（如 "${}"）
    pub format: Option<String>,
    /// 字号覆盖（None = spec.font_size ∨ 主题 tick 档）
    pub font_size: Option<f64>,
    /// 气泡内边距覆盖（px；None = 字号派生档 fs*0.35，min 3）
    pub padding: Option<f64>,
    /// 仅标注指定系列（color encoding 字段值精确匹配；None = 全系列
    /// —— 单系列标注：多系列图只给声明系列出数值标注）
    pub only: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_mark_display() {
        assert_eq!(Mark::Line.to_string(), "line");
        assert_eq!(Mark::Bar.to_string(), "bar");
        assert_eq!(Mark::Scatter.to_string(), "scatter");
        assert_eq!(Mark::Area.to_string(), "area");
        assert_eq!(Mark::Pie.to_string(), "pie");
        assert_eq!(Mark::Histogram.to_string(), "histogram");
        assert_eq!(Mark::BoxPlot.to_string(), "boxplot");
        assert_eq!(Mark::Waterfall.to_string(), "waterfall");
        assert_eq!(Mark::Candlestick.to_string(), "candlestick");
        assert_eq!(Mark::Radar.to_string(), "radar");
        assert_eq!(Mark::Heatmap.to_string(), "heatmap");
        assert_eq!(Mark::Strip.to_string(), "strip");
        assert_eq!(Mark::Sankey.to_string(), "sankey");
        assert_eq!(Mark::Chord.to_string(), "chord");
        assert_eq!(Mark::Contour.to_string(), "contour");
    }

    #[test]
    fn test_aggregate_display() {
        assert_eq!(Aggregate::Sum.to_string(), "sum");
        assert_eq!(Aggregate::Mean.to_string(), "mean");
        assert_eq!(Aggregate::Median.to_string(), "median");
        assert_eq!(Aggregate::Min.to_string(), "min");
        assert_eq!(Aggregate::Max.to_string(), "max");
        assert_eq!(Aggregate::Count.to_string(), "count");
    }

    #[test]
    fn test_field_constructors() {
        let q_field = Field::quantitative("value");
        assert_eq!(q_field.name, "value");
        assert_eq!(q_field.data_type, DataType::Quantitative);
        assert!(q_field.aggregate.is_none());
        assert!(q_field.title.is_none());

        let t_field = Field::temporal("date");
        assert_eq!(t_field.data_type, DataType::Temporal);

        let n_field = Field::nominal("category");
        assert_eq!(n_field.data_type, DataType::Nominal);

        let o_field = Field::ordinal("rating");
        assert_eq!(o_field.data_type, DataType::Ordinal);
    }

    #[test]
    fn test_field_builders() {
        let field = Field::quantitative("price")
            .with_aggregate(Aggregate::Mean)
            .with_title("Average Price");

        assert_eq!(field.name, "price");
        assert_eq!(field.data_type, DataType::Quantitative);
        assert_eq!(field.aggregate, Some(Aggregate::Mean));
        assert_eq!(field.title, Some("Average Price".to_string()));
    }

    #[test]
    fn test_encoding_builders() {
        let encoding = Encoding::new()
            .x(Field::temporal("date"))
            .y(Field::quantitative("value"))
            .color(Field::nominal("category"))
            .size(Field::quantitative("size"));

        assert!(encoding.x.is_some());
        assert!(encoding.y.is_some());
        assert!(encoding.color.is_some());
        assert!(encoding.size.is_some());
        assert_eq!(encoding.x.as_ref().unwrap().name, "date");
    }

    #[test]
    fn test_encoding_candlestick_channels() {
        let encoding = Encoding::new()
            .x(Field::temporal("date"))
            .y(Field::quantitative("close"))
            .open(Field::quantitative("open"))
            .high(Field::quantitative("high"))
            .low(Field::quantitative("low"))
            .close(Field::quantitative("close"));

        assert!(encoding.open.is_some());
        assert!(encoding.high.is_some());
        assert!(encoding.low.is_some());
        assert!(encoding.close.is_some());
        assert_eq!(encoding.open.as_ref().unwrap().name, "open");
        assert_eq!(encoding.high.as_ref().unwrap().name, "high");
        assert_eq!(encoding.low.as_ref().unwrap().name, "low");
        assert_eq!(encoding.close.as_ref().unwrap().name, "close");
    }

    #[test]
    fn test_encoding_theta_channel() {
        let encoding = Encoding::new()
            .x(Field::nominal("category"))
            .y(Field::quantitative("value"))
            .theta(Field::quantitative("angle"));

        assert!(encoding.theta.is_some());
        assert_eq!(encoding.theta.as_ref().unwrap().name, "angle");
    }

    #[test]
    fn test_encoding_color2_channel() {
        let encoding = Encoding::new()
            .x(Field::nominal("category"))
            .y(Field::quantitative("value"))
            .color(Field::quantitative("start"))
            .color2(Field::quantitative("end"));

        assert!(encoding.color.is_some());
        assert!(encoding.color2.is_some());
        assert_eq!(encoding.color.as_ref().unwrap().name, "start");
        assert_eq!(encoding.color2.as_ref().unwrap().name, "end");
    }

    #[test]
    fn test_encoding_default_channels_none() {
        let encoding = Encoding::default();
        assert!(encoding.x.is_none());
        assert!(encoding.y.is_none());
        assert!(encoding.color.is_none());
        assert!(encoding.size.is_none());
        assert!(encoding.open.is_none());
        assert!(encoding.high.is_none());
        assert!(encoding.low.is_none());
        assert!(encoding.close.is_none());
        assert!(encoding.theta.is_none());
        assert!(encoding.color2.is_none());
    }

    #[test]
    fn test_chart_spec_builder_success() {
        let spec = ChartSpec::builder()
            .mark(Mark::Line)
            .encoding(
                Encoding::new()
                    .x(Field::temporal("date"))
                    .y(Field::quantitative("value")),
            )
            .title("Sales Trend")
            .width(800.0)
            .height(400.0)
            .build()
            .unwrap();

        assert_eq!(spec.mark, Mark::Line);
        assert_eq!(spec.title, Some("Sales Trend".to_string()));
        assert_eq!(spec.width, 800.0);
        assert_eq!(spec.height, 400.0);
        assert_eq!(spec.encoding.x.as_ref().unwrap().name, "date");
        assert_eq!(spec.encoding.y.as_ref().unwrap().name, "value");
    }

    #[test]
    fn test_chart_spec_builder_missing_mark() {
        let result = ChartSpec::builder()
            .encoding(
                Encoding::new()
                    .x(Field::temporal("date"))
                    .y(Field::quantitative("value")),
            )
            .build();

        assert!(result.is_err());
        let err = result.unwrap_err();
        assert_eq!(err.to_string(), "Invalid configuration: mark is required");
    }

    #[test]
    fn test_chart_spec_builder_missing_x() {
        let result = ChartSpec::builder()
            .mark(Mark::Line)
            .encoding(Encoding::new().y(Field::quantitative("value")))
            .build();

        assert!(result.is_err());
        let err = result.unwrap_err();
        assert_eq!(
            err.to_string(),
            "Invalid configuration: encoding.x is required"
        );
    }

    #[test]
    fn test_chart_spec_builder_missing_y() {
        let result = ChartSpec::builder()
            .mark(Mark::Line)
            .encoding(Encoding::new().x(Field::temporal("date")))
            .build();

        assert!(result.is_err());
        let err = result.unwrap_err();
        assert_eq!(
            err.to_string(),
            "Invalid configuration: encoding.y is required"
        );
    }

    #[test]
    fn test_chart_spec_builder_invalid_width() {
        let result = ChartSpec::builder()
            .mark(Mark::Line)
            .encoding(
                Encoding::new()
                    .x(Field::temporal("date"))
                    .y(Field::quantitative("value")),
            )
            .width(-100.0)
            .build();

        assert!(result.is_err());
        let err = result.unwrap_err();
        assert!(err.to_string().contains("width must be positive"));
    }

    #[test]
    fn test_chart_spec_builder_invalid_height() {
        let result = ChartSpec::builder()
            .mark(Mark::Line)
            .encoding(
                Encoding::new()
                    .x(Field::temporal("date"))
                    .y(Field::quantitative("value")),
            )
            .height(0.0)
            .build();

        assert!(result.is_err());
        let err = result.unwrap_err();
        assert!(err.to_string().contains("height must be positive"));
    }

    #[test]
    fn test_chart_spec_builder_default_size() {
        let spec = ChartSpec::builder()
            .mark(Mark::Bar)
            .encoding(
                Encoding::new()
                    .x(Field::nominal("category"))
                    .y(Field::quantitative("count")),
            )
            .build()
            .unwrap();

        // 默认尺寸
        assert_eq!(spec.width, 400.0);
        assert_eq!(spec.height, 300.0);
    }

    #[test]
    fn test_chart_spec_clone() {
        let spec1 = ChartSpec::builder()
            .mark(Mark::Line)
            .encoding(
                Encoding::new()
                    .x(Field::temporal("date"))
                    .y(Field::quantitative("value")),
            )
            .build()
            .unwrap();

        let spec2 = spec1.clone();
        assert_eq!(spec1.mark, spec2.mark);
        assert_eq!(spec1.width, spec2.width);
    }

    // ---- v5 样式面 ----

    #[test]
    fn test_chart_spec_builder_style_defaults_empty() {
        let spec = ChartSpec::builder()
            .mark(Mark::Line)
            .encoding(
                Encoding::new()
                    .x(Field::quantitative("x"))
                    .y(Field::quantitative("y")),
            )
            .build()
            .unwrap();
        assert!(spec.series_style.is_empty());
        assert!(spec.reference_lines.is_empty());
        assert!(spec.axis_config.is_none());
    }

    #[test]
    fn test_series_style_for_matching() {
        let spec = ChartSpec::builder()
            .mark(Mark::Line)
            .encoding(
                Encoding::new()
                    .x(Field::quantitative("x"))
                    .y(Field::quantitative("y")),
            )
            .series_style(vec![
                SeriesStyle::color("A", "#ff0000"),
                SeriesStyle {
                    field_value: "*".to_string(),
                    color: Some("#00ff00".to_string()),
                    stroke_width: None,
                    dash: None,
                    pattern: None,
                    fill_opacity: None,
                    pattern_cap: None,
                    point: None,
                    pattern_color: None,
                    pattern_spacing: None,
                    fill_gradient: None,
                },
            ])
            .build()
            .unwrap();

        // 精确匹配优先于通配
        let a = spec.series_style_for(Some("A")).unwrap();
        assert_eq!(a.color.as_deref(), Some("#ff0000"));
        // 未命中键回落通配
        let b = spec.series_style_for(Some("B")).unwrap();
        assert_eq!(b.color.as_deref(), Some("#00ff00"));
        // 单系列(None)只有通配可命中
        let none = spec.series_style_for(None).unwrap();
        assert_eq!(none.color.as_deref(), Some("#00ff00"));

        // 无任何样式:None
        let bare = ChartSpec::builder()
            .mark(Mark::Line)
            .encoding(
                Encoding::new()
                    .x(Field::quantitative("x"))
                    .y(Field::quantitative("y")),
            )
            .build()
            .unwrap();
        assert!(bare.series_style_for(Some("A")).is_none());
    }
}
