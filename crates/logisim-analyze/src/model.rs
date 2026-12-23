use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fmt;

pub const MAX_INPUTS: usize = 20;
pub const MAX_OUTPUTS: usize = 256;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum OutputFormat {
    SumOfProducts,
    ProductOfSums,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Entry {
    Zero,
    One,
    DontCare,
    BusError,
    OscillateError,
}

impl Entry {
    pub fn as_char(self) -> char {
        match self {
            Self::Zero => '0',
            Self::One => '1',
            Self::DontCare => '-',
            Self::BusError => 'E',
            Self::OscillateError => '@',
        }
    }

    pub fn parse_char(c: char) -> Option<Self> {
        match c {
            '0' => Some(Self::Zero),
            '1' => Some(Self::One),
            '-' | 'x' | 'X' => Some(Self::DontCare),
            'E' | 'e' => Some(Self::BusError),
            '@' => Some(Self::OscillateError),
            _ => None,
        }
    }
}

impl fmt::Display for Entry {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.as_char())
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Var {
    pub name: String,
    pub width: u8,
}

impl Var {
    pub fn new(name: impl Into<String>, width: u8) -> Self {
        Self {
            name: name.into(),
            width: width.clamp(1, 32),
        }
    }

    /// Returns individual bit names MSB-first (`name[w-1]..name[0]`, or `name` if width == 1).
    pub fn bit_names(&self) -> Vec<String> {
        if self.width <= 1 {
            vec![self.name.clone()]
        } else {
            (0..self.width)
                .rev()
                .map(|b| format!("{}[{}]", self.name, b))
                .collect()
        }
    }

    pub fn header_string(&self) -> String {
        if self.width <= 1 {
            self.name.clone()
        } else {
            format!("{}[{}..0]", self.name, self.width - 1)
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct VariableList {
    pub vars: Vec<Var>,
}

impl VariableList {
    pub fn total_bits(&self) -> usize {
        self.vars.iter().map(|v| v.width as usize).sum()
    }

    pub fn bit_names(&self) -> Vec<String> {
        let mut out = Vec::with_capacity(self.total_bits());
        for v in &self.vars {
            out.extend(v.bit_names());
        }
        out
    }

    pub fn index_of_bit(&self, bit_name: &str) -> Option<usize> {
        self.bit_names().iter().position(|b| b == bit_name)
    }

    pub fn push(&mut self, var: Var) -> Result<(), String> {
        if self.vars.iter().any(|v| v.name == var.name) {
            return Err(format!("Duplicate variable '{}'", var.name));
        }
        self.vars.push(var);
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Notation {
    Mathematical,
    Logic,
    AltLogic,
    ProgBools,
    ProgBits,
    LaTeX,
}

impl Notation {
    pub const ALL: [Notation; 6] = [
        Self::Mathematical,
        Self::Logic,
        Self::AltLogic,
        Self::ProgBools,
        Self::ProgBits,
        Self::LaTeX,
    ];

    pub fn display_name(self) -> &'static str {
        match self {
            Self::Mathematical => "Mathematical",
            Self::Logic => "Logic",
            Self::AltLogic => "Alt Logic",
            Self::ProgBools => "Programming (Booleans)",
            Self::ProgBits => "Programming (Bitwise)",
            Self::LaTeX => "LaTeX",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Expression {
    Constant(bool),
    Variable(String),
    Not(Box<Expression>),
    And(Vec<Expression>),
    Or(Vec<Expression>),
    Xor(Vec<Expression>),
    Xnor(Vec<Expression>),
    Eq(Box<Expression>, Box<Expression>),
}

impl Expression {
    pub fn precedence(&self) -> u8 {
        match self {
            Self::Constant(_) | Self::Variable(_) => 10,
            Self::Not(_) => 5,
            Self::And(_) => 4,
            Self::Xor(_) => 3,
            Self::Or(_) => 2,
            Self::Xnor(_) => 1,
            Self::Eq(_, _) => 0,
        }
    }

    pub fn evaluate(&self, env: &HashMap<String, bool>) -> bool {
        match self {
            Self::Constant(b) => *b,
            Self::Variable(name) => *env.get(name).unwrap_or(&false),
            Self::Not(inner) => !inner.evaluate(env),
            Self::And(args) => args.iter().all(|a| a.evaluate(env)),
            Self::Or(args) => args.iter().any(|a| a.evaluate(env)),
            Self::Xor(args) => {
                let mut acc = false;
                for a in args {
                    acc ^= a.evaluate(env);
                }
                acc
            }
            Self::Xnor(args) => {
                let mut acc = false;
                for a in args {
                    acc ^= a.evaluate(env);
                }
                !acc
            }
            Self::Eq(a, b) => a.evaluate(env) == b.evaluate(env),
        }
    }

    pub fn format(&self, notation: Notation) -> String {
        let s = self.format_inner(notation, 0);
        if notation == Notation::LaTeX {
            format!("${s}$")
        } else {
            s
        }
    }

    fn format_inner(&self, notation: Notation, parent_prec: u8) -> String {
        let prec = self.precedence();
        let inner = match self {
            Self::Constant(b) => match (notation, *b) {
                (Notation::Logic | Notation::AltLogic, true) => "⊤".to_string(),
                (Notation::Logic | Notation::AltLogic, false) => "⊥".to_string(),
                (_, true) => "1".to_string(),
                (_, false) => "0".to_string(),
            },
            Self::Variable(name) => {
                if notation == Notation::LaTeX {
                    format_latex_var(name)
                } else {
                    name.clone()
                }
            }
            Self::Not(sub) => {
                let body = sub.format_inner(notation, prec);
                match notation {
                    Notation::Mathematical | Notation::AltLogic | Notation::ProgBits => {
                        format!("~{body}")
                    }
                    Notation::Logic => format!("¬{body}"),
                    Notation::ProgBools => format!("!{body}"),
                    Notation::LaTeX => {
                        let raw = sub.format_inner(notation, 0);
                        format!("\\overline{{{raw}}}")
                    }
                }
            }
            Self::And(args) => {
                let sep = match notation {
                    Notation::Mathematical => " ",
                    Notation::Logic | Notation::AltLogic => " ∧ ",
                    Notation::ProgBools => " && ",
                    Notation::ProgBits => " & ",
                    Notation::LaTeX => " \\cdot ",
                };
                args.iter()
                    .map(|a| a.format_inner(notation, prec))
                    .collect::<Vec<_>>()
                    .join(sep)
            }
            Self::Or(args) => {
                let sep = match notation {
                    Notation::Mathematical | Notation::LaTeX => " + ",
                    Notation::Logic | Notation::AltLogic => " ∨ ",
                    Notation::ProgBools => " || ",
                    Notation::ProgBits => " | ",
                };
                args.iter()
                    .map(|a| a.format_inner(notation, prec))
                    .collect::<Vec<_>>()
                    .join(sep)
            }
            Self::Xor(args) => {
                let sep = match notation {
                    Notation::Mathematical => " ⊕ ",
                    Notation::Logic => " ⊻ ",
                    Notation::AltLogic => " ≢ ",
                    Notation::ProgBools => " != ",
                    Notation::ProgBits => " ^ ",
                    Notation::LaTeX => " \\oplus ",
                };
                args.iter()
                    .map(|a| a.format_inner(notation, prec))
                    .collect::<Vec<_>>()
                    .join(sep)
            }
            Self::Xnor(args) => {
                if notation == Notation::LaTeX {
                    let body = args
                        .iter()
                        .map(|a| a.format_inner(notation, 3))
                        .collect::<Vec<_>>()
                        .join(" \\oplus ");
                    format!("\\overline{{{body}}}")
                } else {
                    let sep = match notation {
                        Notation::Mathematical => " ⊙ ",
                        Notation::Logic | Notation::AltLogic => " ≡ ",
                        Notation::ProgBools => " == ",
                        Notation::ProgBits => " ^~ ",
                        Notation::LaTeX => unreachable!(),
                    };
                    args.iter()
                        .map(|a| a.format_inner(notation, prec))
                        .collect::<Vec<_>>()
                        .join(sep)
                }
            }
            Self::Eq(a, b) => {
                let sep = match notation {
                    Notation::Mathematical => " = ",
                    Notation::Logic | Notation::AltLogic => " ≡ ",
                    Notation::ProgBools | Notation::ProgBits => " == ",
                    Notation::LaTeX => " = ",
                };
                format!(
                    "{}{sep}{}",
                    a.format_inner(notation, prec),
                    b.format_inner(notation, prec)
                )
            }
        };

        if prec < parent_prec && !matches!(self, Self::Not(_)) {
            format!("({inner})")
        } else {
            inner
        }
    }

    pub fn collect_vars(&self, out: &mut Vec<String>) {
        match self {
            Self::Constant(_) => {}
            Self::Variable(v) => {
                if !out.contains(v) {
                    out.push(v.clone());
                }
            }
            Self::Not(s) => s.collect_vars(out),
            Self::And(xs) | Self::Or(xs) | Self::Xor(xs) | Self::Xnor(xs) => {
                for x in xs {
                    x.collect_vars(out);
                }
            }
            Self::Eq(a, b) => {
                a.collect_vars(out);
                b.collect_vars(out);
            }
        }
    }
}

fn format_latex_var(name: &str) -> String {
    if let Some(open) = name.find('[') {
        if let Some(close) = name.find(']') {
            return format!("{}_{{{}}}", &name[..open], &name[open + 1..close]);
        }
    }
    name.to_string()
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TruthTableRow {
    pub base_index: usize,
    pub dc_mask: usize,
}

/// Complete truth table supporting lazy 2^N allocation and wildcard row compaction.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TruthTable {
    pub input_count: usize,
    pub columns: Vec<Vec<Entry>>,
    pub visible_rows: Vec<TruthTableRow>,
}

impl TruthTable {
    pub fn new(input_count: usize, output_count: usize) -> Self {
        let n = input_count.min(MAX_INPUTS);
        let rows = 1usize << n;
        let columns = vec![vec![Entry::Zero; rows]; output_count];
        let visible_rows = (0..rows)
            .map(|i| TruthTableRow {
                base_index: i,
                dc_mask: 0,
            })
            .collect();
        Self {
            input_count: n,
            columns,
            visible_rows,
        }
    }

    #[inline]
    pub fn row_count(&self) -> usize {
        1usize << self.input_count
    }

    #[inline]
    pub fn is_input_set(row_index: usize, col: usize, input_count: usize) -> bool {
        let shift = input_count - 1 - col;
        ((row_index >> shift) & 1) != 0
    }

    pub fn get(&self, row_index: usize, out_col: usize) -> Entry {
        self.columns
            .get(out_col)
            .and_then(|c| c.get(row_index))
            .copied()
            .unwrap_or(Entry::Zero)
    }

    pub fn set(&mut self, row_index: usize, out_col: usize, val: Entry) {
        if let Some(col) = self.columns.get_mut(out_col) {
            if let Some(slot) = col.get_mut(row_index) {
                *slot = val;
            }
        }
    }

    /// Sets every index covered by `visible_row` (`base_index` + wildcard bits in `dc_mask`).
    pub fn set_visible_cell(&mut self, vis_idx: usize, out_col: usize, val: Entry) {
        let Some(row) = self.visible_rows.get(vis_idx).cloned() else {
            return;
        };
        for idx in Self::expand_row(&row, self.input_count) {
            self.set(idx, out_col, val);
        }
    }

    pub fn expand_row(row: &TruthTableRow, input_count: usize) -> Vec<usize> {
        let total = 1usize << input_count;
        if row.dc_mask == 0 {
            return vec![row.base_index];
        }
        (0..total)
            .filter(|&i| (i & !row.dc_mask) == (row.base_index & !row.dc_mask))
            .collect()
    }

    /// Compacts identical adjacent output rows into wildcard hypercube rows.
    pub fn compact_visible_rows(&mut self) {
        let n = self.input_count;
        let total = 1usize << n;
        let mut used = vec![false; total];
        let mut rows = Vec::new();

        for base in 0..total {
            if used[base] {
                continue;
            }
            let mut dc_mask = 0usize;
            for bit in (0..n).rev() {
                let step = 1usize << bit;
                if (base & step) != 0 {
                    continue;
                }
                let partner_dc = dc_mask | step;
                let mut all_match = true;
                for idx in 0..total {
                    if (idx & !partner_dc) == (base & !partner_dc) {
                        if used[idx] {
                            all_match = false;
                            break;
                        }
                        let base_ref = idx & !partner_dc;
                        for col in &self.columns {
                            if col[idx] != col[base_ref] {
                                all_match = false;
                                break;
                            }
                        }
                        if !all_match {
                            break;
                        }
                    }
                }
                if all_match {
                    dc_mask = partner_dc;
                }
            }
            for idx in 0..total {
                if (idx & !dc_mask) == (base & !dc_mask) {
                    used[idx] = true;
                }
            }
            rows.push(TruthTableRow {
                base_index: base,
                dc_mask,
            });
        }
        self.visible_rows = rows;
    }

    pub fn expand_all_rows(&mut self) {
        self.visible_rows = (0..self.row_count())
            .map(|i| TruthTableRow {
                base_index: i,
                dc_mask: 0,
            })
            .collect();
    }
}

/// Top-level combinational analysis model holding inputs, outputs, truth table, and minimized expressions.
#[derive(Clone, Debug)]
pub struct AnalyzerModel {
    pub inputs: VariableList,
    pub outputs: VariableList,
    pub table: TruthTable,
    pub expressions: Vec<Option<Expression>>,
    pub minimal_expressions: Vec<Option<Expression>>,
    pub output_formats: Vec<OutputFormat>,
}

impl Default for AnalyzerModel {
    fn default() -> Self {
        Self::new()
    }
}

impl AnalyzerModel {
    pub fn new() -> Self {
        Self {
            inputs: VariableList::default(),
            outputs: VariableList::default(),
            table: TruthTable::new(0, 0),
            expressions: Vec::new(),
            minimal_expressions: Vec::new(),
            output_formats: Vec::new(),
        }
    }

    pub fn reset_variables(&mut self, inputs: VariableList, outputs: VariableList) {
        let in_bits = inputs.total_bits();
        let out_bits = outputs.total_bits();
        self.inputs = inputs;
        self.outputs = outputs;
        self.table = TruthTable::new(in_bits, out_bits);
        self.expressions = vec![None; out_bits];
        self.minimal_expressions = vec![None; out_bits];
        self.output_formats = vec![OutputFormat::SumOfProducts; out_bits];
    }

    pub fn recompute_minimal_all(&mut self) {
        let in_names = self.inputs.bit_names();
        for col in 0..self.outputs.total_bits() {
            let fmt = self
                .output_formats
                .get(col)
                .copied()
                .unwrap_or(OutputFormat::SumOfProducts);
            let expr = crate::minimizer::compute_minimal(&self.table, col, &in_names, fmt);
            if col < self.minimal_expressions.len() {
                self.minimal_expressions[col] = Some(expr.clone());
            }
            if col < self.expressions.len() && self.expressions[col].is_none() {
                self.expressions[col] = Some(expr);
            }
        }
    }

    /// Evaluates `expressions[col]` across all `2^N` rows into `table`.
    pub fn apply_expression_to_table(&mut self, col: usize) {
        let Some(Some(expr)) = self.expressions.get(col) else {
            return;
        };
        let expr = expr.clone();
        let in_names = self.inputs.bit_names();
        let n = in_names.len();
        let mut env = HashMap::new();
        for row in 0..(1usize << n) {
            for (c, name) in in_names.iter().enumerate() {
                env.insert(name.clone(), TruthTable::is_input_set(row, c, n));
            }
            let val = if expr.evaluate(&env) {
                Entry::One
            } else {
                Entry::Zero
            };
            self.table.set(row, col, val);
        }
    }
}
