use thiserror::Error;

/// Unified error type for SPICE / LTspice parsing, conversion, and simulation.
#[derive(Debug, Error)]
pub enum SpiceError {
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),

    #[error("SPICE netlist parse error: {0}")]
    Parse(String),

    #[error("SPICE circuit import error: {0}")]
    Import(String),

    #[error("SPICE simulation error: {0}")]
    Sim(String),

    #[error("ngspice FFI error: {0}")]
    Ngspice(String),

    #[error("raw waveform file error: {0}")]
    Rawfile(String),

    #[error("LTspice .asc/.asy schematic error: {0}")]
    Asc(String),

    #[error("JSON serialization error: {0}")]
    Json(#[from] serde_json::Error),
}
