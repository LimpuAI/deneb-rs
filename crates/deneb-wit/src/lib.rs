//! deneb-wit: WASI 0.3 集成层
//!
//! 提供两种使用模式：
//! 1. 库调用模式：宿主直接调用 Rust API
//! 2. 独立组件模式：通过 WIT 接口作为 WASI 组件运行

#![warn(clippy::all)]
#![allow(missing_docs)] // WIT type fields are self-documenting

pub use deneb_component;
pub use deneb_core;

pub mod presets;
pub mod session;
pub use session::{render_mark_static, wit_theme_to_record, ChartSession};

/// WIT 类型定义 — 与 deneb-viz.wit 中的 record 一一对应(v2 resource session 协议)
pub mod wit_types {

    /// WIT 字段模式定义
    #[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
    pub struct WitSchemaField {
        pub name: String,
        pub data_type: String,
    }

    /// WIT 数据表定义（行式存储）
    #[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
    pub struct WitDataTable {
        pub columns: Vec<WitSchemaField>,
        pub rows: Vec<Vec<WitFieldValue>>,
    }

    /// WIT 字段值（支持多种类型）
    #[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
    pub enum WitFieldValue {
        Numeric(f64),
        Text(String),
        Timestamp(f64),
        Boolean(bool),
        Null,
    }

    impl Default for WitFieldValue {
        fn default() -> Self {
            WitFieldValue::Null
        }
    }

    /// WIT 可动画属性(Tier 2;canvas@2.0.0 七通道:transform 组 + color + stroke-width)
    #[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
    pub enum WitAnimProperty {
        Opacity,
        TranslateX,
        TranslateY,
        Scale,
        Rotate,
        StrokeWidth,
        Color,
    }

    /// WIT 循环模式
    #[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
    pub enum WitLoopMode {
        Once,
        Loop,
        PingPong,
    }

    /// WIT 关键帧 (t, value, easing)
    #[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
    pub struct WitKeyframe {
        pub t: f32,
        pub value: f32,
        pub easing: String,
    }

    /// WIT Tier 2 参数动画描述(宿主本地插值;canvas@2.0.0 起 color 通道为
    /// 标量因子模型:0=指令基色 1=alt-color)
    #[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
    pub struct WitAnimDesc {
        pub property: WitAnimProperty,
        pub keyframes: Vec<WitKeyframe>,
        pub duration_ms: u32,
        pub delay_ms: u32,
        pub loop_mode: WitLoopMode,
        /// color 通道专用:因子 0=指令基色 1=alt-color;其余通道忽略
        pub alt_color: Option<String>,
    }

    /// WIT 字体描述(无损文本样式的可传子集;features 为 OpenType 特性通道)
    #[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
    pub struct WitFontDesc {
        pub family: Option<String>,
        pub weight: Option<u16>,
        pub italic: bool,
        /// OpenType features("tabular-nums" 等;宿主文本布局消费)
        pub features: Option<Vec<String>>,
    }

    /// WIT 渐变停止点
    #[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
    pub struct WitGradientStop {
        pub pos: f64,
        pub color: String,
    }

    /// WIT 线性渐变(两点式)
    #[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
    pub struct WitLinearGradient {
        pub x0: f64,
        pub y0: f64,
        pub x1: f64,
        pub y1: f64,
        pub stops: Vec<WitGradientStop>,
    }

    /// WIT 填充/描边 Paint(纯色或渐变)
    #[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
    pub enum WitPaint {
        Solid(String),
        Gradient(WitLinearGradient),
    }

    /// WIT `shadow-desc` — 外阴影描述(CSS box-shadow 外阴影子集,宿主 SDF
    /// 高斯软阴影 pass 渲染)
    #[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
    pub struct WitShadowDesc {
        /// x 偏移(px;正值向右)
        pub offset_x: f64,
        /// y 偏移(px;正值向下)
        pub offset_y: f64,
        /// 模糊半径(px;0 = 硬边)
        pub blur: f64,
        /// 扩散(px;正值扩张阴影轮廓,负值收缩)
        pub spread: f64,
        /// 阴影基色(hex/rgb/rgba 字符串;透明度以 alpha 字段为准)
        pub color: String,
        /// 阴影不透明度(0-1;最终 alpha = color 自身 alpha × alpha)
        pub alpha: f64,
        /// 阴影形状宽(px;path 缺省 (0,0) = 包围盒)
        pub width: f64,
        /// 阴影形状高(px;语义同 width)
        pub height: f64,
        /// 阴影形状旋转角(度;顺时针,绕宿主形状中心)
        pub rotation: f64,
    }

    /// WIT 绘图指令定义（展平结构，不支持递归类型;canvas@2.0.0:anims 多轨道 +
    /// per-corner 圆角 + dash/line-cap + 命令 id）
    #[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
    pub struct WitDrawCmd {
        pub cmd_type: String,
        pub params: Vec<f64>,
        pub fill: Option<WitPaint>,
        pub stroke: Option<WitPaint>,
        pub stroke_width: Option<f64>,
        pub corner_radius: Option<f64>,
        /// per-corner 圆角 (TL, TR, BR, BL);与 corner_radius 同存时优先
        pub corner_radii: Option<(f64, f64, f64, f64)>,
        /// 虚线节律(线段/间隙交替,px);缺省或空 = 实线
        pub dash: Option<Vec<f64>>,
        /// 线端帽:"butt" | "round" | "square";缺省 butt
        pub line_cap: Option<String>,
        /// 外阴影(canvas@2.0.0 shadow-desc;None = 无阴影)
        #[serde(default)]
        pub shadow: Option<WitShadowDesc>,
        pub text_content: Option<String>,
        pub font: Option<WitFontDesc>,
        pub group_depth: u32,
        /// 命令身份:所属 hit-region index(一对多;宿主 per-item 效果关联键)
        pub id: Option<u32>,
        /// Tier 2 多轨道动画附着(宿主插值,零 wasm 调用)
        pub anims: Vec<WitAnimDesc>,
        /// canvas@2.1.0:沿路径弧长渐变填充(宿主分段近似渲染;None = 无)
        #[serde(default)]
        pub fill_gradient_along: Option<Vec<WitGradientStop>>,
    }

    /// WIT 声明式 hover 效果(宿主对 draw-cmd.id == region.index 的指令采样渲染)
    #[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
    pub struct WitHoverEffect {
        /// "brighten"(params[0]=幅度 0-1)| "scale"(params[0]=倍率增量)
        /// | "lift"(params[0]=上移 px)| "outline"(params[0]=描边宽)
        /// | "glow"(params[0]=辉光强度)
        pub kind: String,
        /// kind 语义参数;时长固定走宿主 hover 过渡档(150ms)
        pub params: Vec<f64>,
    }

    /// v6 datum 单元(字段名 + 值 + 语义类型)
    #[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
    pub struct WitDatumField {
        pub name: String,
        pub value: WitFieldValue,
        pub data_type: String,
    }

    /// v6 tooltip 行
    #[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
    pub struct WitTooltipRow {
        pub label: String,
        pub value: String,
        pub color: Option<String>,
        pub swatch: bool,
    }

    /// v6 tooltip 模型
    #[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
    pub struct WitTooltipModel {
        pub title: Option<String>,
        pub rows: Vec<WitTooltipRow>,
        pub footer: Option<String>,
    }

    /// v6 parts 几何
    #[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
    pub struct WitPartRegion {
        pub kind: String,
        pub id: Option<String>,
        pub x: f64,
        pub y: f64,
        pub w: f64,
        pub h: f64,
    }

    /// WIT 命中区域定义(datum 供宿主 tooltip;hover 为声明式 hover 效果)
    #[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
    pub struct WitHitRegion {
        pub index: u32,
        pub series: Option<u32>,
        pub bounds_x: f64,
        pub bounds_y: f64,
        pub bounds_w: f64,
        pub bounds_h: f64,
        pub datum: Vec<WitFieldValue>,
        /// 声明式 hover 效果(宿主对 draw-cmd.id == index 的指令采样渲染,零 wasm 调用)
        pub hover: Option<WitHoverEffect>,
        // ---- v6 ----
        #[serde(default)]
        pub datum_key: Option<String>,
        #[serde(default)]
        pub series_key: Option<String>,
        #[serde(default)]
        pub part: String,
        #[serde(default)]
        pub datum_fields: Vec<WitDatumField>,
        #[serde(default)]
        pub tooltip: Option<WitTooltipModel>,
    }

    /// WIT 层级绘制选项(canvas@2.1.0;缺省全 None = 普通层)
    #[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
    pub struct WitLayerOpts {
        /// 层不透明度(0-1;None = 1)
        pub opacity: Option<f64>,
        /// 层混合模式("normal" | "multiply" | "screen";offscreen 合成落地前宿主 warn + normal 渲染)
        pub blend: Option<String>,
        /// 层裁剪 [x, y, w, h](px;None = 不裁剪)
        pub clip: Option<(f64, f64, f64, f64)>,
    }

    /// WIT 渲染层定义(v2:hit-regions 移出层,不再每层重复)
    #[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
    pub struct WitLayer {
        pub kind: String,
        pub dirty: bool,
        pub z_index: u32,
        pub commands: Vec<WitDrawCmd>,
        /// canvas@2.1.0:层级绘制选项(None = 普通层)
        #[serde(default)]
        pub opts: Option<WitLayerOpts>,
    }

    /// WIT 渲染结果定义
    #[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
    pub struct WitRenderResult {
        pub layers: Vec<WitLayer>,
        /// v6:parts 布局几何
        #[serde(default)]
        pub part_regions: Vec<WitPartRegion>,
    }

    /// v6:归一化视口(0..1)
    #[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
    pub struct WitViewport {
        pub x_min: f64,
        pub x_max: f64,
        pub y_min: f64,
        pub y_max: f64,
    }

