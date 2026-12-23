use crate::{
    hex_file, BitWidth, Color, Direction, FontSpec, Location, MemContents, PlaTable, RadixOption,
};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashSet};
use thiserror::Error;

#[derive(Debug, Error)]
#[error("attribute error: {0}")]
pub struct AttributeError(pub String);

/// Typed attribute value stored in an `AttributeSet`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum AttributeValue {
    BitWidth(BitWidth),
    Bool(bool),
    Color(Color),
    Direction(Direction),
    Double(f64),
    Font(FontSpec),
    Int(i32),
    HexU32(u32),
    HexU64(u64),
    Location(Location),
    Option(String),
    Radix(RadixOption),
    String(String),
    MemContents(MemContents),
    PlaTable(PlaTable),
    FilePath(String),
}

impl AttributeValue {
    pub fn as_bool(&self) -> Option<bool> {
        match self {
            Self::Bool(b) => Some(*b),
            _ => None,
        }
    }

    pub fn as_int(&self) -> Option<i32> {
        match self {
            Self::Int(i) => Some(*i),
            _ => None,
        }
    }

    pub fn as_u64(&self) -> Option<u64> {
        match self {
            Self::HexU64(v) => Some(*v),
            Self::HexU32(v) => Some(*v as u64),
            Self::Int(v) => Some(*v as u64),
            _ => None,
        }
    }

    pub fn as_double(&self) -> Option<f64> {
        match self {
            Self::Double(d) => Some(*d),
            _ => None,
        }
    }

    pub fn as_bit_width(&self) -> Option<BitWidth> {
        match self {
            Self::BitWidth(w) => Some(*w),
            _ => None,
        }
    }

    pub fn as_direction(&self) -> Option<Direction> {
        match self {
            Self::Direction(d) => Some(*d),
            _ => None,
        }
    }

    pub fn as_color(&self) -> Option<Color> {
        match self {
            Self::Color(c) => Some(*c),
            _ => None,
        }
    }

    pub fn as_font(&self) -> Option<&FontSpec> {
        match self {
            Self::Font(f) => Some(f),
            _ => None,
        }
    }

    pub fn as_str(&self) -> Option<&str> {
        match self {
            Self::String(s) | Self::Option(s) | Self::FilePath(s) => Some(s),
            _ => None,
        }
    }

    pub fn as_radix(&self) -> Option<RadixOption> {
        match self {
            Self::Radix(r) => Some(*r),
            _ => None,
        }
    }

    pub fn as_location(&self) -> Option<Location> {
        match self {
            Self::Location(l) => Some(*l),
            _ => None,
        }
    }

    pub fn as_mem_contents(&self) -> Option<&MemContents> {
        match self {
            Self::MemContents(m) => Some(m),
            _ => None,
        }
    }

    pub fn as_mem_contents_mut(&mut self) -> Option<&mut MemContents> {
        match self {
            Self::MemContents(m) => Some(m),
            _ => None,
        }
    }

    pub fn as_pla_table(&self) -> Option<&PlaTable> {
        match self {
            Self::PlaTable(p) => Some(p),
            _ => None,
        }
    }

    pub fn to_standard_string(&self) -> String {
        match self {
            Self::BitWidth(w) => w.to_string(),
            Self::Bool(b) => if *b { "true" } else { "false" }.to_string(),
            Self::Color(c) => c.to_hex_string(),
            Self::Direction(d) => d.as_str().to_string(),
            Self::Double(d) => {
                if d.fract() == 0.0 && d.abs() < 1e15 {
                    format!("{d:.1}")
                } else {
                    format!("{d}")
                }
            }
            Self::Font(f) => f.to_standard_string(),
            Self::Int(i) => i.to_string(),
            Self::HexU32(v) => format!("0x{v:x}"),
            Self::HexU64(v) => format!("0x{v:x}"),
            Self::Location(l) => l.to_string(),
            Self::Option(s) | Self::FilePath(s) => s.clone(),
            Self::Radix(r) => r.xml_name().to_string(),
            Self::String(s) => s
                .chars()
                .filter(|&c| c == '\n' || c >= ' ')
                .collect(),
            Self::MemContents(m) => hex_file::save_circ_rom_contents(m),
            Self::PlaTable(p) => p.to_standard_string(),
        }
    }
}

