use crate::model::{AnalyzerModel, Entry, Notation, Var, VariableList};
use crate::parser::parse_expression;
use std::collections::BTreeMap;
use thiserror::Error;

#[derive(Debug, Error)]
#[error("truth table file error: {0}")]
pub struct TableFileError(pub String);

pub fn import_text(text: &str) -> Result<AnalyzerModel, TableFileError> {
    let mut header_seen = false;
    let mut inputs = VariableList::default();
    let mut outputs = VariableList::default();
    let mut in_widths = Vec::new();
    let mut out_widths = Vec::new();
    let mut expr_lines = Vec::new();
    let mut rows: Vec<(Vec<String>, Vec<String>)> = Vec::new();

    for (line_no, raw_line) in text.lines().enumerate() {
        let code = match raw_line.find('#') {
            Some(pos) => &raw_line[..pos],
            None => raw_line,
        };
        let trimmed = code.trim();
        if trimmed.is_empty() {
            continue;
        }
        if trimmed
            .chars()
            .all(|c| matches!(c, '-' | '~' | '_' | '=' | '|' | ' '))
        {
            continue;
        }

        if !header_seen {
            let (left, right) = trimmed.split_once('|').ok_or_else(|| {
                TableFileError(format!("line {}: expected '|' in header", line_no + 1))
            })?;
            for tok in left.split_whitespace() {
                let v = parse_var_header(tok)?;
                in_widths.push(v.width);
                inputs.push(v).map_err(TableFileError)?;
            }
            for tok in right.split_whitespace() {
                let v = parse_var_header(tok)?;
                out_widths.push(v.width);
                outputs.push(v).map_err(TableFileError)?;
            }
            header_seen = true;
            continue;
        }

        if trimmed.contains('|') {
            let (left, right) = trimmed.split_once('|').unwrap();
            let in_toks: Vec<String> = left.split_whitespace().map(|s| s.to_string()).collect();
            let out_toks: Vec<String> = right.split_whitespace().map(|s| s.to_string()).collect();
            if in_toks.len() != in_widths.len() || out_toks.len() != out_widths.len() {
                return Err(TableFileError(format!(
                    "line {}: column count mismatch",
                    line_no + 1
                )));
            }
            rows.push((in_toks, out_toks));
        } else if trimmed.contains('=') {
            expr_lines.push(trimmed.to_string());
        }
    }

    if !header_seen {
        return Err(TableFileError("missing header line".to_string()));
    }

    let mut model = AnalyzerModel::new();
    model.reset_variables(inputs, outputs);
    let in_bits = model.inputs.total_bits();

    for (in_toks, out_toks) in rows {
        let in_entries = expand_var_tokens(&in_toks, &in_widths)?;
        let out_entries = expand_var_tokens(&out_toks, &out_widths)?;
        let mut dc_mask = 0usize;
        let mut base = 0usize;
        for (bit_idx, &e) in in_entries.iter().enumerate() {
            let bit = 1usize << (in_bits - 1 - bit_idx);
            match e {
                Entry::Zero => {}
                Entry::One => base |= bit,
                Entry::DontCare => dc_mask |= bit,
                _ => {
                    return Err(TableFileError(
                        "invalid input entry in truth table row".to_string(),
                    ));
                }
            }
        }
        for row_idx in 0..(1usize << in_bits) {
            if (row_idx & !dc_mask) == (base & !dc_mask) {
                for (col, &oe) in out_entries.iter().enumerate() {
                    model.table.set(row_idx, col, oe);
                }
            }
        }
    }

    for line in expr_lines {
        if let Some((lhs, rhs)) = line.split_once('=') {
            let out_name = lhs.trim();
            if let Some(col) = model.outputs.index_of_bit(out_name) {
                if let Ok(expr) = parse_expression(rhs) {
                    model.expressions[col] = Some(expr);
                    model.apply_expression_to_table(col);
                }
            }
        }
    }

    model.table.compact_visible_rows();
    model.recompute_minimal_all();
    Ok(model)
}

