use serde::{Deserialize, Serialize};
use std::fmt;
use thiserror::Error;

#[derive(Debug, Error)]
#[error("invalid color or font specification: '{0}'")]
pub struct FormatError(pub String);

/// RGBA color matching `java.awt.Color` XML serialization (`#rrggbb` or `#rrggbbaa`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Color {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub a: u8,
}

impl Color {
    pub const BLACK: Self = Self::rgb(0, 0, 0);
    pub const WHITE: Self = Self::rgb(255, 255, 255);
    pub const RED: Self = Self::rgb(255, 0, 0);
    pub const GREEN: Self = Self::rgb(0, 255, 0);
    pub const BLUE: Self = Self::rgb(0, 0, 255);
    pub const DARK_GRAY: Self = Self::rgb(64, 64, 64);
    pub const GRAY: Self = Self::rgb(128, 128, 128);
    pub const LIGHT_GRAY: Self = Self::rgb(192, 192, 192);
    pub const TRANSPARENT: Self = Self::rgba(255, 255, 255, 0);

    #[inline]
    pub const fn rgb(r: u8, g: u8, b: u8) -> Self {
        Self { r, g, b, a: 255 }
    }

    #[inline]
    pub const fn rgba(r: u8, g: u8, b: u8, a: u8) -> Self {
        Self { r, g, b, a }
    }

    #[inline]
    pub const fn from_argb_u32(argb: u32) -> Self {
        Self {
            a: ((argb >> 24) & 0xff) as u8,
            r: ((argb >> 16) & 0xff) as u8,
            g: ((argb >> 8) & 0xff) as u8,
            b: (argb & 0xff) as u8,
        }
    }

    #[inline]
    pub const fn to_argb_u32(self) -> u32 {
        ((self.a as u32) << 24)
            | ((self.r as u32) << 16)
            | ((self.g as u32) << 8)
            | (self.b as u32)
    }

    /// Parses `#rrggbb` or `#rrggbbaa`.
    pub fn parse_hex(s: &str) -> Result<Self, FormatError> {
        let raw = s.trim();
        let hex = raw
            .strip_prefix('#')
            .ok_or_else(|| FormatError(s.to_string()))?;
        if hex.len() == 6 {
            let v = u32::from_str_radix(hex, 16).map_err(|_| FormatError(s.to_string()))?;
            Ok(Self::rgb(
                ((v >> 16) & 0xff) as u8,
                ((v >> 8) & 0xff) as u8,
                (v & 0xff) as u8,
            ))
        } else if hex.len() == 8 {
            let v = u32::from_str_radix(hex, 16).map_err(|_| FormatError(s.to_string()))?;
            Ok(Self::rgba(
                ((v >> 24) & 0xff) as u8,
                ((v >> 16) & 0xff) as u8,
                ((v >> 8) & 0xff) as u8,
                (v & 0xff) as u8,
            ))
        } else {
            Err(FormatError(s.to_string()))
        }
    }

    /// Formats as `#rrggbb` (when `a == 255`) or `#rrggbbaa`.
    pub fn to_hex_string(self) -> String {
        if self.a == 255 {
            format!("#{:02x}{:02x}{:02x}", self.r, self.g, self.b)
        } else {
            format!("#{:02x}{:02x}{:02x}{:02x}", self.r, self.g, self.b, self.a)
        }
    }

    /// Formats strictly as `#rrggbb` (for SVG `stroke`/`fill`, with separate `opacity`).
    pub fn to_rgb_hex(self) -> String {
        format!("#{:02x}{:02x}{:02x}", self.r, self.g, self.b)
    }
}

impl Default for Color {
    fn default() -> Self {
        Self::BLACK
    }
}

impl fmt::Display for Color {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.to_hex_string())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum FontStyle {
    Plain,
    Bold,
    Italic,
    BoldItalic,
}

impl FontStyle {
    pub const fn is_bold(self) -> bool {
        matches!(self, Self::Bold | Self::BoldItalic)
    }

    pub const fn is_italic(self) -> bool {
        matches!(self, Self::Italic | Self::BoldItalic)
    }

    pub const fn from_flags(bold: bool, italic: bool) -> Self {
        match (bold, italic) {
            (false, false) => Self::Plain,
            (true, false) => Self::Bold,
            (false, true) => Self::Italic,
            (true, true) => Self::BoldItalic,
        }
    }

    pub const fn java_name(self) -> &'static str {
        match self {
            Self::Plain => "plain",
            Self::Bold => "bold",
            Self::Italic => "italic",
            Self::BoldItalic => "bolditalic",
        }
    }
}

/// Font specification matching Java `Attributes.forFont` (`"SansSerif bold 16"`).
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct FontSpec {
    pub family: String,
    pub style: FontStyle,
    pub size: u16,
}

impl FontSpec {
    pub fn new(family: impl Into<String>, style: FontStyle, size: u16) -> Self {
        Self {
            family: family.into(),
            style,
            size,
        }
    }

    pub fn default_label_font() -> Self {
        Self::new("SansSerif", FontStyle::Bold, 16)
    }

    pub fn default_plain_12() -> Self {
        Self::new("SansSerif", FontStyle::Plain, 12)
    }

    pub fn parse(s: &str) -> Result<Self, FormatError> {
        let parts: Vec<&str> = s.split_whitespace().collect();
        if parts.is_empty() {
            return Err(FormatError(s.to_string()));
        }
        // Support Java Font.decode style strings: "SansSerif bold 16", "SansSerif-BOLD-16", etc.
        if parts.len() == 1 && parts[0].contains('-') {
            let segs: Vec<&str> = parts[0].split('-').collect();
            if segs.len() == 3 {
                let family = segs[0].to_string();
                let style = parse_style(segs[1]);
                let size = segs[2].parse().map_err(|_| FormatError(s.to_string()))?;
                return Ok(Self {
                    family,
                    style,
                    size,
                });
            }
        }
        let last = parts.last().unwrap();
        if let Ok(size) = last.parse::<u16>() {
            if parts.len() >= 3 {
                let style_tok = parts[parts.len() - 2];
                if is_style_token(style_tok) {
                    let family = parts[..parts.len() - 2].join(" ");
                    return Ok(Self {
                        family,
                        style: parse_style(style_tok),
                        size,
                    });
                }
            }
            if parts.len() >= 2 {
                let family = parts[..parts.len() - 1].join(" ");
                return Ok(Self {
                    family,
                    style: FontStyle::Plain,
                    size,
                });
            }
        }
        Ok(Self::new(s.trim(), FontStyle::Plain, 12))
    }

    pub fn to_standard_string(&self) -> String {
        format!("{} {} {}", self.family, self.style.java_name(), self.size)
    }
}

fn is_style_token(tok: &str) -> bool {
    matches!(
        tok.to_ascii_lowercase().as_str(),
        "plain" | "bold" | "italic" | "bolditalic"
    )
}

fn parse_style(tok: &str) -> FontStyle {
    match tok.to_ascii_lowercase().as_str() {
        "bold" => FontStyle::Bold,
        "italic" => FontStyle::Italic,
        "bolditalic" => FontStyle::BoldItalic,
        _ => FontStyle::Plain,
    }
}

impl Default for FontSpec {
    fn default() -> Self {
        Self::default_label_font()
    }
}

impl fmt::Display for FontSpec {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.to_standard_string())
    }
}
