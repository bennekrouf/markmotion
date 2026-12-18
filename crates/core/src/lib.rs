//! MarkMotion's engine: read a logo SVG, measure what can move in it, and compute the
//! motion frame by frame. Rendering lives in markmotion-render.

pub mod analyze;
pub mod geom;
pub mod motion;
pub mod svg;

pub use analyze::{analyze, Logo};
pub use motion::{ColorMode, DotState, Params, Plan, Variant};
pub use svg::{parse_svg, Pt};
