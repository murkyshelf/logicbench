//! Vector graphics primitives, custom circuit appearances (`<appear>`),
//! dynamic appearance widgets, and SVG round-trip serialization.

pub mod appearance;
pub mod shapes;
pub mod svg;

pub use appearance::{AppearanceAnchor, AppearancePort, CircuitAppearance};
pub use shapes::{
    CanvasObject, DynamicKind, DynamicLabelPos, DynamicPath, DynamicPathSegment, HAlign,
    ImageScale, PaintType, VAlign,
};
