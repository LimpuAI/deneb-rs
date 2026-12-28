// deneb-core: 纯计算核心，提供数据类型、渲染指令、比例尺等基础能力
//
// 本 crate 是 deneb-rs 可视化库的核心，不依赖任何前端框架或运行时，
// 仅负责数据转换和 Canvas 2D 指令生成。

#![warn(missing_docs)]
#![warn(clippy::all)]

//! # deneb-core
//!
//! 纯计算核心，提供数据类型、渲染指令、比例尺等基础能力。
//!
//! 本 crate 是 deneb-rs 可视化库的核心，不依赖任何前端框架或运行时，
//! 仅负责数据转换和 Canvas 2D 指令生成。

pub mod algorithm;
pub mod anim;
pub mod color;
pub mod data;
pub mod error;
pub mod instruction;
pub mod interaction;
pub mod layer;
pub mod palette;
pub mod parser;
pub mod scale;
pub mod style;

// 重新导出常用类型
pub use algorithm::*;
pub use anim::{alpha_fill, brighten_fill, lerp, ChartAnim, Easing, InteractionState, MarkAnim};
pub use color::{lighten, mix_toward, with_alpha, Rgba};
pub use data::{Column, DataTable, DataType, FieldValue, Schema};
pub use error::{CoreError, DataFormat};
pub use instruction::{CanvasOp, DrawCmd, PathSegment, RenderOutput};
pub use interaction::{BoundingBox, HitRegion, HitResult, HoverEffect};
pub use interaction::{CoordLookup, SimpleLookup};
pub use layer::{Layer, LayerKind, RenderLayers};
pub use palette::adaptive_palette;
pub use parser::*;
pub use scale::{
    BandScale, LinearScale, LogScale, OrdinalScale, Scale, ScaleDomain, ScaleRange, TimeScale,
};
pub use style::{FillStyle, Gradient, GradientKind, GradientStop, StrokeStyle};
pub use style::{FontStyle, FontWeight, TextAnchor, TextBaseline, TextStyle};