/// Kind metadata for parsing and UI rendering of an attribute.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum AttributeKind {
    BitWidth { min: u8, max: u8 },
    Bool,
    Color,
    Direction,
    Double,
    Font,
    Int,
    IntRange { min: i32, max: i32 },
    HexU32,
    HexU64,
    Location,
    Option(Vec<String>),
    Radix,
    String,
    MultilineString,
    MemContents,
    PlaTable,
    Engineering { unit: String, min: f64, max: f64 },
    FilePath,
}

impl AttributeKind {
    pub fn parse(&self, raw: &str) -> Result<AttributeValue, AttributeError> {
        match self {
            Self::BitWidth { min, max } => {
                let bw = BitWidth::parse(raw).map_err(|e| AttributeError(e.to_string()))?;
                if bw.width() < *min || bw.width() > *max {
                    return Err(AttributeError(format!(
                        "bit width {} outside {}..={}",
                        bw.width(),
                        min,
                        max
                    )));
                }
                Ok(AttributeValue::BitWidth(bw))
            }
            Self::Bool => match raw.trim() {
                "true" => Ok(AttributeValue::Bool(true)),
                "false" => Ok(AttributeValue::Bool(false)),
                other => Err(AttributeError(format!("invalid boolean '{other}'"))),
            },
            Self::Color => Ok(AttributeValue::Color(
                Color::parse_hex(raw).map_err(|e| AttributeError(e.to_string()))?,
            )),
            Self::Direction => Ok(AttributeValue::Direction(
                Direction::parse(raw).map_err(|e| AttributeError(e.to_string()))?,
            )),
            Self::Double => {
                let v: f64 = raw
                    .trim()
                    .parse()
                    .map_err(|_| AttributeError(format!("invalid float '{raw}'")))?;
                Ok(AttributeValue::Double(v))
            }
            Self::Engineering { min, max, .. } => {
                let v = parse_engineering(raw)?;
                Ok(AttributeValue::Double(v.clamp(*min, *max)))
            }
            Self::Font => Ok(AttributeValue::Font(
                FontSpec::parse(raw).map_err(|e| AttributeError(e.to_string()))?,
            )),
            Self::Int => {
                let v: i32 = raw
                    .trim()
                    .parse()
                    .map_err(|_| AttributeError(format!("invalid int '{raw}'")))?;
                Ok(AttributeValue::Int(v))
            }
            Self::IntRange { min, max } => {
                let v: i32 = raw
                    .trim()
                    .parse()
                    .map_err(|_| AttributeError(format!("invalid int '{raw}'")))?;
                if v < *min || v > *max {
                    return Err(AttributeError(format!(
                        "integer {v} outside {min}..={max}"
                    )));
                }
                Ok(AttributeValue::Int(v))
            }
            Self::HexU32 => {
                let v = parse_hex_like_u64(raw)? as u32;
                Ok(AttributeValue::HexU32(v))
            }
            Self::HexU64 => {
                let v = parse_hex_like_u64(raw)?;
                Ok(AttributeValue::HexU64(v))
            }
            Self::Location => Ok(AttributeValue::Location(
                Location::parse(raw).map_err(|e| AttributeError(e.to_string()))?,
            )),
            Self::Option(opts) => {
                let t = raw.trim();
                if opts.iter().any(|o| o == t) {
                    Ok(AttributeValue::Option(t.to_string()))
                } else {
                    Err(AttributeError(format!(
                        "invalid option '{t}' (expected one of {opts:?})"
                    )))
                }
            }
            Self::Radix => Ok(AttributeValue::Radix(
                RadixOption::parse(raw).map_err(|e| AttributeError(e.to_string()))?,
            )),
            Self::String => Ok(AttributeValue::String(raw.to_string())),
            Self::MultilineString => {
                let norm = raw.replace("\r\n", "\n").replace('\r', "\n");
                Ok(AttributeValue::String(norm))
            }
            Self::MemContents => {
                let m = hex_file::parse_circ_rom_contents(raw)
                    .map_err(|e| AttributeError(e.to_string()))?;
                Ok(AttributeValue::MemContents(m))
            }
            Self::PlaTable => {
                let p = PlaTable::parse(2, 2, raw).map_err(|e| AttributeError(e.to_string()))?;
                Ok(AttributeValue::PlaTable(p))
            }
            Self::FilePath => Ok(AttributeValue::FilePath(raw.to_string())),
        }
    }
}

/// Metadata descriptor for a component or circuit attribute.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AttributeDef {
    pub name: String,
    pub display_name: String,
    pub kind: AttributeKind,
    pub default: AttributeValue,
    pub hidden: bool,
    pub saveable: bool,
    pub read_only: bool,
}