    /// WIT 交互状态(hover 即时,selected 过渡)
    #[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
    pub struct WitInteractionState {
        pub hovered: Option<u32>,
        pub selected: Vec<u32>,
        #[serde(default)]
        pub viewport: Option<WitViewport>,
        #[serde(default)]
        pub hidden_series: Vec<String>,
        #[serde(default)]
        pub focused_series: Option<String>,
    }

    impl Default for WitInteractionState {
        fn default() -> Self {
            Self {
                hovered: None,
                selected: Vec::new(),
                viewport: None,
                hidden_series: Vec::new(),
                focused_series: None,
            }
        }
    }

    /// WIT 主题记录(宿主 DesignTokens 派生注入)
    #[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
    pub struct WitTheme {
        pub palette: Vec<String>,
        pub background: String,
        pub foreground: String,
        pub grid: String,
        pub axis: String,
        pub title_color: String,
        pub focus_color: Option<String>,
        /// hover 提亮语义色(guest set-state 提亮的基准色;缺省用宿主近似)
        pub hover_color: Option<String>,
        pub font_family: String,
        pub base_font_size: f64,
        pub title_font_size: f64,
        pub label_font_size: f64,
        pub tick_font_size: f64,
        /// (top, right, bottom, left)
        pub margin: (f64, f64, f64, f64),
        /// v5:网格虚线节律(px;None = 实线 — 向后兼容)
        #[serde(default)]
        pub grid_dash: Option<Vec<f64>>,
    }

    /// WIT 入场编排配置
    #[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
    pub struct WitAnimationConfig {
        pub enter_duration_ms: Option<u32>,
        pub stagger_ms: Option<f64>,
        pub easing: Option<String>,
        pub disable: bool,
    }

    /// WIT 图表规格定义(v2:theme 移除,animation 新增;v5 样式面)
    #[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
    pub struct WitChartSpec {
        pub mark: String,
        pub x_field: String,
        pub y_field: String,
        pub color_field: Option<String>,
        pub open_field: Option<String>,
        pub high_field: Option<String>,
        pub low_field: Option<String>,
        pub close_field: Option<String>,
        pub theta_field: Option<String>,
        pub size_field: Option<String>,
        pub width: f64,
        pub height: f64,
        pub title: Option<String>,
        pub animation: Option<WitAnimationConfig>,
        /// v5:per-series 样式覆盖(空 = 主题默认)
        #[serde(default)]
        pub series_style: Vec<WitSeriesStyle>,
        /// v5:参考线(空 = 无;非交互件)
        #[serde(default)]
        pub reference_lines: Vec<WitReferenceLine>,
        /// v5:轴配置(None = 主题默认布局)
        #[serde(default)]
        pub axis_config: Option<WitAxisConfig>,
        /// v5:数值标注(presence = show;柱/线消费;None = 不标注)
        #[serde(default)]
        pub value_labels: Option<WitValueLabelsConfig>,
        /// v5:柱圆角覆盖(px;None = 组件默认 4px)
        #[serde(default)]
        pub bar_radius: Option<f64>,
        /// v5:per-chart 边距覆盖(None = 主题 margin)
        #[serde(default)]
        pub margin: Option<(f64, f64, f64, f64)>,
        /// v5:图例显隐(None = ≥2 系列自动;false 恒隐;true 恒显)
        #[serde(default)]
        pub legend: Option<bool>,
        /// v5:轴刻度/标签字号覆盖(px;None = 主题档)
        #[serde(default)]
        pub font_size: Option<f64>,
        /// v5:实时模式(true = update-data 不重播入场,数据直切)
        #[serde(default)]
        pub live: Option<bool>,
        /// v5:line/area 路径插值词表(缺省 linear)
        #[serde(default)]
        pub interpolate: Option<WitInterpolateMethod>,
        /// v5:bar + color 多系列带内布局(缺省 stack)
        #[serde(default)]
        pub bar_mode: Option<WitBarMode>,
        // ---- v6 ----
        #[serde(default)]
        pub key_field: Option<String>,
        #[serde(default)]
        pub dimensions: Vec<String>,
        #[serde(default)]
        pub network_layout: Option<String>,
        #[serde(default)]
        pub parts: Option<WitChartParts>,
        #[serde(default)]
        pub transition: Option<WitTransitionConfig>,
        #[serde(default)]
        pub tooltip: Option<WitTooltipConfig>,
        #[serde(default)]
        pub zoom: Option<WitZoomConfig>,
        #[serde(default)]
        pub preset: Option<String>,
        /// v6 叠加图层（组合图；空 = 单层）
        #[serde(default)]
        pub layers: Vec<WitChartLayer>,
        /// 富注解
        #[serde(default)]
        pub annotations: Vec<WitChartAnnotation>,
        /// 量化色阶
        #[serde(default)]
        pub color_scale: Option<WitColorScaleConfig>,
        /// 标签规则
        #[serde(default)]
        pub label_rules: Vec<WitLabelRule>,
        /// 条件样式
        #[serde(default)]
        pub conditions: Vec<WitConditionRule>,
        /// 外部预置视口
        #[serde(default)]
        pub viewport: Option<WitViewport>,
        /// 外部预置 hover 行索引
        #[serde(default)]
        pub hovered: Option<u32>,
        /// 外部预置选中行索引
        #[serde(default)]
        pub selected: Vec<u32>,
        /// 外部预置隐藏系列
        #[serde(default)]
        pub hidden_series: Vec<String>,
        /// 外部聚焦系列
        #[serde(default)]
        pub focused_series: Option<String>,
        /// 聚合特殊点标记
        #[serde(default)]
        pub mark_points: Vec<WitMarkPoint>,
        /// 聚合特殊线标记
        #[serde(default)]
        pub mark_lines: Vec<WitMarkLine>,
        /// dataZoom 滑块配置
        #[serde(default)]
        pub data_zoom: Vec<WitDataZoomConfig>,
    }

    /// v6 叠加图层（bar+line / line+area 等组合）
    #[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
    pub struct WitChartLayer {
        pub key: String,
        pub mark: String,
        #[serde(default)]
        pub y_field: Option<String>,
        #[serde(default)]
        pub color_field: Option<String>,
        #[serde(default)]
        pub series_style: Vec<WitSeriesStyle>,
        #[serde(default)]
        pub axis: Option<WitAxisStyle>,
        #[serde(default)]
        pub value_labels: Option<WitValueLabelsConfig>,
        #[serde(default)]
        pub interpolate: Option<WitInterpolateMethod>,
        #[serde(default)]
        pub tooltip_label: Option<String>,
        #[serde(default)]
        pub y_field_to: Option<String>,
        #[serde(default)]
        pub label_rules: Vec<WitLabelRule>,
    }

    /// v6 富注解
    #[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
    pub struct WitChartAnnotation {
        #[serde(default)]
        pub kind: String,
        #[serde(default)]
        pub axis: Option<String>,
        #[serde(default)]
        pub value: Option<f64>,
        #[serde(default)]
        pub value_to: Option<f64>,
        #[serde(default)]
        pub x: Option<f64>,
        #[serde(default)]
        pub y: Option<f64>,
        #[serde(default)]
        pub category: Option<String>,
        #[serde(default)]
        pub text: Option<String>,
        #[serde(default)]
        pub color: Option<String>,
        #[serde(default)]
        pub fill_opacity: Option<f64>,
        #[serde(default)]
        pub stroke_width: Option<f64>,
        #[serde(default)]
        pub dash: Option<Vec<f64>>,
        #[serde(default)]
        pub position: Option<String>,
        #[serde(default)]
        pub id: Option<String>,
    }

    /// v6 量化色阶配置
    #[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
    pub struct WitColorScaleConfig {
        #[serde(default)]
        pub kind: String,
        #[serde(default)]
        pub domain_min: Option<f64>,
        #[serde(default)]
        pub domain_max: Option<f64>,
        #[serde(default)]
        pub steps: Option<u32>,
        #[serde(default)]
        pub thresholds: Vec<f64>,
        #[serde(default)]
        pub colors: Vec<String>,
        #[serde(default)]
        pub missing_color: Option<String>,
    }

    /// v6 标签规则
    #[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
    pub struct WitLabelRule {
        #[serde(default)]
        pub mode: String,
        #[serde(default)]
        pub count: Option<u32>,
        #[serde(default)]
        pub field: Option<String>,
        #[serde(default)]
        pub position: Option<String>,
        #[serde(default)]
        pub format: Option<String>,
        #[serde(default)]
        pub threshold: Option<f64>,
        #[serde(default)]
        pub operator: Option<String>,
        #[serde(default)]
        pub color: Option<String>,
    }

    /// v6 条件样式规则
    #[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
    pub struct WitConditionRule {
        #[serde(default)]
        pub field: Option<String>,
        #[serde(default)]
        pub operator: String,
        #[serde(default)]
        pub value: f64,
        #[serde(default)]
        pub value_to: Option<f64>,
        #[serde(default)]
        pub color: Option<String>,
        #[serde(default)]
        pub opacity: Option<f64>,
        #[serde(default)]
        pub series: Option<String>,
    }

    /// 特殊标记标签配置
    #[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
    pub struct WitMarkLabel {
        #[serde(default)]
        pub text: Option<String>,
        #[serde(default)]
        pub format: Option<String>,
        #[serde(default)]
        pub position: Option<String>,
        #[serde(default)]
        pub color: Option<String>,
        #[serde(default)]
        pub background: Option<String>,
        #[serde(default)]
        pub font_size: Option<f64>,
        #[serde(default)]
        pub padding: Option<f64>,
    }

