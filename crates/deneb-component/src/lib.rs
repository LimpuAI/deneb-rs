// deneb-component: Chart 类型实现层
//
// 本 crate 基于 deneb-core 提供的基础类型，实现各种具体的图表类型（柱状图、折线图等）。

#![warn(missing_docs)]
#![warn(clippy::all)]

//! # deneb-component
//!
//! Chart 类型实现层。
//!
//! 本 crate 基于 deneb-core 提供的基础类型，实现各种具体的图表类型（柱状图、折线图等）。

pub mod chart;
pub mod error;
pub mod layout;
pub mod spec;
pub mod theme;

pub use chart::{
    AreaChart, BarChart, BoxPlotChart, CalendarChart, CandlestickChart, ChartOutput, ChordChart,
    ContourChart, HeatmapChart, HistogramChart, LineChart, NetworkChart, ParallelChart, PieChart,
    RadarChart, SankeyChart, ScatterChart, StripChart, TreemapChart, WaterfallChart,
};
pub mod annotations;
pub mod conditions;
pub mod data_zoom;
pub mod mark;
pub mod presets;
pub mod scene;
pub mod tooltip_model;
pub mod transition;
pub use error::ComponentError;
pub use layout::{compute_layout, AxisLayout, LayoutResult, Orientation, PlotArea, TickCalculator};
pub use spec::{
    Aggregate, Annotation, AxisConfig, AxisPosition, AxisStyle, BarMode, ChartSpec,
    ChartSpecBuilder, ColorScaleConfig, ConditionRule, DataZoomAxis, DataZoomConfig, Encoding,
    Field, FillGradient, FillPattern, GridStyle, Interpolate, LabelRule, LegendPartConfig, Mark,
    MarkLabelConfig, MarkLine, MarkPoint, MatchKind, OverlayLayer, PartToggle, PartsConfig,
    ReferenceAxis, ReferenceLine, ReferenceLineStyle, ReferenceValue, SeriesStyle, SpecViewport,
    TooltipConfig, TooltipRowTemplate, TooltipTrigger, TransitionConfig, TransitionKind,
    ValueLabelsConfig, ZoomConfig,
};
pub use theme::{
    CappuccinoTheme, DarkTheme, DefaultTheme, ForestTheme, LayoutConfig, Margin, NordicTheme,
    Theme, ThemeRecord, ThemeRecordTheme,
};

// 重新导出 deneb-core 的类型
pub use deneb_core;
