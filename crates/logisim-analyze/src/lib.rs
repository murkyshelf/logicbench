//! Combinational analysis: Boolean expressions, operator-precedence parser,
//! 6 output notations, truth tables with wildcard row compaction,
//! Quine-McCluskey + Petrick minimizer, K-map grouping, `.txt`/`.csv`/`.tex` I/O,
//! and Circuit <-> TruthTable synthesis.

pub mod circuit_io;
pub mod file;
pub mod minimizer;
pub mod model;
pub mod parser;

pub use circuit_io::{analyze_circuit, build_circuit, AnalyzeError};
pub use file::{export_csv, export_latex, export_text, import_csv, import_text};
pub use minimizer::{compute_kmap_groups, compute_minimal, Implicant, KMapGroup};
pub use model::{
    AnalyzerModel, Entry, Expression, Notation, OutputFormat, TruthTable, TruthTableRow, Var,
    VariableList, MAX_INPUTS, MAX_OUTPUTS,
};
pub use parser::{parse_expression, parse_maybe_assignment};