    /// 聚合特殊点标记
    #[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
    pub struct WitMarkPoint {
        #[serde(default)]
        pub id: Option<String>,
        #[serde(default)]
        pub kind: String,
        #[serde(default)]
        pub field: Option<String>,
        #[serde(default)]
        pub series: Option<String>,
        #[serde(default)]
        pub value: Option<f64>,
        #[serde(default)]
        pub x: Option<f64>,
        #[serde(default)]
        pub category: Option<String>,
        #[serde(default)]
        pub symbol: Option<String>,
        #[serde(default)]
        pub color: Option<String>,
        #[serde(default)]
        pub size: Option<f64>,
        #[serde(default)]
        pub label: Option<WitMarkLabel>,
    }

    /// 聚合特殊线标记
    #[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
    pub struct WitMarkLine {
        #[serde(default)]
        pub id: Option<String>,
        #[serde(default)]
        pub kind: String,
        #[serde(default)]
        pub field: Option<String>,
        #[serde(default)]
        pub series: Option<String>,
        #[serde(default)]
        pub value: Option<f64>,
        #[serde(default)]
        pub axis: Option<String>,
        #[serde(default)]
        pub color: Option<String>,
        #[serde(default)]
        pub dash: Option<Vec<f64>>,
        #[serde(default)]
        pub stroke_width: Option<f64>,
        #[serde(default)]
        pub start_dot: Option<bool>,
        #[serde(default)]
        pub end_arrow: Option<bool>,
        #[serde(default)]
        pub label_position: Option<String>,
        #[serde(default)]
        pub label: Option<WitMarkLabel>,
    }

    /// dataZoom 轴
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
    pub enum WitDataZoomAxis {
        #[default]
        X,
        Y,
    }

    /// dataZoom 滑块配置
    #[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
    pub struct WitDataZoomConfig {
        pub axis: WitDataZoomAxis,
        #[serde(default)]
        pub show: Option<bool>,
        #[serde(default)]
        pub start: Option<f64>,
        #[serde(default)]
        pub end: Option<f64>,
        #[serde(default)]
        pub size: Option<f64>,
        #[serde(default)]
        pub mini_chart: Option<bool>,
        #[serde(default)]
        pub color: Option<String>,
        #[serde(default)]
        pub background: Option<String>,
    }

    impl Default for WitChartSpec {
        fn default() -> Self {
            Self {
                mark: String::new(),
                x_field: String::new(),
                y_field: String::new(),
                color_field: None,
                open_field: None,
                high_field: None,
                low_field: None,
                close_field: None,
                theta_field: None,
                size_field: None,
                width: 1.0,
                height: 1.0,
                title: None,
                animation: None,
                series_style: Vec::new(),
                reference_lines: Vec::new(),
                axis_config: None,
                value_labels: None,
                bar_radius: None,
                margin: None,
                legend: None,
                font_size: None,
                live: None,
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
                annotations: Vec::new(),
                color_scale: None,
                label_rules: Vec::new(),
                conditions: Vec::new(),
                viewport: None,
                hovered: None,
                selected: Vec::new(),
                hidden_series: Vec::new(),
                focused_series: None,
                mark_points: Vec::new(),
                mark_lines: Vec::new(),
                data_zoom: Vec::new(),
            }
        }
    }

    /// v6 过渡类型
    #[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
    pub enum WitTransitionKind {
        None,
        Update,
        Morph,
    }

    /// v6 datum 配对方式
    #[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
    pub enum WitMatchKind {
        Key,
        Index,
    }

    /// v6 过渡配置
    #[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
    pub struct WitTransitionConfig {
        pub kind: WitTransitionKind,
        pub duration_ms: Option<u32>,
        pub easing: Option<String>,
        pub stagger_ms: Option<f64>,
        pub match_kind: Option<WitMatchKind>,
    }

    /// v6 tooltip 触发方式
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
    pub enum WitTooltipTrigger {
        None,
        #[default]
        Item,
        Axis,
    }

    /// v6 tooltip 行模板
    #[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
    pub struct WitTooltipRowTemplate {
        pub label: Option<String>,
        pub value: Option<String>,
        pub format: Option<String>,
    }

    /// v6 tooltip 配置
    #[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
    pub struct WitTooltipConfig {
        pub trigger: WitTooltipTrigger,
        pub title: Option<String>,
        #[serde(default)]
        pub rows: Vec<WitTooltipRowTemplate>,
        pub value_format: Option<String>,
        #[serde(default)]
        pub share: bool,
        pub path: Option<String>,
    }

    /// v6 zoom 配置
    #[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
    pub struct WitZoomConfig {
        pub enabled: bool,
        pub x: Option<bool>,
        pub y: Option<bool>,
        pub pinch: Option<bool>,
        pub pan: Option<bool>,
        pub min_span: Option<f64>,
        pub reset_on_double_click: Option<bool>,
    }

    /// v6 图例 parts 配置
    #[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
    pub struct WitLegendStyle {
        pub show: Option<bool>,
        pub position: Option<String>,
        #[serde(default)]
        pub max_rows: Option<u32>,
        #[serde(default)]
        pub click_toggle: Option<bool>,
    }

    /// v6 part 开关
    #[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
    pub struct WitPartToggle {
        pub show: bool,
    }

    /// v6 语义 parts 配置
    #[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
    pub struct WitChartParts {
        pub axis_x: Option<WitAxisStyle>,
        pub axis_y: Option<WitAxisStyle>,
        pub grid: Option<WitGridStyle>,
        pub legend: Option<WitLegendStyle>,
        pub title: Option<WitPartToggle>,
        pub annotations: Option<WitPartToggle>,
    }

    /// WIT 路径插值词表(line/area;缺省 linear 直连)
    #[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
    pub enum WitInterpolateMethod {
        Linear,
        Monotone,
        Step,
        Basis,
    }

    /// WIT bar 多系列带内布局闭集(缺省 stack)
    #[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
    pub enum WitBarMode {
        Stack,
        Group,
    }

    // ---- v5 标注面镜像类型 ----

    /// WIT 数值标注配置(presence 即 show)
    #[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
    pub struct WitValueLabelsConfig {
        /// 气泡底(圆角矩形 + 反色文字);false = 纯文字
        pub bubble: bool,
        /// 覆盖色(bubble = 气泡底色,plain = 文字色;缺省前景色)
        pub color: Option<String>,
        /// 数值模板,`{}` 占位数值
        pub format: Option<String>,
        /// 字号覆盖(None = spec.font-size ∨ 主题 tick 档)
        pub font_size: Option<f64>,
        /// 气泡内边距覆盖(px;None = 字号派生档 fs*0.35,min 3)
        pub padding: Option<f64>,
        /// 仅标注指定系列(color encoding 字段值精确匹配;None = 全系列)
        pub only: Option<String>,
    }

    // ---- v5 样式面镜像类型 ----

    /// WIT 填充图案闭集
    #[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
    pub enum WitFillPattern {
        Solid,
        Hatch,
    }

    /// WIT per-series 样式覆盖(field-value 匹配;"*" 通配)
    #[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
    pub struct WitSeriesStyle {
        pub field_value: String,
        pub color: Option<String>,
        pub stroke_width: Option<f64>,
        pub dash: Option<Vec<f64>>,
        pub pattern: Option<WitFillPattern>,
        /// 填充不透明度(0-1;None = 1;bar 柱体/area 面填充消费)
        pub fill_opacity: Option<f64>,
        /// 填充图案帽段占比(0-1;hatch 自柱顶覆盖该比例、柱体其余段实色;
        /// None/1 = 整柱图案)
        #[serde(default)]
        pub pattern_cap: Option<f64>,
        /// 顶点标记显隐开关(Vega-Lite mark.point;None = 既有隐式判据)
        #[serde(default)]
        pub point: Option<bool>,
        /// 填充图案线墨色(None = 系列色)
        #[serde(default)]
        pub pattern_color: Option<String>,
        /// 填充图案线间距 px(None = 既有自适度)
        #[serde(default)]
        pub pattern_spacing: Option<f64>,
        #[serde(default)]
        pub fill_gradient: Option<WitSeriesGradient>,
    }

    /// 系列填充渐变
    #[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
    pub struct WitSeriesGradient {
        #[serde(default)]
        pub direction: Option<String>,
        #[serde(default)]
        pub stops: Vec<WitGradientStop>,
    }

    /// WIT 参考线取值(number = 轴数据坐标;now = 数据最大 x/y)
    #[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
    pub enum WitReferenceValue {
        Number(f64),
        Now,
    }

    /// WIT 参考线所属轴
    #[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
    pub enum WitReferenceAxis {
        X,
        Y,
    }

    /// WIT 参考线线型
    #[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
    pub enum WitReferenceLineStyle {
        Dashed,
        Solid,
    }

    /// WIT 参考线
    #[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
    pub struct WitReferenceLine {
        pub axis: WitReferenceAxis,
        pub value: WitReferenceValue,
        pub style: WitReferenceLineStyle,
        pub color: Option<String>,
        pub label: Option<String>,
    }

    /// WIT 轴位置闭集
    #[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
    pub enum WitAxisPosition {
        Left,
        Right,
        Top,
        Bottom,
    }

    /// WIT 单轴样式
    #[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
    pub struct WitAxisStyle {
        pub show: Option<bool>,
        pub position: Option<WitAxisPosition>,
        /// "{}" 占位刻度值的前缀/后缀模板
        pub format: Option<String>,
        /// 轴值域上限覆盖(当前 y 轴消费,nice-domain 面)
        pub max: Option<f64>,
        /// nice-domain 开关(缺省开;false = 精确数据 max)
        pub nice: Option<bool>,
        /// 刻度数值格式符(d3-format 子集,与 format 模板正交)
        #[serde(default)]
        pub number_format: Option<String>,
        /// 轴标题(空串 = 隐藏 field-name 回落;非空 = 覆盖文本)
        #[serde(default)]
        pub title: Option<String>,
        /// 类目 band 内边距覆盖(0-0.6;bar x 带消费)
        #[serde(default)]
        pub band_padding: Option<f64>,
        /// 显式刻度值列表(Vega-Lite axis.values;声明即取代 nice 刻度梯,
        /// 值域扩至覆盖声明值)
        #[serde(default)]
        pub values: Option<Vec<f64>>,
        /// group 子带内边距(0-0.6;Vega-Lite xOffset paddingInner 同源)
        #[serde(default)]
        pub group_padding: Option<f64>,
        #[serde(default)]
        pub tick_count: Option<u32>,
        #[serde(default)]
        pub label_rotate: Option<f64>,
        #[serde(default)]
        pub time_format: Option<String>,
        #[serde(default)]
        pub unit: Option<String>,
    }

