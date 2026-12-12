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
    AreaChart, BarChart, BoxPlotChart, CandlestickChart, ChartOutput, ChordChart, ContourChart,
    HeatmapChart, HistogramChart, LineChart, PieChart, RadarChart, SankeyChart, ScatterChart,
    StripChart, WaterfallChart,
};
pub use error::ComponentError;
pub use layout::{compute_layout, AxisLayout, LayoutResult, Orientation, PlotArea, TickCalculator};
pub use spec::{
    Aggregate, AxisConfig, AxisPosition, AxisStyle, BarMode, ChartSpec, ChartSpecBuilder, Encoding,
    Field, FillPattern, GridStyle, Interpolate, Mark, ReferenceAxis, ReferenceLine,
    ReferenceLineStyle, ReferenceValue, SeriesStyle, ValueLabelsConfig,
};
pub use theme::{
    CappuccinoTheme, DarkTheme, DefaultTheme, ForestTheme, LayoutConfig, Margin, NordicTheme,
    Theme, ThemeRecord, ThemeRecordTheme,
};

// 重新导出 deneb-core 的类型
pub use deneb_core;