pub fn export_text(model: &AnalyzerModel) -> String {
    let mut out = String::from("# Truth table\n");
    let in_hdr: Vec<String> = model.inputs.vars.iter().map(Var::header_string).collect();
    let out_hdr: Vec<String> = model.outputs.vars.iter().map(Var::header_string).collect();
    out.push_str(&format!("{} | {}\n", in_hdr.join(" "), out_hdr.join(" ")));
    out.push_str(&"-".repeat(in_hdr.join(" ").len() + out_hdr.join(" ").len() + 3));
    out.push('\n');

    let in_bits = model.inputs.total_bits();
    for vis in &model.table.visible_rows {
        let mut in_cells = Vec::new();
        let mut bit_off = 0usize;
        for v in &model.inputs.vars {
            let mut s = String::new();
            for _ in 0..v.width {
                let bit = 1usize << (in_bits - 1 - bit_off);
                if (vis.dc_mask & bit) != 0 {
                    s.push('-');
                } else if (vis.base_index & bit) != 0 {
                    s.push('1');
                } else {
                    s.push('0');
                }
                bit_off += 1;
            }
            in_cells.push(s);
        }
        let mut out_cells = Vec::new();
        let mut col_off = 0usize;
        for v in &model.outputs.vars {
            let mut s = String::new();
            for _ in 0..v.width {
                s.push(model.table.get(vis.base_index, col_off).as_char());
                col_off += 1;
            }
            out_cells.push(s);
        }
        out.push_str(&format!("{} | {}\n", in_cells.join(" "), out_cells.join(" ")));
    }
    out
}

pub fn import_csv(text: &str) -> Result<AnalyzerModel, TableFileError> {
    let mut lines = text.lines().filter(|l| !l.trim().is_empty());
    let header_line = lines
        .next()
        .ok_or_else(|| TableFileError("empty CSV file".to_string()))?;
    let header_fields = parse_csv_row(header_line);
    let pipe_pos = header_fields
        .iter()
        .position(|f| f.trim() == "|")
        .ok_or_else(|| TableFileError("CSV header missing '|' separator column".to_string()))?;

    let inputs = parse_csv_var_list(&header_fields[..pipe_pos])?;
    let outputs = parse_csv_var_list(&header_fields[pipe_pos + 1..])?;

    let mut model = AnalyzerModel::new();
    model.reset_variables(inputs, outputs);
    let in_bits = model.inputs.total_bits();
    let out_bits = model.outputs.total_bits();

    for (line_idx, line) in lines.enumerate() {
        let fields = parse_csv_row(line);
        if fields.len() < in_bits + 1 + out_bits {
            return Err(TableFileError(format!(
                "CSV row {} has too few columns",
                line_idx + 2
            )));
        }
        let mut dc_mask = 0usize;
        let mut base = 0usize;
        for b in 0..in_bits {
            let ch = fields[b].trim().chars().next().unwrap_or('0');
            let e = Entry::parse_char(ch).ok_or_else(|| {
                TableFileError(format!("invalid CSV entry '{}' on line {}", fields[b], line_idx + 2))
            })?;
            let bit = 1usize << (in_bits - 1 - b);
            match e {
                Entry::Zero => {}
                Entry::One => base |= bit,
                Entry::DontCare => dc_mask |= bit,
                _ => {
                    return Err(TableFileError("invalid CSV input entry".to_string()));
                }
            }
        }
        let mut out_entries = Vec::with_capacity(out_bits);
        for c in 0..out_bits {
            let ch = fields[pipe_pos + 1 + c].trim().chars().next().unwrap_or('0');
            out_entries.push(Entry::parse_char(ch).unwrap_or(Entry::DontCare));
        }
        for r in 0..(1usize << in_bits) {
            if (r & !dc_mask) == (base & !dc_mask) {
                for (c, &oe) in out_entries.iter().enumerate() {
                    model.table.set(r, c, oe);
                }
            }
        }
    }

    model.table.compact_visible_rows();
    model.recompute_minimal_all();
    Ok(model)
}

pub fn export_csv(model: &AnalyzerModel) -> String {
    let mut out = String::new();
    let mut header = model.inputs.bit_names();
    header.push("|".to_string());
    header.extend(model.outputs.bit_names());
    out.push_str(&header.join(","));
    out.push('\n');

    let in_bits = model.inputs.total_bits();
    let out_bits = model.outputs.total_bits();
    for vis in &model.table.visible_rows {
        let mut cols = Vec::with_capacity(in_bits + 1 + out_bits);
        for b in 0..in_bits {
            let bit = 1usize << (in_bits - 1 - b);
            if (vis.dc_mask & bit) != 0 {
                cols.push("-".to_string());
            } else if (vis.base_index & bit) != 0 {
                cols.push("1".to_string());
            } else {
                cols.push("0".to_string());
            }
        }
        cols.push("|".to_string());
        for c in 0..out_bits {
            cols.push(model.table.get(vis.base_index, c).to_string());
        }
        out.push_str(&cols.join(","));
        out.push('\n');
    }
    out
}