    /// WIT 轴配置
    #[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
    pub struct WitAxisConfig {
        pub x: Option<WitAxisStyle>,
        pub y: Option<WitAxisStyle>,
        /// 网格可见性(show=false 全隐网格线;None = 显示)
        #[serde(default)]
        pub grid: Option<WitGridStyle>,
    }

    /// WIT 网格样式(虚线节律走 theme.grid_dash)
    /// x/y = 每轴网格可见性(直角坐标系;None = 随全局 show,显式声明恒胜)
    #[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
    pub struct WitGridStyle {
        pub show: Option<bool>,
        #[serde(default)]
        pub x: Option<bool>,
        #[serde(default)]
        pub y: Option<bool>,
    }
}

/// 类型转换层 — WIT types ↔ deneb internal types
pub mod convert {
    use super::wit_types::*;
    use deneb_component::{ChartOutput, ChartSpec, Encoding, Field, Mark};
    use deneb_core::{
        Column, DataTable, DataType, DrawCmd, FieldValue, HitRegion, Layer, LayerKind,
    };

    /// 转换错误
    #[derive(Debug, Clone, PartialEq)]
    pub enum ConvertError {
        /// 不支持的数据类型
        UnsupportedDataType(String),
        /// 不支持的 mark 类型
        UnsupportedMark(String),
        /// 缺少必需字段
        MissingRequiredField(String),
        /// 类型转换失败
        TypeMismatch(String),
    }

