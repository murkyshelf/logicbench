use crate::{BitWidth, Value};
use serde::{Deserialize, Serialize};
use thiserror::Error;

#[derive(Debug, Error)]
#[error("test vector parse error: {0}")]
pub struct TestVectorError(pub String);

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TestVectorColumn {
    pub name: String,
    pub width: BitWidth,
    pub is_clock: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum TestVectorCell {
    Value(Value),
    DontCare,
    Float,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TestVectorRow {
    pub set: usize,
    pub seq: usize,
    pub values: Vec<TestVectorCell>,
}

/// Parsed Logisim test vector file (`--test-vector` / GUI TestBench).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TestVector {
    pub columns: Vec<TestVectorColumn>,
    pub rows: Vec<TestVectorRow>,
}

impl TestVector {
    /// Parses a test vector text file matching Java `com.cburch.logisim.data.TestVector`.
    pub fn parse(text: &str) -> Result<Self, TestVectorError> {
        let mut header_tokens: Option<Vec<String>> = None;
        let mut data_lines: Vec<(usize, Vec<String>)> = Vec::new();

        for (idx, raw_line) in text.lines().enumerate() {
            let clean = match raw_line.find('#') {
                Some(pos) => &raw_line[..pos],
                None => raw_line,
            };
            let tokens: Vec<String> = clean.split_whitespace().map(|s| s.to_string()).collect();
            if tokens.is_empty() {
                continue;
            }
            if header_tokens.is_none() {
                header_tokens = Some(tokens);
            } else {
                data_lines.push((idx + 1, tokens));
            }
        }

        let hdr = header_tokens
            .ok_or_else(|| TestVectorError("TestVector: missing header line".to_string()))?;

        let mut set_col: Option<usize> = None;
        let mut seq_col: Option<usize> = None;
        let mut columns = Vec::new();
        let mut col_map = Vec::new();

        for (i, tok) in hdr.iter().enumerate() {
            let low = tok.to_ascii_lowercase();
            if low == "<set>" {
                if set_col.is_some() {
                    return Err(TestVectorError("duplicate <set> header".to_string()));
                }
                set_col = Some(i);
            } else if low == "<seq>" {
                if seq_col.is_some() {
                    return Err(TestVectorError("duplicate <seq> header".to_string()));
                }
                seq_col = Some(i);
            } else {
                let (name, width) = parse_header_pin(tok)?;
                let is_clock = name.eq_ignore_ascii_case("<clk>");
                col_map.push(i);
                columns.push(TestVectorColumn {
                    name,
                    width,
                    is_clock,
                });
            }
        }

        let mut rows = Vec::with_capacity(data_lines.len());
        let mut prev_set = 0usize;
        let mut prev_seq = 0usize;

        for (line_no, tokens) in data_lines {
            if tokens.len() != hdr.len() {
                return Err(TestVectorError(format!(
                    "line {line_no}: expected {} tokens, found {}",
                    hdr.len(),
                    tokens.len()
                )));
            }
            let set = match set_col {
                Some(idx) => tokens[idx].parse::<usize>().map_err(|_| {
                    TestVectorError(format!("line {line_no}: invalid <set> '{}'", tokens[idx]))
                })?,
                None => 0,
            };
            let seq = match seq_col {
                Some(idx) => tokens[idx].parse::<usize>().map_err(|_| {
                    TestVectorError(format!("line {line_no}: invalid <seq> '{}'", tokens[idx]))
                })?,
                None => 0,
            };

            // Enforce Java TestVector ordering constraints
            if set < prev_set {
                return Err(TestVectorError(format!(
                    "line {line_no}: <set> {set} decreased from {prev_set}"
                )));
            }
            if set == 0 && seq != 0 {
                return Err(TestVectorError(format!(
                    "line {line_no}: <set> == 0 requires <seq> == 0 (got {seq})"
                )));
            }
            if set != 0 && seq == 0 {
                return Err(TestVectorError(format!(
                    "line {line_no}: <set> != 0 requires <seq> != 0"
                )));
            }
            if set != 0 && set == prev_set && seq <= prev_seq {
                return Err(TestVectorError(format!(
                    "line {line_no}: <seq> {seq} must strictly increase within set {set} (prev {prev_seq})"
                )));
            }
            prev_set = set;
            prev_seq = seq;

            let mut values = Vec::with_capacity(columns.len());
            for (c_idx, &tok_idx) in col_map.iter().enumerate() {
                let raw = &tokens[tok_idx];
                let cell = if raw.eq_ignore_ascii_case("<DC>") {
                    TestVectorCell::DontCare
                } else if raw.eq_ignore_ascii_case("<FLOAT>") {
                    TestVectorCell::Float
                } else {
                    let v = Value::from_log_string(columns[c_idx].width, raw).map_err(|e| {
                        TestVectorError(format!("line {line_no} col '{}': {e}", columns[c_idx].name))
                    })?;
                    TestVectorCell::Value(v)
                };
                values.push(cell);
            }

            rows.push(TestVectorRow { set, seq, values });
        }

        Ok(Self { columns, rows })
    }
}

fn parse_header_pin(tok: &str) -> Result<(String, BitWidth), TestVectorError> {
    if let Some(open) = tok.find('[') {
        if let Some(close) = tok.strip_prefix(&tok[..open]).and_then(|_| tok.find(']')) {
            if close == tok.len() - 1 && open + 1 < close {
                let name = tok[..open].to_string();
                let w: u8 = tok[open + 1..close].parse().map_err(|_| {
                    TestVectorError(format!("invalid pin bit width in header '{tok}'"))
                })?;
                let bw = BitWidth::try_create(w)
                    .map_err(|e| TestVectorError(format!("header '{tok}': {e}")))?;
                if bw.width() == 0 {
                    return Err(TestVectorError(format!("header '{tok}' width must be 1..=64")));
                }
                return Ok((name, bw));
            }
        }
        return Err(TestVectorError(format!("malformed header token '{tok}'")));
    }
    Ok((tok.to_string(), BitWidth::ONE))
}