/// Generates standalone LaTeX document matching `AnalyzerTexWriter`.
pub fn export_latex(model: &AnalyzerModel) -> String {
    let mut tex = String::from(
        "\\documentclass{article}\n\\usepackage{amsmath}\n\\usepackage{tikz}\n\\begin{document}\n",
    );
    tex.push_str("\\section*{Combinational Analysis}\n\\begin{align*}\n");
    let out_names = model.outputs.bit_names();
    for (col, name) in out_names.iter().enumerate() {
        let expr_str = model
            .minimal_expressions
            .get(col)
            .and_then(|e| e.as_ref())
            .or_else(|| model.expressions.get(col).and_then(|e| e.as_ref()))
            .map(|e| {
                let s = e.format(Notation::LaTeX);
                s.trim_matches('$').to_string()
            })
            .unwrap_or_else(|| "0".to_string());
        tex.push_str(&format!("  {name} &= {expr_str} \\\\\n"));
    }
    tex.push_str("\\end{align*}\n\\end{document}\n");
    tex
}

fn parse_var_header(tok: &str) -> Result<Var, TableFileError> {
    if let Some(open) = tok.find('[') {
        if let Some(close) = tok.find(']') {
            let name = tok[..open].to_string();
            let inner = &tok[open + 1..close];
            if let Some((hi_s, lo_s)) = inner.split_once("..") {
                let hi: i32 = hi_s
                    .parse()
                    .map_err(|_| TableFileError(format!("invalid range '{tok}'")))?;
                let lo: i32 = lo_s
                    .parse()
                    .map_err(|_| TableFileError(format!("invalid range '{tok}'")))?;
                let w = ((hi - lo).abs() + 1) as u8;
                return Ok(Var::new(name, w));
            }
        }
    }
    Ok(Var::new(tok, 1))
}

fn parse_csv_var_list(fields: &[String]) -> Result<VariableList, TableFileError> {
    let mut vars = VariableList::default();
    let mut groups: BTreeMap<String, usize> = BTreeMap::new();
    let mut order: Vec<String> = Vec::new();
    for f in fields {
        let t = f.trim();
        if t.is_empty() {
            continue;
        }
        let base = if let Some(idx) = t.find(':').or_else(|| t.find('[')) {
            &t[..idx]
        } else {
            t
        };
        if !groups.contains_key(base) {
            order.push(base.to_string());
        }
        *groups.entry(base.to_string()).or_insert(0) += 1;
    }
    for name in order {
        let w = groups[&name] as u8;
        vars.push(Var::new(name, w)).map_err(TableFileError)?;
    }
    Ok(vars)
}

fn expand_var_tokens(tokens: &[String], widths: &[u8]) -> Result<Vec<Entry>, TableFileError> {
    let mut out = Vec::new();
    for (tok, &w) in tokens.iter().zip(widths.iter()) {
        let wu = w as usize;
        if tok.len() == wu {
            for ch in tok.chars() {
                out.push(Entry::parse_char(ch).ok_or_else(|| {
                    TableFileError(format!("invalid binary char '{ch}' in '{tok}'"))
                })?);
            }
        } else if tok.len() == (wu + 3) / 4 {
            let mut bits = Vec::new();
            for ch in tok.chars() {
                if matches!(ch, '-' | 'x' | 'X') {
                    for _ in 0..4 {
                        bits.push(Entry::DontCare);
                    }
                } else if let Some(d) = ch.to_digit(16) {
                    for b in (0..4).rev() {
                        bits.push(if ((d >> b) & 1) != 0 {
                            Entry::One
                        } else {
                            Entry::Zero
                        });
                    }
                } else {
                    return Err(TableFileError(format!(
                        "invalid hex char '{ch}' in '{tok}'"
                    )));
                }
            }
            let skip = bits.len().saturating_sub(wu);
            out.extend_from_slice(&bits[skip..]);
        } else {
            return Err(TableFileError(format!(
                "token '{tok}' length mismatch for {w}-bit variable"
            )));
        }
    }
    Ok(out)
}

fn parse_csv_row(line: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut in_quotes = false;
    let mut chars = line.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '"' {
            if in_quotes && chars.peek() == Some(&'"') {
                chars.next();
                cur.push('"');
            } else {
                in_quotes = !in_quotes;
            }
        } else if c == ',' && !in_quotes {
            out.push(std::mem::take(&mut cur));
        } else {
            cur.push(c);
        }
    }
    out.push(cur);
    out
}