    impl std::fmt::Display for ConvertError {
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            match self {
                ConvertError::UnsupportedDataType(s) => write!(f, "Unsupported data type: {}", s),
                ConvertError::UnsupportedMark(s) => write!(f, "Unsupported mark type: {}", s),
                ConvertError::MissingRequiredField(s) => write!(f, "Missing required field: {}", s),
                ConvertError::TypeMismatch(s) => write!(f, "Type mismatch: {}", s),
            }
        }
    }

    impl std::error::Error for ConvertError {}

    /// WIT 字段值转换为内部字段值
    pub fn wit_field_value_to_field_value(value: WitFieldValue) -> FieldValue {
        match value {
            WitFieldValue::Numeric(v) => FieldValue::Numeric(v),
            WitFieldValue::Text(v) => FieldValue::Text(v),
            WitFieldValue::Timestamp(v) => FieldValue::Timestamp(v),
            WitFieldValue::Boolean(v) => FieldValue::Bool(v),
            WitFieldValue::Null => FieldValue::Null,
        }
    }

    /// 内部字段值转换为 WIT 字段值
    pub fn field_value_to_wit_field_value(value: FieldValue) -> WitFieldValue {
        match value {
            FieldValue::Numeric(v) => WitFieldValue::Numeric(v),
            FieldValue::Text(v) => WitFieldValue::Text(v),
            FieldValue::Timestamp(v) => WitFieldValue::Timestamp(v),
            FieldValue::Bool(v) => WitFieldValue::Boolean(v),
            FieldValue::Null => WitFieldValue::Null,
        }
    }

    /// 字符串数据类型转换为内部数据类型
    pub fn str_to_data_type(s: &str) -> Result<DataType, ConvertError> {
        match s.to_lowercase().as_str() {
            "quantitative" => Ok(DataType::Quantitative),
            "temporal" => Ok(DataType::Temporal),
            "nominal" => Ok(DataType::Nominal),
            "ordinal" => Ok(DataType::Ordinal),
            _ => Err(ConvertError::UnsupportedDataType(s.to_string())),
        }
    }

    /// 内部数据类型转换为字符串
    pub fn data_type_to_str(dt: DataType) -> String {
        match dt {
            DataType::Quantitative => "quantitative".to_string(),
            DataType::Temporal => "temporal".to_string(),
            DataType::Nominal => "nominal".to_string(),
            DataType::Ordinal => "ordinal".to_string(),
        }
    }

    /// WIT 数据表转换为内部数据表
    pub fn wit_data_table_to_data_table(
        wit_table: WitDataTable,
    ) -> Result<DataTable, ConvertError> {
        if wit_table.columns.is_empty() {
            return Ok(DataTable::new());
        }

        let mut columns: Vec<Column> = Vec::new();
        let row_count = wit_table.rows.len();

        for (col_idx, wit_col) in wit_table.columns.iter().enumerate() {
            let data_type = str_to_data_type(&wit_col.data_type)?;
            let mut values = Vec::with_capacity(row_count);

            for row in &wit_table.rows {
                if col_idx < row.len() {
                    values.push(wit_field_value_to_field_value(row[col_idx].clone()));
                } else {
                    values.push(FieldValue::Null);
                }
            }

            columns.push(Column::new(wit_col.name.clone(), data_type, values));
        }

        Ok(DataTable::with_columns(columns))
    }

    /// 内部数据表转换为 WIT 数据表
    pub fn data_table_to_wit_data_table(table: &DataTable) -> WitDataTable {
        let columns = table
            .columns
            .iter()
            .map(|col| WitSchemaField {
                name: col.name.clone(),
                data_type: data_type_to_str(col.data_type),
            })
            .collect();

        let row_count = table.row_count();
        let col_count = table.column_count();

        let mut rows = Vec::with_capacity(row_count);
        for row_idx in 0..row_count {
            let mut row = Vec::with_capacity(col_count);
            for col in &table.columns {
                let value = col.get(row_idx).unwrap_or(&FieldValue::Null);
                row.push(field_value_to_wit_field_value(value.clone()));
            }
            rows.push(row);
        }

        WitDataTable { columns, rows }
    }

    /// 字符串 mark 类型转换为内部 Mark
    pub fn str_to_mark(s: &str) -> Result<Mark, ConvertError> {
        match s.to_lowercase().as_str() {
            "line" => Ok(Mark::Line),
            "bar" => Ok(Mark::Bar),
            "scatter" => Ok(Mark::Scatter),
            "area" => Ok(Mark::Area),
            "pie" => Ok(Mark::Pie),
            "histogram" => Ok(Mark::Histogram),
            "boxplot" => Ok(Mark::BoxPlot),
            "waterfall" => Ok(Mark::Waterfall),
            "candlestick" => Ok(Mark::Candlestick),
            "radar" => Ok(Mark::Radar),
            "heatmap" => Ok(Mark::Heatmap),
            "strip" => Ok(Mark::Strip),
            "sankey" => Ok(Mark::Sankey),
            "chord" => Ok(Mark::Chord),
            "contour" => Ok(Mark::Contour),
            "treemap" => Ok(Mark::Treemap),
            "calendar" => Ok(Mark::Calendar),
            "parallel" => Ok(Mark::Parallel),
            "network" => Ok(Mark::Network),
            _ => Err(ConvertError::UnsupportedMark(s.to_string())),
        }
    }

    /// WIT 图表规格转换为内部图表规格
    pub fn wit_chart_spec_to_chart_spec(wit_spec: WitChartSpec) -> Result<ChartSpec, ConvertError> {
        wit_chart_spec_with_table(&wit_spec, &deneb_core::DataTable::new())
    }

    /// 从数据表的列类型推断字段编码类型
    pub fn wit_chart_spec_with_table(
        wit_spec: &WitChartSpec,
        table: &deneb_core::DataTable,
    ) -> Result<ChartSpec, ConvertError> {
        let mark = str_to_mark(&wit_spec.mark)?;

        let x_field = table
            .get_column(&wit_spec.x_field)
            .map(|col| match col.data_type {
                deneb_core::DataType::Nominal | deneb_core::DataType::Ordinal => {
                    Field::nominal(&wit_spec.x_field)
                }
                deneb_core::DataType::Temporal => Field::temporal(&wit_spec.x_field),
                _ => Field::quantitative(&wit_spec.x_field),
            })
            .unwrap_or_else(|| Field::quantitative(&wit_spec.x_field));

        let y_field = table
            .get_column(&wit_spec.y_field)
            .map(|col| match col.data_type {
                deneb_core::DataType::Nominal | deneb_core::DataType::Ordinal => {
                    Field::nominal(&wit_spec.y_field)
                }
                deneb_core::DataType::Temporal => Field::temporal(&wit_spec.y_field),
                _ => Field::quantitative(&wit_spec.y_field),
            })
            .unwrap_or_else(|| Field::quantitative(&wit_spec.y_field));

        let mut encoding = Encoding::new().x(x_field).y(y_field);

        if let Some(color_field) = &wit_spec.color_field {
            encoding = encoding.color(Field::nominal(color_field));
        }

        // OHLC channels (Candlestick)
        if let Some(open_field) = &wit_spec.open_field {
            encoding = encoding.open(Field::quantitative(open_field));
        }
        if let Some(high_field) = &wit_spec.high_field {
            encoding = encoding.high(Field::quantitative(high_field));
        }
        if let Some(low_field) = &wit_spec.low_field {
            encoding = encoding.low(Field::quantitative(low_field));
        }
        if let Some(close_field) = &wit_spec.close_field {
            encoding = encoding.close(Field::quantitative(close_field));
        }

        // Theta (Pie)
        if let Some(theta_field) = &wit_spec.theta_field {
            encoding = encoding.theta(Field::quantitative(theta_field));
        }

        // Size (Sankey/Chord)
        if let Some(size_field) = &wit_spec.size_field {
            encoding = encoding.size(Field::quantitative(size_field));
        }

        let mut builder = deneb_component::ChartSpec::builder()
            .mark(mark)
            .encoding(encoding)
            .width(wit_spec.width)
            .height(wit_spec.height)
            // v5 样式面
            .series_style(
                wit_spec
                    .series_style
                    .iter()
                    .map(|s| deneb_component::SeriesStyle {
                        field_value: s.field_value.clone(),
                        color: s.color.clone(),
                        stroke_width: s.stroke_width,
                        dash: s.dash.clone(),
                        pattern: s.pattern.map(|p| match p {
                            WitFillPattern::Solid => deneb_component::FillPattern::Solid,
                            WitFillPattern::Hatch => deneb_component::FillPattern::Hatch,
                        }),
                        fill_opacity: s.fill_opacity,
                        pattern_cap: s.pattern_cap,
                        point: s.point,
                        pattern_color: s.pattern_color.clone(),
                        pattern_spacing: s.pattern_spacing,
                        fill_gradient: s.fill_gradient.as_ref().map(|g| {
                            deneb_component::FillGradient {
                                horizontal: g.direction.as_deref() == Some("horizontal"),
                                stops: g
                                    .stops
                                    .iter()
                                    .map(|st| {
                                        deneb_core::GradientStop::new(st.pos, st.color.clone())
                                    })
                                    .collect(),
                            }
                        }),
                    })
                    .collect(),
            )
            .reference_lines(
                wit_spec
                    .reference_lines
                    .iter()
                    .map(|rl| deneb_component::ReferenceLine {
                        axis: match rl.axis {
                            WitReferenceAxis::X => deneb_component::ReferenceAxis::X,
                            WitReferenceAxis::Y => deneb_component::ReferenceAxis::Y,
                        },
                        value: match rl.value {
                            WitReferenceValue::Number(n) => {
                                deneb_component::ReferenceValue::Number(n)
                            }
                            WitReferenceValue::Now => deneb_component::ReferenceValue::Now,
                        },
                        style: match rl.style {
                            WitReferenceLineStyle::Dashed => {
                                deneb_component::ReferenceLineStyle::Dashed
                            }
                            WitReferenceLineStyle::Solid => {
                                deneb_component::ReferenceLineStyle::Solid
                            }
                        },
                        color: rl.color.clone(),
                        label: rl.label.clone(),
                    })
                    .collect(),
            );

        let parts_internal = wit_spec.parts.as_ref().map(wit_parts_to_internal);
        let mut axis_config =
            wit_spec
                .axis_config
                .as_ref()
                .map(|axis_config| deneb_component::AxisConfig {
                    x: axis_config
                        .x
                        .as_ref()
                        .map(|s| wit_axis_style_to_internal(s)),
                    y: axis_config
                        .y
                        .as_ref()
                        .map(|s| wit_axis_style_to_internal(s)),
                    grid: axis_config
                        .grid
                        .as_ref()
                        .map(|g| deneb_component::GridStyle {
                            show: g.show,
                            x: g.x,
                            y: g.y,
                        }),
                });
        let mut legend_override = wit_spec.legend;
        if let Some(parts) = &parts_internal {
            if let Some(ax) = &parts.axis_x {
                let cfg = axis_config.get_or_insert_with(Default::default);
                cfg.x = Some(merge_axis_style(cfg.x.take(), ax.clone())?);
            }
            if let Some(ay) = &parts.axis_y {
                let cfg = axis_config.get_or_insert_with(Default::default);
                cfg.y = Some(merge_axis_style(cfg.y.take(), ay.clone())?);
            }
            if let Some(grid) = &parts.grid {
                let cfg = axis_config.get_or_insert_with(Default::default);
                cfg.grid = Some(merge_grid_style(cfg.grid.take(), grid.clone())?);
            }
            if let Some(legend) = &parts.legend {
                if let Some(show) = legend.show {
                    if let Some(base) = legend_override {
                        if base != show {
                            return Err(ConvertError::TypeMismatch(
                                "parts.legend.show conflicts with chart-spec legend".into(),
                            ));
                        }
                    }
                    legend_override = Some(show);
                }
            }
        }
        if let Some(axis_config) = axis_config {
            builder = builder.axis_config(axis_config);
        }

        // v5 标注/布局面
        builder = builder
            .value_labels(wit_spec.value_labels.as_ref().map(|vl| {
                deneb_component::ValueLabelsConfig {
                    bubble: vl.bubble,
                    color: vl.color.clone(),
                    format: vl.format.clone(),
                    font_size: vl.font_size,
                    padding: vl.padding,
                    only: vl.only.clone(),
                }
            }))
            .bar_radius(wit_spec.bar_radius)
            .margin_override(wit_spec.margin)
            .legend(legend_override)
            .font_size(wit_spec.font_size)
            .live(wit_spec.live.unwrap_or(false))
            .interpolate(wit_spec.interpolate.map(|m| match m {
                WitInterpolateMethod::Linear => deneb_component::Interpolate::Linear,
                WitInterpolateMethod::Monotone => deneb_component::Interpolate::Monotone,
                WitInterpolateMethod::Step => deneb_component::Interpolate::Step,
                WitInterpolateMethod::Basis => deneb_component::Interpolate::Basis,
            }))
            .bar_mode(wit_spec.bar_mode.map(|m| match m {
                WitBarMode::Stack => deneb_component::BarMode::Stack,
                WitBarMode::Group => deneb_component::BarMode::Group,
            }))
            .key_field(wit_spec.key_field.clone())
            .dimensions(wit_spec.dimensions.clone())
            .network_layout(wit_spec.network_layout.clone())
            .parts(parts_internal)
            .transition(wit_spec.transition.as_ref().map(wit_transition_to_internal))
            .tooltip(wit_spec.tooltip.as_ref().map(wit_tooltip_to_internal))
            .zoom(wit_spec.zoom.as_ref().map(wit_zoom_to_internal))
            .preset(wit_spec.preset.clone())
            .layers(
                wit_spec
                    .layers
                    .iter()
                    .map(wit_layer_to_internal)
                    .collect::<Result<Vec<_>, _>>()?,
            );

        if let Some(title) = &wit_spec.title {
            builder = builder.title(title);
        }

        let mut spec = builder
            .build()
            .map_err(|e| ConvertError::TypeMismatch(e.to_string()))?;
        spec.annotations = wit_spec
            .annotations
            .iter()
            .map(wit_annotation_to_internal)
            .collect();
        spec.color_scale = wit_spec
            .color_scale
            .as_ref()
            .map(wit_color_scale_to_internal);
        spec.label_rules = wit_spec
            .label_rules
            .iter()
            .map(wit_label_rule_to_internal)
            .collect();
        spec.conditions = wit_spec
            .conditions
            .iter()
            .map(wit_condition_to_internal)
            .collect();
        spec.viewport = wit_spec
            .viewport
            .as_ref()
            .map(|v| deneb_component::SpecViewport {
                x_min: v.x_min,
                x_max: v.x_max,
                y_min: v.y_min,
                y_max: v.y_max,
            });
        spec.hovered = wit_spec.hovered.map(|v| v as usize);
        spec.selected = wit_spec.selected.iter().map(|v| *v as usize).collect();
        spec.hidden_series = wit_spec.hidden_series.clone();
        spec.focused_series = wit_spec.focused_series.clone();
        spec.mark_points = wit_spec
            .mark_points
            .iter()
            .map(wit_mark_point_to_internal)
            .collect();
        spec.mark_lines = wit_spec
            .mark_lines
            .iter()
            .map(wit_mark_line_to_internal)
            .collect();
        spec.data_zoom = wit_spec
            .data_zoom
            .iter()
            .map(wit_data_zoom_to_internal)
            .collect();
        Ok(spec)
    }

    fn merge_axis_style(
        base: Option<deneb_component::AxisStyle>,
        over: deneb_component::AxisStyle,
    ) -> Result<deneb_component::AxisStyle, ConvertError> {
        let mut b = base.unwrap_or_default();
        macro_rules! merge {
            ($field:ident) => {
                if let Some(v) = over.$field {
                    if let Some(existing) = &b.$field {
                        if *existing != v {
                            return Err(ConvertError::TypeMismatch(format!(
                                "parts axis style field `{}` conflicts with axis-config",
                                stringify!($field)
                            )));
                        }
                    }
                    b.$field = Some(v);
                }
            };
        }
        merge!(show);
        merge!(position);
        merge!(format);
        merge!(max);
        merge!(nice);
        merge!(number_format);
        merge!(title);
        merge!(band_padding);
        merge!(values);
        merge!(group_padding);
        merge!(tick_count);
        merge!(label_rotate);
        merge!(time_format);
        merge!(unit);
        Ok(b)
    }

    fn merge_grid_style(
        base: Option<deneb_component::GridStyle>,
        over: deneb_component::GridStyle,
    ) -> Result<deneb_component::GridStyle, ConvertError> {
        let mut b = base.unwrap_or_default();
        for (slot, val, name) in [
            (&mut b.show, over.show, "show"),
            (&mut b.x, over.x, "x"),
            (&mut b.y, over.y, "y"),
        ] {
            if let Some(v) = val {
                if let Some(existing) = *slot {
                    if existing != v {
                        return Err(ConvertError::TypeMismatch(format!(
                            "parts.grid.{name} conflicts with axis-config grid"
                        )));
                    }
                }
                *slot = Some(v);
            }
        }
        Ok(b)
    }

    fn wit_parts_to_internal(p: &WitChartParts) -> deneb_component::PartsConfig {
        deneb_component::PartsConfig {
            axis_x: p.axis_x.as_ref().map(wit_axis_style_to_internal),
            axis_y: p.axis_y.as_ref().map(wit_axis_style_to_internal),
            grid: p.grid.as_ref().map(|g| deneb_component::GridStyle {
                show: g.show,
                x: g.x,
                y: g.y,
            }),
            legend: p
                .legend
                .as_ref()
                .map(|l| deneb_component::LegendPartConfig {
                    show: l.show,
                    position: l.position.clone(),
                    max_rows: l.max_rows,
                    click_toggle: l.click_toggle,
                }),
            title: p
                .title
                .as_ref()
                .map(|t| deneb_component::PartToggle { show: t.show }),
            annotations: p
                .annotations
                .as_ref()
                .map(|a| deneb_component::PartToggle { show: a.show }),
        }
    }

    fn wit_transition_to_internal(t: &WitTransitionConfig) -> deneb_component::TransitionConfig {
        deneb_component::TransitionConfig {
            kind: match t.kind {
                WitTransitionKind::None => deneb_component::TransitionKind::None,
                WitTransitionKind::Update => deneb_component::TransitionKind::Update,
                WitTransitionKind::Morph => deneb_component::TransitionKind::Morph,
            },
            duration_ms: t.duration_ms,
            easing: t.easing.clone(),
            stagger_ms: t.stagger_ms,
            match_kind: match t.match_kind.unwrap_or(WitMatchKind::Key) {
                WitMatchKind::Key => deneb_component::MatchKind::Key,
                WitMatchKind::Index => deneb_component::MatchKind::Index,
            },
        }
    }

    fn wit_tooltip_to_internal(t: &WitTooltipConfig) -> deneb_component::TooltipConfig {
        deneb_component::TooltipConfig {
            trigger: match t.trigger {
                WitTooltipTrigger::None => deneb_component::TooltipTrigger::None,
                WitTooltipTrigger::Item => deneb_component::TooltipTrigger::Item,
                WitTooltipTrigger::Axis => deneb_component::TooltipTrigger::Axis,
            },
            title: t.title.clone(),
            rows: t
                .rows
                .iter()
                .map(|r| deneb_component::TooltipRowTemplate {
                    label: r.label.clone(),
                    value: r.value.clone(),
                    format: r.format.clone(),
                })
                .collect(),
            value_format: t.value_format.clone(),
            share: t.share,
            path: t.path.clone(),
        }
    }

    fn wit_zoom_to_internal(z: &WitZoomConfig) -> deneb_component::ZoomConfig {
        deneb_component::ZoomConfig {
            enabled: z.enabled,
            x: z.x.unwrap_or(true),
            y: z.y.unwrap_or(true),
            pinch: z.pinch.unwrap_or(true),
            pan: z.pan.unwrap_or(true),
            min_span: z.min_span.unwrap_or(0.02),
            reset_on_double_click: z.reset_on_double_click.unwrap_or(true),
        }
    }

    fn wit_layer_to_internal(
        l: &WitChartLayer,
    ) -> Result<deneb_component::OverlayLayer, ConvertError> {
        let (mark, band, error_bar) = match l.mark.as_str() {
            "band" => (deneb_component::Mark::Area, true, false),
            "errorbar" => (deneb_component::Mark::Scatter, false, true),
            other => {
                let mark = str_to_mark(other)?;
                if !matches!(
                    mark,
                    deneb_component::Mark::Bar
                        | deneb_component::Mark::Line
                        | deneb_component::Mark::Area
                        | deneb_component::Mark::Scatter
                ) {
                    return Err(ConvertError::TypeMismatch(format!(
                        "layer `{}` mark `{}` is not supported for overlay composition (bar/line/area/scatter/band/errorbar)",
                        l.key, l.mark
                    )));
                }
                (mark, false, false)
            }
        };
        if l.key.trim().is_empty() {
            return Err(ConvertError::TypeMismatch(
                "layer key must not be empty".into(),
            ));
        }
        Ok(deneb_component::OverlayLayer {
            key: l.key.clone(),
            mark,
            y_field: l.y_field.clone(),
            color_field: l.color_field.clone(),
            series_style: l
                .series_style
                .iter()
                .map(wit_series_style_to_internal)
                .collect(),
            axis: l.axis.as_ref().map(wit_axis_style_to_internal),
            value_labels: l
                .value_labels
                .as_ref()
                .map(|vl| deneb_component::ValueLabelsConfig {
                    bubble: vl.bubble,
                    color: vl.color.clone(),
                    format: vl.format.clone(),
                    font_size: vl.font_size,
                    padding: vl.padding,
                    only: vl.only.clone(),
                }),
            interpolate: l.interpolate.map(|m| match m {
                WitInterpolateMethod::Linear => deneb_component::Interpolate::Linear,
                WitInterpolateMethod::Monotone => deneb_component::Interpolate::Monotone,
                WitInterpolateMethod::Step => deneb_component::Interpolate::Step,
                WitInterpolateMethod::Basis => deneb_component::Interpolate::Basis,
            }),
            tooltip_label: l.tooltip_label.clone(),
            y_field_to: l.y_field_to.clone(),
            band,
            error_bar,
            label_rules: l
                .label_rules
                .iter()
                .map(wit_label_rule_to_internal)
                .collect(),
        })
    }

    fn wit_annotation_to_internal(a: &WitChartAnnotation) -> deneb_component::Annotation {
        deneb_component::Annotation {
            kind: a.kind.clone(),
            axis: a.axis.clone(),
            value: a.value,
            value_to: a.value_to,
            x: a.x,
            y: a.y,
            category: a.category.clone(),
            text: a.text.clone(),
            color: a.color.clone(),
            fill_opacity: a.fill_opacity,
            stroke_width: a.stroke_width,
            dash: a.dash.clone(),
            position: a.position.clone(),
            id: a.id.clone(),
        }
    }

    fn wit_color_scale_to_internal(c: &WitColorScaleConfig) -> deneb_component::ColorScaleConfig {
        deneb_component::ColorScaleConfig {
            kind: c.kind.clone(),
            domain_min: c.domain_min,
            domain_max: c.domain_max,
            steps: c.steps,
            thresholds: c.thresholds.clone(),
            colors: c.colors.clone(),
            missing_color: c.missing_color.clone(),
        }
    }

    fn wit_label_rule_to_internal(r: &WitLabelRule) -> deneb_component::LabelRule {
        deneb_component::LabelRule {
            mode: r.mode.clone(),
            count: r.count,
            field: r.field.clone(),
            position: r.position.clone(),
            format: r.format.clone(),
            threshold: r.threshold,
            operator: r.operator.clone(),
            color: r.color.clone(),
        }
    }

    fn wit_condition_to_internal(c: &WitConditionRule) -> deneb_component::ConditionRule {
        deneb_component::ConditionRule {
            field: c.field.clone(),
            operator: c.operator.clone(),
            value: c.value,
            value_to: c.value_to,
            color: c.color.clone(),
            opacity: c.opacity,
            series: c.series.clone(),
        }
    }

    fn wit_series_style_to_internal(s: &WitSeriesStyle) -> deneb_component::SeriesStyle {
        deneb_component::SeriesStyle {
            field_value: s.field_value.clone(),
            color: s.color.clone(),
            stroke_width: s.stroke_width,
            dash: s.dash.clone(),
            pattern: s.pattern.map(|p| match p {
                WitFillPattern::Solid => deneb_component::FillPattern::Solid,
                WitFillPattern::Hatch => deneb_component::FillPattern::Hatch,
            }),
            fill_opacity: s.fill_opacity,
            pattern_cap: s.pattern_cap,
            point: s.point,
            pattern_color: s.pattern_color.clone(),
            pattern_spacing: s.pattern_spacing,
            fill_gradient: s
                .fill_gradient
                .as_ref()
                .map(|g| deneb_component::FillGradient {
                    horizontal: g.direction.as_deref() == Some("horizontal"),
                    stops: g
                        .stops
                        .iter()
                        .map(|st| deneb_core::GradientStop::new(st.pos, st.color.clone()))
                        .collect(),
                }),
        }
    }

    fn wit_mark_label_to_internal(l: &WitMarkLabel) -> deneb_component::MarkLabelConfig {
        deneb_component::MarkLabelConfig {
            text: l.text.clone(),
            format: l.format.clone(),
            position: l.position.clone(),
            color: l.color.clone(),
            background: l.background.clone(),
            font_size: l.font_size,
            padding: l.padding,
        }
    }

    fn wit_mark_point_to_internal(p: &WitMarkPoint) -> deneb_component::MarkPoint {
        deneb_component::MarkPoint {
            id: p.id.clone(),
            kind: p.kind.clone(),
            field: p.field.clone(),
            series: p.series.clone(),
            value: p.value,
            x: p.x,
            category: p.category.clone(),
            symbol: p.symbol.clone(),
            color: p.color.clone(),
            size: p.size,
            label: p.label.as_ref().map(wit_mark_label_to_internal),
        }
    }

    fn wit_mark_line_to_internal(l: &WitMarkLine) -> deneb_component::MarkLine {
        deneb_component::MarkLine {
            id: l.id.clone(),
            kind: l.kind.clone(),
            field: l.field.clone(),
            series: l.series.clone(),
            value: l.value,
            axis: l.axis.clone(),
            color: l.color.clone(),
            dash: l.dash.clone(),
            stroke_width: l.stroke_width,
            start_dot: l.start_dot.unwrap_or(false),
            end_arrow: l.end_arrow.unwrap_or(false),
            label_position: l.label_position.clone(),
            label: l.label.as_ref().map(wit_mark_label_to_internal),
        }
    }

    fn wit_data_zoom_to_internal(d: &WitDataZoomConfig) -> deneb_component::DataZoomConfig {
        deneb_component::DataZoomConfig {
            axis: match d.axis {
                WitDataZoomAxis::X => deneb_component::DataZoomAxis::X,
                WitDataZoomAxis::Y => deneb_component::DataZoomAxis::Y,
            },
            show: d.show.unwrap_or(true),
            start: d.start.unwrap_or(0.0).clamp(0.0, 1.0),
            end: d.end.unwrap_or(1.0).clamp(0.0, 1.0),
            size: d.size,
            mini_chart: d.mini_chart,
            color: d.color.clone(),
            background: d.background.clone(),
        }
    }

    /// WIT axis-style → 内部 AxisStyle(v5)
    fn wit_axis_style_to_internal(s: &WitAxisStyle) -> deneb_component::AxisStyle {
        deneb_component::AxisStyle {
            show: s.show,
            position: s.position.map(|p| match p {
                WitAxisPosition::Left => deneb_component::AxisPosition::Left,
                WitAxisPosition::Right => deneb_component::AxisPosition::Right,
                WitAxisPosition::Top => deneb_component::AxisPosition::Top,
                WitAxisPosition::Bottom => deneb_component::AxisPosition::Bottom,
            }),
            format: s.format.clone(),
            // nice-domain 面
            max: s.max,
            nice: s.nice,
            // v5 轴面扩:数值格式符 / 标题 / band 内边距 / 显式刻度值 /
            // group 子带内边距
            number_format: s.number_format.clone(),
            title: s.title.clone(),
            band_padding: s.band_padding,
            values: s.values.clone(),
            group_padding: s.group_padding,
            tick_count: s.tick_count,
            label_rotate: s.label_rotate,
            time_format: s.time_format.clone(),
            unit: s.unit.clone(),
        }
    }

    /// FillStyle → WitPaint(渐变无损;径向渐变回退首停止色 — v2 已知限制)
    fn fill_style_to_paint(fill: Option<deneb_core::FillStyle>) -> Option<WitPaint> {
        match fill {
            Some(deneb_core::FillStyle::Color(c)) => Some(WitPaint::Solid(c)),
            Some(deneb_core::FillStyle::Gradient(g)) => match g.kind {
                deneb_core::GradientKind::Linear { x0, y0, x1, y1 } => {
                    Some(WitPaint::Gradient(WitLinearGradient {
                        x0,
                        y0,
                        x1,
                        y1,
                        stops: g
                            .stops
                            .iter()
                            .map(|s| WitGradientStop {
                                pos: s.offset,
                                color: s.color.clone(),
                            })
                            .collect(),
                    }))
                }
                deneb_core::GradientKind::Radial { .. } => {
                    g.stops.first().map(|s| WitPaint::Solid(s.color.clone()))
                }
            },
            _ => None,
        }
    }

    /// StrokeStyle → (WitPaint, 显式线宽)。
    ///
    /// `WithWidth` 携带语义线宽(如选中 outline 的 `ChartAnim::outline_width`);
    /// 普通 `Color` 返回 None,由调用方回退主题默认线宽。
    fn stroke_style_to_paint(
        stroke: Option<deneb_core::StrokeStyle>,
    ) -> (Option<WitPaint>, Option<f64>) {
        match stroke {
            Some(deneb_core::StrokeStyle::Color(c)) => (Some(WitPaint::Solid(c)), None),
            Some(deneb_core::StrokeStyle::WithWidth { color, width }) => {
                (Some(WitPaint::Solid(color)), Some(width))
            }
            _ => (None, None),
        }
    }

    /// TextStyle → WitFontDesc(无损子集;features 通道暂无内部来源,恒 None)
    fn text_style_to_font(style: &deneb_core::TextStyle) -> WitFontDesc {
        let weight = match style.font_weight {
            deneb_core::FontWeight::Normal => None,
            deneb_core::FontWeight::Bold => Some(700),
            deneb_core::FontWeight::Number(n) => Some(n),
        };
        WitFontDesc {
            family: Some(style.font_family.clone()),
            weight,
            italic: matches!(style.font_style, deneb_core::FontStyle::Italic),
            features: None,
        }
    }

    /// 文本指令的填充色(纯色提取;渐变文字取首停止色)
    fn text_fill_color(fill: &deneb_core::FillStyle) -> String {
        match fill {
            deneb_core::FillStyle::Color(c) => c.clone(),
            deneb_core::FillStyle::Gradient(g) => g
                .stops
                .first()
                .map(|s| s.color.clone())
                .unwrap_or_else(|| "#000".to_string()),
            deneb_core::FillStyle::None => "#000".to_string(),
        }
    }

    /// 内部 DrawCmd 转换为展平的 WIT DrawCmd 列表(canvas@2.0.0:per-corner 圆角/
    /// dash/line-cap/命令 id 无损传出;anims 由会话层附着,此处恒空)
    ///
    /// `default_stroke_width`:普通 `StrokeStyle::Color` 不携带线宽,描边出现时以
    /// 主题默认线宽传出;`StrokeStyle::WithWidth`(如选中 outline)的显式线宽优先。
    #[allow(clippy::too_many_arguments)]
    pub fn draw_cmd_to_wit_draw_cmd_flat(
        cmd: DrawCmd,
        depth: u32,
        default_stroke_width: f64,
    ) -> Vec<WitDrawCmd> {
        match cmd {
            DrawCmd::Rect {
                x,
                y,
                width,
                height,
                fill,
                stroke,
                corner_radius,
                corner_radii,
                id,
            } => {
                let (stroke_paint, stroke_w) = stroke_style_to_paint(stroke);
                vec![WitDrawCmd {
                    cmd_type: "rect".to_string(),
                    params: vec![x, y, width, height],
                    fill: fill_style_to_paint(fill),
                    stroke_width: stroke_w
                        .or_else(|| stroke_paint.is_some().then_some(default_stroke_width)),
                    stroke: stroke_paint,
                    corner_radius,
                    corner_radii,
                    dash: None,
                    line_cap: None,
                    shadow: None,
                    text_content: None,
                    font: None,
                    group_depth: depth,
                    id,
                    anims: Vec::new(),
                    fill_gradient_along: None,
                }]
            }
            DrawCmd::Circle {
                cx,
                cy,
                r,
                fill,
                stroke,
                id,
            } => {
                let (stroke_paint, stroke_w) = stroke_style_to_paint(stroke);
                vec![WitDrawCmd {
                    cmd_type: "circle".to_string(),
                    params: vec![cx, cy, r],
                    fill: fill_style_to_paint(fill),
                    stroke_width: stroke_w
                        .or_else(|| stroke_paint.is_some().then_some(default_stroke_width)),
                    stroke: stroke_paint,
                    corner_radius: None,
                    corner_radii: None,
                    dash: None,
                    line_cap: None,
                    shadow: None,
                    text_content: None,
                    font: None,
                    group_depth: depth,
                    id,
                    anims: Vec::new(),
                    fill_gradient_along: None,
                }]
            }
            DrawCmd::Arc {
                cx,
                cy,
                r,
                start_angle,
                end_angle,
                fill,
                stroke,
                id,
            } => {
                let (stroke_paint, stroke_w) = stroke_style_to_paint(stroke);
                vec![WitDrawCmd {
                    cmd_type: "arc".to_string(),
                    params: vec![cx, cy, r, start_angle, end_angle],
                    fill: fill_style_to_paint(fill),
                    stroke_width: stroke_w
                        .or_else(|| stroke_paint.is_some().then_some(default_stroke_width)),
                    stroke: stroke_paint,
                    corner_radius: None,
                    corner_radii: None,
                    dash: None,
                    line_cap: None,
                    shadow: None,
                    text_content: None,
                    font: None,
                    group_depth: depth,
                    id,
                    anims: Vec::new(),
                    fill_gradient_along: None,
                }]
            }
            DrawCmd::Text {
                x,
                y,
                content,
                style,
                anchor,
                baseline,
            } => {
                // params: [x, y, font_size, anchor(0=Start,1=Middle,2=End), baseline(0=Top,1=Middle,2=Bottom,3=Alphabetic), rotation-deg(顺时针,绕 anchor 点)]
                let anchor_code = match anchor {
                    deneb_core::TextAnchor::Start => 0.0,
                    deneb_core::TextAnchor::Middle => 1.0,
                    deneb_core::TextAnchor::End => 2.0,
                };
                let baseline_code = match baseline {
                    deneb_core::TextBaseline::Top => 0.0,
                    deneb_core::TextBaseline::Middle => 1.0,
                    deneb_core::TextBaseline::Bottom => 2.0,
                    deneb_core::TextBaseline::Alphabetic => 3.0,
                };
                vec![WitDrawCmd {
                    cmd_type: "text".to_string(),
                    params: vec![
                        x,
                        y,
                        style.font_size,
                        anchor_code,
                        baseline_code,
                        style.rotation,
                    ],
                    fill: Some(WitPaint::Solid(text_fill_color(&style.fill))),
                    stroke: None,
                    stroke_width: None,
                    corner_radius: None,
                    corner_radii: None,
                    dash: None,
                    line_cap: None,
                    shadow: None,
                    text_content: Some(content),
                    font: Some(text_style_to_font(&style)),
                    group_depth: depth,
                    id: None,
                    anims: Vec::new(),
                    fill_gradient_along: None,
                }]
            }
            DrawCmd::Path {
                segments,
                fill,
                stroke,
                dash,
                line_cap,
                id,
            } => {
                // 编码 PathSegment 到 params 数组
                // 格式：[type_code, ...coords] 逐段拼接
                // 0=MoveTo(x,y), 1=LineTo(x,y), 2=BezierTo(cp1x,cp1y,cp2x,cp2y,x,y),
                // 3=QuadraticTo(cpx,cpy,x,y), 4=Arc(cx,cy,r,start,end,ccw), 5=Close
                let mut params = Vec::new();
                for seg in &segments {
                    match seg {
                        deneb_core::PathSegment::MoveTo(x, y) => {
                            params.extend_from_slice(&[0.0, *x, *y])
                        }
                        deneb_core::PathSegment::LineTo(x, y) => {
                            params.extend_from_slice(&[1.0, *x, *y])
                        }
                        deneb_core::PathSegment::BezierTo(cp1x, cp1y, cp2x, cp2y, x, y) => {
                            params.extend_from_slice(&[2.0, *cp1x, *cp1y, *cp2x, *cp2y, *x, *y]);
                        }
                        deneb_core::PathSegment::QuadraticTo(cpx, cpy, x, y) => {
                            params.extend_from_slice(&[3.0, *cpx, *cpy, *x, *y]);
                        }
                        deneb_core::PathSegment::Arc(cx, cy, r, start, end, ccw) => {
                            params.extend_from_slice(&[
                                4.0,
                                *cx,
                                *cy,
                                *r,
                                *start,
                                *end,
                                if *ccw { 1.0 } else { 0.0 },
                            ]);
                        }
                        deneb_core::PathSegment::Close => params.push(5.0),
                    }
                }

                let (stroke_paint, stroke_w) = stroke_style_to_paint(stroke);
                vec![WitDrawCmd {
                    cmd_type: "path".to_string(),
                    params,
                    fill: fill_style_to_paint(fill),
                    stroke_width: stroke_w
                        .or_else(|| stroke_paint.is_some().then_some(default_stroke_width)),
                    stroke: stroke_paint,
                    corner_radius: None,
                    corner_radii: None,
                    dash,
                    line_cap,
                    shadow: None,
                    text_content: None,
                    font: None,
                    group_depth: depth,
                    id,
                    anims: Vec::new(),
                    fill_gradient_along: None,
                }]
            }
            DrawCmd::Group { label: _, items } => items
                .into_iter()
                .flat_map(|c| draw_cmd_to_wit_draw_cmd_flat(c, depth + 1, default_stroke_width))
                .collect(),
        }
    }

    /// 内部 LayerKind 转换为字符串
    pub fn layer_kind_to_str(kind: LayerKind) -> String {
        match kind {
            LayerKind::Background => "background".to_string(),
            LayerKind::Grid => "grid".to_string(),
            LayerKind::Axis => "axis".to_string(),
            LayerKind::Data => "data".to_string(),
            LayerKind::Legend => "legend".to_string(),
            LayerKind::Title => "title".to_string(),
            LayerKind::Annotation => "annotation".to_string(),
        }
    }

    /// 内部 HitRegion 转换为 WIT HitRegion(datum 数据随行传出,供宿主 tooltip;
    /// hover 声明式效果随行传出,宿主对 draw-cmd.id == index 的指令采样渲染)
    pub fn hit_region_to_wit_hit_region(region: HitRegion) -> WitHitRegion {
        let datum: Vec<WitFieldValue> = region
            .data
            .iter()
            .map(|v| field_value_to_wit_field_value(v.clone()))
            .collect();
        WitHitRegion {
            index: region.index as u32,
            series: region.series.map(|s| s as u32),
            bounds_x: region.bounds.x,
            bounds_y: region.bounds.y,
            bounds_w: region.bounds.width,
            bounds_h: region.bounds.height,
            datum,
            hover: region.hover.map(|h| WitHoverEffect {
                kind: h.kind,
                params: h.params,
            }),
            datum_key: None,
            series_key: None,
            part: "mark".to_string(),
            datum_fields: Vec::new(),
            tooltip: None,
            ..Default::default()
        }
    }

    /// 内部 Layer 转换为 WIT Layer(v2:hit-regions 不再嵌入层;dirty 由调用方标注)
    pub fn layer_to_wit_layer(layer: Layer, dirty: bool, default_stroke_width: f64) -> WitLayer {
        let commands: Vec<WitDrawCmd> = layer
            .commands
            .semantic
            .into_iter()
            .flat_map(|c| draw_cmd_to_wit_draw_cmd_flat(c, 0, default_stroke_width))
            .collect();

        WitLayer {
            kind: layer_kind_to_str(layer.kind),
            dirty,
            z_index: layer.z_index,
            commands,
            opts: None,
        }
    }

    /// 内部 ChartOutput 转换为 WIT RenderResult(全部层标 dirty — 全量渲染路径)
    pub fn chart_output_to_wit_render_result(
        output: ChartOutput,
        default_stroke_width: f64,
    ) -> WitRenderResult {
        let layers = output
            .layers
            .all()
            .iter()
            .cloned()
            .map(|layer| layer_to_wit_layer(layer, true, default_stroke_width))
            .collect();
        WitRenderResult {
            layers,
            part_regions: Vec::new(),
            ..Default::default()
        }
    }
}

