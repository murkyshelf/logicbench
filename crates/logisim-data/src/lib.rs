//! Core data types, 4-value logic signals, geometry, attributes, memory images,
//! test vectors, and preferences for Logisim-evolution.

pub mod attribute;
pub mod bit_width;
pub mod color;
pub mod direction;
pub mod geometry;
pub mod hex_file;
pub mod mem_contents;
pub mod pla_table;
pub mod prefs;
pub mod radix;
pub mod test_vector;
pub mod value;

pub use attribute::{
    AttributeDef, AttributeKind, AttributeSet, AttributeValue, StandardAttrs,
};
pub use bit_width::BitWidth;
pub use color::{Color, FontSpec, FontStyle};
pub use direction::Direction;
pub use geometry::{Bounds, Location};
pub use hex_file::{HexFileFormat, HexParseResult};
pub use mem_contents::MemContents;
pub use pla_table::PlaTable;
pub use prefs::{
    AppPreferences, CircuitAppearanceKind, GateShape, HdlLanguage, ProbeAppearance, SimQueueKind,
};
pub use radix::RadixOption;
pub use test_vector::{TestVector, TestVectorCell, TestVectorRow};
pub use value::Value;