impl AttributeDef {
    pub fn new(
        name: impl Into<String>,
        display_name: impl Into<String>,
        kind: AttributeKind,
        default: AttributeValue,
    ) -> Self {
        Self {
            name: name.into(),
            display_name: display_name.into(),
            kind,
            default,
            hidden: false,
            saveable: true,
            read_only: false,
        }
    }

    pub fn with_hidden(mut self, hidden: bool) -> Self {
        self.hidden = hidden;
        self
    }

    pub fn with_saveable(mut self, saveable: bool) -> Self {
        self.saveable = saveable;
        self
    }

    pub fn with_read_only(mut self, read_only: bool) -> Self {
        self.read_only = read_only;
        self
    }
}

/// Ordered attribute container for components, tools, and circuits.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct AttributeSet {
    defs: Vec<AttributeDef>,
    values: BTreeMap<String, AttributeValue>,
    read_only_overrides: HashSet<String>,
}

impl AttributeSet {
    pub fn new(defs: Vec<AttributeDef>) -> Self {
        let mut values = BTreeMap::new();
        for d in &defs {
            values.insert(d.name.clone(), d.default.clone());
        }
        Self {
            defs,
            values,
            read_only_overrides: HashSet::new(),
        }
    }

    pub fn defs(&self) -> &[AttributeDef] {
        &self.defs
    }

    pub fn get_def(&self, name: &str) -> Option<&AttributeDef> {
        self.defs.iter().find(|d| d.name == name)
    }

    pub fn contains(&self, name: &str) -> bool {
        self.values.contains_key(name)
    }

    pub fn get(&self, name: &str) -> Option<&AttributeValue> {
        self.values.get(name)
    }

    pub fn get_mut(&mut self, name: &str) -> Option<&mut AttributeValue> {
        self.values.get_mut(name)
    }

    pub fn set(&mut self, name: impl Into<String>, value: AttributeValue) {
        let k = name.into();
        self.values.insert(k, value);
    }

    pub fn set_by_str(&mut self, name: &str, raw: &str) -> Result<(), AttributeError> {
        if let Some(def) = self.get_def(name).cloned() {
            let parsed = match (&def.kind, self.get(name)) {
                (AttributeKind::PlaTable, Some(AttributeValue::PlaTable(cur))) => {
                    let table = PlaTable::parse(cur.in_width, cur.out_width, raw)
                        .map_err(|e| AttributeError(e.to_string()))?;
                    AttributeValue::PlaTable(table)
                }
                _ => def.kind.parse(raw)?,
            };
            self.values.insert(name.to_string(), parsed);
            Ok(())
        } else {
            // Preserve unknown/legacy attributes as strings during load for repair hooks.
            self.values
                .insert(name.to_string(), AttributeValue::String(raw.to_string()));
            Ok(())
        }
    }

    pub fn is_read_only(&self, name: &str) -> bool {
        self.read_only_overrides.contains(name)
            || self.get_def(name).is_some_and(|d| d.read_only)
    }

    pub fn set_read_only(&mut self, name: impl Into<String>, ro: bool) {
        let k = name.into();
        if ro {
            self.read_only_overrides.insert(k);
        } else {
            self.read_only_overrides.remove(&k);
        }
    }

    pub fn is_to_save(&self, name: &str) -> bool {
        self.get_def(name).is_none_or(|d| d.saveable)
    }

    pub fn is_default(&self, name: &str) -> bool {
        match (self.get_def(name), self.get(name)) {
            (Some(def), Some(val)) => &def.default == val,
            _ => false,
        }
    }

    pub fn iter(&self) -> impl Iterator<Item = (&String, &AttributeValue)> {
        self.values.iter()
    }

    pub fn get_bool(&self, name: &str, default: bool) -> bool {
        self.get(name).and_then(AttributeValue::as_bool).unwrap_or(default)
    }

    pub fn get_int(&self, name: &str, default: i32) -> i32 {
        self.get(name).and_then(AttributeValue::as_int).unwrap_or(default)
    }

    pub fn get_u64(&self, name: &str, default: u64) -> u64 {
        self.get(name).and_then(AttributeValue::as_u64).unwrap_or(default)
    }

    pub fn get_double(&self, name: &str, default: f64) -> f64 {
        self.get(name).and_then(AttributeValue::as_double).unwrap_or(default)
    }

    pub fn get_width(&self, name: &str, default: BitWidth) -> BitWidth {
        self.get(name)
            .and_then(AttributeValue::as_bit_width)
            .unwrap_or(default)
    }