/// 库调用模式 API
pub mod lib_mode {
    use super::convert::*;
    use super::wit_types::*;
    use crate::session::render_mark_static;
    use deneb_component::theme::Theme;

    /// 解析数据
    pub fn parse_data(data: &[u8], format: &str) -> Result<WitDataTable, String> {
        let table = match format.to_lowercase().as_str() {
            "csv" => {
                #[cfg(feature = "csv")]
                {
                    let data_str =
                        std::str::from_utf8(data).map_err(|e| format!("Invalid UTF-8: {}", e))?;
                    deneb_core::parser::csv::parse_csv(data_str).map_err(|e| e.to_string())?
                }
                #[cfg(not(feature = "csv"))]
                {
                    return Err("CSV format not enabled".to_string());
                }
            }
            "json" => {
                #[cfg(feature = "json")]
                {
                    let data_str =
                        std::str::from_utf8(data).map_err(|e| format!("Invalid UTF-8: {}", e))?;
                    deneb_core::parser::json::parse_json(data_str).map_err(|e| e.to_string())?
                }
                #[cfg(not(feature = "json"))]
                {
                    return Err("JSON format not enabled".to_string());
                }
            }
            "arrow" => {
                #[cfg(feature = "arrow-format")]
                {
                    deneb_core::parser::arrow::parse_arrow_ipc(data).map_err(|e| e.to_string())?
                }
                #[cfg(not(feature = "arrow-format"))]
                {
                    return Err("Arrow format not enabled".to_string());
                }
            }
            "parquet" => {
                #[cfg(feature = "parquet-format")]
                {
                    deneb_core::parser::parquet::parse_parquet(data).map_err(|e| e.to_string())?
                }
                #[cfg(not(feature = "parquet-format"))]
                {
                    return Err("Parquet format not enabled".to_string());
                }
            }
            _ => return Err(format!("Unsupported format: {}", format)),
        };

        Ok(data_table_to_wit_data_table(&table))
    }

    /// 使用预解析的 WitDataTable 渲染图表(单发路径;主题为 DefaultTheme — 有状态会话见 session 模块)
    pub fn render_from_wit_table(
        wit_table: WitDataTable,
        spec: WitChartSpec,
    ) -> Result<WitRenderResult, String> {
        let table = wit_data_table_to_data_table(wit_table).map_err(|e| e.to_string())?;
        let chart_spec = wit_chart_spec_with_table(&spec, &table).map_err(|e| e.to_string())?;

        let theme = deneb_component::DefaultTheme;
        let output = render_mark_static(&chart_spec, &theme, &table)?;

        Ok(chart_output_to_wit_render_result(
            output,
            theme.default_stroke_width(),
        ))
    }

    /// 渲染图表
    pub fn render(
        data: &[u8],
        format: &str,
        spec: WitChartSpec,
    ) -> Result<WitRenderResult, String> {
        let wit_table = parse_data(data, format)?;
        render_from_wit_table(wit_table, spec)
    }

    /// 命中测试(v2:对命中区列表做 AABB — 宿主侧调用的参考实现)
    pub fn hit_test(regions: &[WitHitRegion], x: f64, y: f64, tolerance: f64) -> Option<u32> {
        for region in regions {
            let bounds = deneb_core::BoundingBox::new(
                region.bounds_x,
                region.bounds_y,
                region.bounds_w,
                region.bounds_h,
            );

            // 检查点是否在包围盒内（考虑 tolerance）
            let expanded = bounds.expand(tolerance);
            if expanded.contains(x, y) {
                return Some(region.index);
            }
        }
        None
    }
}