    pub fn get_direction(&self, name: &str, default: Direction) -> Direction {
        self.get(name)
            .and_then(AttributeValue::as_direction)
            .unwrap_or(default)
    }

    pub fn get_color(&self, name: &str, default: Color) -> Color {
        self.get(name).and_then(AttributeValue::as_color).unwrap_or(default)
    }

    pub fn get_str<'a>(&'a self, name: &str, default: &'a str) -> &'a str {
        self.get(name).and_then(AttributeValue::as_str).unwrap_or(default)
    }

    pub fn get_radix(&self, name: &str, default: RadixOption) -> RadixOption {
        self.get(name).and_then(AttributeValue::as_radix).unwrap_or(default)
    }

    pub fn get_font(&self, name: &str) -> FontSpec {
        self.get(name)
            .and_then(AttributeValue::as_font)
            .cloned()
            .unwrap_or_default()
    }

    pub fn upsert_def(&mut self, def: AttributeDef) {
        let name = def.name.clone();
        let default = def.default.clone();
        if let Some(existing) = self.defs.iter_mut().find(|d| d.name == name) {
            *existing = def;
        } else {
            self.defs.push(def);
        }
        self.values.entry(name).or_insert(default);
    }
}

/// Standard attribute XML identifiers shared across Logisim-evolution.
pub struct StandardAttrs;

impl StandardAttrs {
    pub const FACING: &'static str = "facing";
    pub const WIDTH: &'static str = "width";
    pub const FP_WIDTH: &'static str = "fpwidth";
    pub const TRIGGER: &'static str = "trigger";
    pub const LABEL: &'static str = "label";
    pub const LABEL_FONT: &'static str = "labelfont";
    pub const LABEL_COLOR: &'static str = "labelcolor";
    pub const LABEL_LOC: &'static str = "labelloc";
    pub const LABEL_VISIBILITY: &'static str = "labelvisible";
    pub const APPEARANCE: &'static str = "appearance";
    pub const SELECT_LOC: &'static str = "selloc";
    pub const RADIX: &'static str = "radix";
}

/// Parses hex (`0x..`), binary (`0b..`), octal (`0..`), or decimal integers matching Java
/// `Attributes.forHexInteger` / `forHexLong`.
pub fn parse_hex_like_u64(raw: &str) -> Result<u64, AttributeError> {
    let mut s = raw.trim();
    let neg = if let Some(rest) = s.strip_prefix('-') {
        s = rest.trim_start();
        true
    } else {
        false
    };
    let mag = if let Some(h) = s.strip_prefix("0x").or_else(|| s.strip_prefix("0X")) {
        u64::from_str_radix(h, 16)
    } else if let Some(b) = s.strip_prefix("0b").or_else(|| s.strip_prefix("0B")) {
        u64::from_str_radix(b, 2)
    } else if s.starts_with('0') && s.len() > 1 {
        u64::from_str_radix(&s[1..], 8)
    } else {
        s.parse::<u64>()
    }
    .map_err(|_| AttributeError(format!("invalid hex/integer '{raw}'")))?;

    if neg {
        Ok((-(mag as i64)) as u64)
    } else {
        Ok(mag)
    }
}

fn parse_engineering(raw: &str) -> Result<f64, AttributeError> {
    let s = raw.trim();
    if let Ok(v) = s.parse::<f64>() {
        return Ok(v);
    }
    let mut num_end = 0usize;
    for (i, c) in s.char_indices() {
        if c.is_ascii_digit() || c == '.' || c == '-' || c == '+' || c == 'e' || c == 'E' {
            num_end = i + c.len_utf8();
        } else {
            break;
        }
    }
    let num: f64 = s[..num_end]
        .trim()
        .parse()
        .map_err(|_| AttributeError(format!("invalid engineering value '{raw}'")))?;
    let unit = s[num_end..].trim();
    let mult = if unit.starts_with("MHz") || unit.starts_with("M") {
        1e6
    } else if unit.starts_with("kHz") || unit.starts_with("K") || unit.starts_with("k") {
        1e3
    } else if unit.starts_with("GHz") || unit.starts_with("G") {
        1e9
    } else if unit.starts_with("m") {
        1e-3
    } else if unit.starts_with("u") || unit.starts_with("µ") {
        1e-6
    } else if unit.starts_with("n") {
        1e-9
    } else if unit.starts_with("p") {
        1e-12
    } else {
        1.0
    };
    Ok(num * mult)
}