/// 独立组件模式
pub mod component_mode {
    use super::lib_mode;
    use super::wit_types::*;
    use serde_json;

    /// 组件输入配置
    #[derive(Debug, serde::Deserialize)]
    pub struct ComponentInput {
        pub data: String, // base64 编码的字节
        pub format: String,
        pub spec: WitChartSpec,
    }

    /// 组件输出结果
    #[derive(Debug, serde::Serialize)]
    pub struct ComponentOutput {
        pub result: WitRenderResult,
    }

    /// 运行组件（从 stdin 读取配置，输出到 stdout）
    pub fn run_component() -> Result<(), String> {
        use std::io::{self, Read};

        // 1. 从 stdin 读取 JSON 配置
        let mut input_str = String::new();
        io::stdin()
            .read_to_string(&mut input_str)
            .map_err(|e| format!("Failed to read stdin: {}", e))?;

        // 2. 解析配置
        let input: ComponentInput = serde_json::from_str(&input_str)
            .map_err(|e| format!("Failed to parse input JSON: {}", e))?;

        // 3. 解码数据
        use base64::Engine;
        let data_bytes = base64::engine::general_purpose::STANDARD
            .decode(&input.data)
            .map_err(|e| format!("Failed to decode base64 data: {}", e))?;

        // 4. 调用渲染
        let result = lib_mode::render(&data_bytes, &input.format, input.spec)?;

        // 5. 输出结果到 stdout
        let output = ComponentOutput { result };
        let output_json = serde_json::to_string_pretty(&output)
            .map_err(|e| format!("Failed to serialize output: {}", e))?;

        println!("{}", output_json);
        Ok(())
    }
}

// 重新导出 WIT 类型
pub use lib_mode::*;
pub use wit_types::*;
