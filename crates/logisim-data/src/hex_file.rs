use crate::MemContents;
use std::fmt;
use thiserror::Error;

#[derive(Debug, Error)]
#[error("hex file error: {0}")]
pub struct HexFileError(pub String);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HexFileFormat {
    RawV2,
    WordsPlainV3,
    WordsAddressedV3,
    BytesPlainV3 { big_endian: bool },
    BytesAddressedV3 { big_endian: bool },
    Binary { big_endian: bool },
    AsciiEscaped { big_endian: bool },
}

impl HexFileFormat {
    pub fn header_line(self) -> Option<&'static str> {
        match self {
            Self::RawV2 => Some("v2.0 raw"),
            Self::WordsPlainV3 => Some("v3.0 hex words plain"),
            Self::WordsAddressedV3 => Some("v3.0 hex words addressed"),
            Self::BytesPlainV3 { big_endian: true } => Some("v3.0 hex bytes plain big-endian"),
            Self::BytesPlainV3 { big_endian: false } => Some("v3.0 hex bytes plain little-endian"),
            Self::BytesAddressedV3 { big_endian: true } => {
                Some("v3.0 hex bytes addressed big-endian")
            }
            Self::BytesAddressedV3 { big_endian: false } => {
                Some("v3.0 hex bytes addressed little-endian")
            }
            Self::Binary { .. } | Self::AsciiEscaped { .. } => None,
        }
    }
}

impl fmt::Display for HexFileFormat {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.header_line() {
            Some(h) => f.write_str(h),
            None => match self {
                Self::Binary { big_endian: true } => f.write_str("Binary data big-endian"),
                Self::Binary { big_endian: false } => f.write_str("Binary data little-endian"),
                Self::AsciiEscaped { big_endian: true } => {
                    f.write_str("ASCII bytes, with escapes, big-endian")
                }
                Self::AsciiEscaped { big_endian: false } => {
                    f.write_str("ASCII bytes, with escapes, little-endian")
                }
                _ => unreachable!(),
            },
        }
    }
}

#[derive(Clone, Debug)]
pub struct HexParseResult {
    pub format: HexFileFormat,
    pub warnings: Vec<String>,
}

/// Parses a Logisim `.circ` ROM/RAM `contents` attribute (`addr/data: A D\n<v2.0 raw>`).
pub fn parse_circ_rom_contents(raw: &str) -> Result<MemContents, HexFileError> {
    let mut lines = raw.lines();
    let header = lines.next().unwrap_or("").trim();
    let mut addr_bits = 8u8;
    let mut data_bits = 8u8;
    let body_owned: String;
    if let Some(rest) = header.strip_prefix("addr/data:") {
        let nums: Vec<&str> = rest.split_whitespace().collect();
        if nums.len() >= 2 {
            addr_bits = nums[0]
                .parse::<u8>()
                .map_err(|_| HexFileError(format!("bad addr/data header '{header}'")))?;
            data_bits = nums[1]
                .parse::<u8>()
                .map_err(|_| HexFileError(format!("bad addr/data header '{header}'")))?;
        }
        body_owned = lines.collect::<Vec<_>>().join("\n");
    } else {
        body_owned = raw.to_string();
    }
    let mut mem = MemContents::new(addr_bits, data_bits, false);
    parse_raw_v2_body(&body_owned, &mut mem)?;
    Ok(mem)
}

/// Serializes `MemContents` to Logisim `.circ` ROM/RAM attribute string (`addr/data: ...`).
pub fn save_circ_rom_contents(mem: &MemContents) -> String {
    let mut out = format!("addr/data: {} {}\n", mem.addr_bits(), mem.data_bits());
    out.push_str(&format_raw_v2_body(mem));
    out
}

/// Parses any supported Logisim hex text format into `mem` (detecting header line automatically).
pub fn parse_hex_text(text: &str, mem: &mut MemContents) -> Result<HexParseResult, HexFileError> {
    let mut non_empty_lines = text
        .lines()
        .map(|l| strip_comment(l).trim())
        .filter(|l| !l.is_empty());

    let Some(first) = non_empty_lines.next() else {
        return Ok(HexParseResult {
            format: HexFileFormat::WordsPlainV3,
            warnings: vec!["Empty file".to_string()],
        });
    };

    let low = first.to_ascii_lowercase();
    if low == "v2.0 raw" {
        let body = after_first_header_line(text);
        let warnings = parse_raw_v2_body(&body, mem)?;
        return Ok(HexParseResult {
            format: HexFileFormat::RawV2,
            warnings,
        });
    }

    if low.starts_with("v3.0 hex") {
        let big_endian = !low.contains("little-endian");
        let body = after_first_header_line(text);
        if low.contains("words") {
            let addressed = if low.contains("addressed") {
                true
            } else if low.contains("plain") {
                false
            } else {
                first_data_has_colon(&body)
            };
            return if addressed {
                let warnings = parse_v3_words_addressed(&body, mem)?;
                Ok(HexParseResult {
                    format: HexFileFormat::WordsAddressedV3,
                    warnings,
                })
            } else {
                let warnings = parse_v3_words_plain(&body, mem)?;
                Ok(HexParseResult {
                    format: HexFileFormat::WordsPlainV3,
                    warnings,
                })
            };
        } else if low.contains("bytes") {
            let addressed = if low.contains("addressed") {
                true
            } else if low.contains("plain") {
                false
            } else {
                first_data_has_colon(&body)
            };
            return if addressed {
                let warnings = parse_v3_bytes_addressed(&body, mem, big_endian)?;
                Ok(HexParseResult {
                    format: HexFileFormat::BytesAddressedV3 { big_endian },
                    warnings,
                })
            } else {
                let warnings = parse_v3_bytes_plain(&body, mem, big_endian)?;
                Ok(HexParseResult {
                    format: HexFileFormat::BytesPlainV3 { big_endian },
                    warnings,
                })
            };
        }
    }

    // Fallback: try v3 words addressed vs plain without header
    let warnings = if first_data_has_colon(text) {
        let mut w = vec!["Missing hex header; assuming v3.0 hex words addressed".to_string()];
        w.extend(parse_v3_words_addressed(text, mem)?);
        w
    } else {
        let mut w = vec!["Missing hex header; assuming v3.0 hex words plain".to_string()];
        w.extend(parse_v3_words_plain(text, mem)?);
        w
    };
    Ok(HexParseResult {
        format: HexFileFormat::WordsPlainV3,
        warnings,
    })
}

/// Parses raw bytes using `Binary` or `AsciiEscaped`, or falls back to UTF-8 text formats.
pub fn parse_hex_bytes_with_format(
    bytes: &[u8],
    format: HexFileFormat,
    mem: &mut MemContents,
) -> Result<HexParseResult, HexFileError> {
    match format {
        HexFileFormat::Binary { big_endian } => {
            pack_bytes_into_mem(bytes, mem, big_endian);
            Ok(HexParseResult {
                format,
                warnings: Vec::new(),
            })
        }
        HexFileFormat::AsciiEscaped { big_endian } => {
            let text = std::str::from_utf8(bytes)
                .map_err(|e| HexFileError(format!("invalid UTF-8 ASCII input: {e}")))?;
            let decoded = decode_escaped_ascii(text)?;
            pack_bytes_into_mem(&decoded, mem, big_endian);
            Ok(HexParseResult {
                format,
                warnings: Vec::new(),
            })
        }
        _ => {
            let text = std::str::from_utf8(bytes)
                .map_err(|e| HexFileError(format!("invalid UTF-8 hex input: {e}")))?;
            parse_hex_text(text, mem)
        }
    }
}

/// Serializes `MemContents` to string in the requested text format.
pub fn save_hex_text(mem: &MemContents, format: HexFileFormat) -> String {
    match format {
        HexFileFormat::RawV2 => {
            format!("v2.0 raw\n{}", format_raw_v2_body(mem))
        }
        HexFileFormat::WordsPlainV3 => {
            let mut out = String::from("v3.0 hex words plain\n");
            let width_chars = ((mem.data_bits() as usize) + 3) / 4;
            let n = mem.trimmed_len();
            let cols = 16usize;
            for base in (0..n).step_by(cols) {
                let end = (base + cols).min(n);
                for addr in base..end {
                    if addr > base {
                        out.push(' ');
                    }
                    out.push_str(&format!("{:0w$x}", mem.get(addr), w = width_chars));
                }
                out.push('\n');
            }
            out
        }
        HexFileFormat::WordsAddressedV3 => {
            let mut out = String::from("v3.0 hex words addressed\n");
            let addr_chars = ((mem.addr_bits() as usize) + 3) / 4;
            let data_chars = ((mem.data_bits() as usize) + 3) / 4;
            let n = mem.trimmed_len();
            let cols = 8usize;
            for base in (0..n).step_by(cols) {
                let end = (base + cols).min(n);
                if (base..end).all(|a| mem.get(a) == 0) {
                    continue;
                }
                out.push_str(&format!("{base:0aw$x}:", aw = addr_chars));
                for addr in base..end {
                    out.push_str(&format!(" {:0dw$x}", mem.get(addr), dw = data_chars));
                }
                out.push('\n');
            }
            out
        }
        HexFileFormat::BytesPlainV3 { big_endian } => {
            let bytes = unpack_mem_to_bytes(mem, big_endian);
            let mut out = format!(
                "v3.0 hex bytes plain {}\n",
                if big_endian {
                    "big-endian"
                } else {
                    "little-endian"
                }
            );
            for chunk in bytes.chunks(16) {
                for (i, b) in chunk.iter().enumerate() {
                    if i > 0 {
                        out.push(' ');
                    }
                    out.push_str(&format!("{b:02x}"));
                }
                out.push('\n');
            }
            out
        }
        HexFileFormat::BytesAddressedV3 { big_endian } => {
            let bytes = unpack_mem_to_bytes(mem, big_endian);
            let mut out = format!(
                "v3.0 hex bytes addressed {}\n",
                if big_endian {
                    "big-endian"
                } else {
                    "little-endian"
                }
            );
            for (idx, chunk) in bytes.chunks(16).enumerate() {
                if chunk.iter().all(|&b| b == 0) {
                    continue;
                }
                out.push_str(&format!("{:08x}:", idx * 16));
                for b in chunk {
                    out.push_str(&format!(" {b:02x}"));
                }
                out.push('\n');
            }
            out
        }
        HexFileFormat::Binary { big_endian } => {
            let bytes = unpack_mem_to_bytes(mem, big_endian);
            String::from_utf8_lossy(&bytes).into_owned()
        }
        HexFileFormat::AsciiEscaped { big_endian } => {
            let bytes = unpack_mem_to_bytes(mem, big_endian);
            encode_escaped_ascii(&bytes)
        }
    }
}

pub fn save_hex_bytes(mem: &MemContents, format: HexFileFormat) -> Vec<u8> {
    match format {
        HexFileFormat::Binary { big_endian } => unpack_mem_to_bytes(mem, big_endian),
        _ => save_hex_text(mem, format).into_bytes(),
    }
}

fn strip_comment(line: &str) -> &str {
    match line.find('#') {
        Some(idx) => &line[..idx],
        None => line,
    }
}

fn after_first_header_line(text: &str) -> String {
    let mut skipped = false;
    let mut kept = Vec::new();
    for line in text.lines() {
        if !skipped && !strip_comment(line).trim().is_empty() {
            skipped = true;
            continue;
        }
        kept.push(line);
    }
    kept.join("\n")
}

fn first_data_has_colon(text: &str) -> bool {
    text.lines()
        .map(|l| strip_comment(l).trim())
        .find(|l| !l.is_empty())
        .is_some_and(|l| l.contains(':'))
}

fn parse_raw_v2_body(body: &str, mem: &mut MemContents) -> Result<Vec<String>, HexFileError> {
    mem.clear_zero();
    let mut warnings = Vec::new();
    let mut addr = 0usize;
    let mask = mem.mask();
    let cap = mem.len();
    for line in body.lines() {
        let clean = strip_comment(line).trim();
        for tok in clean.split_whitespace() {
            if let Some((cnt_s, val_s)) = tok.split_once('*') {
                let count = cnt_s
                    .parse::<usize>()
                    .map_err(|_| HexFileError(format!("invalid repeat count in '{tok}'")))?;
                let val = parse_hex_word(val_s)?;
                if val > mask {
                    warnings.push(format!("value '{val_s}' truncated to {} bits", mem.data_bits()));
                }
                let masked = val & mask;
                for _ in 0..count {
                    if addr < cap {
                        mem.set(addr, masked);
                    }
                    addr += 1;
                }
            } else {
                let val = parse_hex_word(tok)?;
                if val > mask {
                    warnings.push(format!("value '{tok}' truncated to {} bits", mem.data_bits()));
                }
                if addr < cap {
                    mem.set(addr, val & mask);
                }
                addr += 1;
            }
        }
    }
    if addr > cap {
        warnings.push(format!("data exceeded memory size ({addr} > {cap})"));
    }
    Ok(warnings)
}

fn format_raw_v2_body(mem: &MemContents) -> String {
    let n = mem.trimmed_len();
    if n == 0 {
        return String::new();
    }
    let mut out = String::new();
    let mut i = 0usize;
    let mut line_items = 0usize;
    while i < n {
        let val = mem.get(i);
        let mut run = 1usize;
        while i + run < n && mem.get(i + run) == val {
            run += 1;
        }
        let token = if run >= 4 {
            format!("{run}*{val:x}")
        } else {
            // Emit one by one
            for k in 0..run {
                if line_items > 0 {
                    out.push(' ');
                }
                let v = mem.get(i + k);
                out.push_str(&format!("{v:x}"));
                line_items += 1;
                if line_items >= 16 {
                    out.push('\n');
                    line_items = 0;
                }
            }
            i += run;
            continue;
        };
        if line_items > 0 {
            out.push(' ');
        }
        out.push_str(&token);
        line_items += 1;
        if line_items >= 8 {
            out.push('\n');
            line_items = 0;
        }
        i += run;
    }
    if !out.ends_with('\n') && !out.is_empty() {
        out.push('\n');
    }
    out
}

fn parse_v3_words_plain(body: &str, mem: &mut MemContents) -> Result<Vec<String>, HexFileError> {
    mem.clear_zero();
    let mut warnings = Vec::new();
    let mut addr = 0usize;
    let cap = mem.len();
    let mask = mem.mask();
    for line in body.lines() {
        let clean = strip_comment(line).trim();
        for tok in clean.split_whitespace() {
            let val = parse_hex_word(tok)?;
            if val > mask {
                warnings.push(format!("value '{tok}' truncated to {} bits", mem.data_bits()));
            }
            if addr < cap {
                mem.set(addr, val & mask);
            }
            addr += 1;
        }
    }
    if addr > cap {
        warnings.push(format!("data exceeded memory size ({addr} > {cap})"));
    }
    Ok(warnings)
}

fn parse_v3_words_addressed(body: &str, mem: &mut MemContents) -> Result<Vec<String>, HexFileError> {
    mem.clear_zero();
    let mut warnings = Vec::new();
    let cap = mem.len();
    let mask = mem.mask();
    for line in body.lines() {
        let mut clean = strip_comment(line).trim_end();
        if let Some(dbl) = clean.find("  ") {
            clean = &clean[..dbl];
        }
        let clean = clean.trim();
        if clean.is_empty() {
            continue;
        }
        let (addr_s, rest) = clean
            .split_once(':')
            .ok_or_else(|| HexFileError(format!("missing ':' in addressed line '{clean}'")))?;
        let mut addr = parse_hex_word(addr_s.trim())? as usize;
        for tok in rest.split_whitespace() {
            let val = parse_hex_word(tok)?;
            if val > mask {
                warnings.push(format!("value '{tok}' truncated to {} bits", mem.data_bits()));
            }
            if addr < cap {
                mem.set(addr, val & mask);
            } else {
                warnings.push(format!("address 0x{addr:x} out of range"));
            }
            addr += 1;
        }
    }
    Ok(warnings)
}

fn parse_v3_bytes_plain(
    body: &str,
    mem: &mut MemContents,
    big_endian: bool,
) -> Result<Vec<String>, HexFileError> {
    let mut hex_digits = String::new();
    for line in body.lines() {
        let clean = strip_comment(line);
        for c in clean.chars() {
            if !c.is_whitespace() {
                if !c.is_ascii_hexdigit() {
                    return Err(HexFileError(format!("invalid hex digit '{c}'")));
                }
                hex_digits.push(c);
            }
        }
    }
    if hex_digits.len() % 2 != 0 {
        hex_digits.push('0');
    }
    let bytes: Vec<u8> = hex_digits
        .as_bytes()
        .chunks(2)
        .map(|pair| {
            let s = std::str::from_utf8(pair).unwrap();
            u8::from_str_radix(s, 16).unwrap()
        })
        .collect();
    mem.clear_zero();
    pack_bytes_into_mem(&bytes, mem, big_endian);
    Ok(Vec::new())
}

fn parse_v3_bytes_addressed(
    body: &str,
    mem: &mut MemContents,
    big_endian: bool,
) -> Result<Vec<String>, HexFileError> {
    mem.clear_zero();
    let warnings = Vec::new();
    let word_bits = mem.data_bits() as usize;
    let word_bytes = (word_bits + 7) / 8;
    let mut buf: Vec<u8> = Vec::new();

    for line in body.lines() {
        let mut clean = strip_comment(line);
        if let Some(colon) = clean.find(':') {
            let after_colon = &clean[colon + 1..];
            // Double space after payload ends hex bytes (xxd ASCII column)
            if let Some(dbl) = after_colon.trim_start().find("  ") {
                let trimmed = after_colon.trim_start();
                let payload = &trimmed[..dbl];
                let addr_s = &clean[..colon];
                let boffs = parse_hex_word(addr_s.trim())? as usize;
                let line_bytes = parse_byte_stream(payload)?;
                write_bytes_at_offset(&mut buf, boffs, &line_bytes);
                continue;
            }
        }
        clean = clean.trim();
        if clean.is_empty() {
            continue;
        }
        let (addr_s, rest) = clean
            .split_once(':')
            .ok_or_else(|| HexFileError(format!("missing ':' in byte line '{clean}'")))?;
        let boffs = parse_hex_word(addr_s.trim())? as usize;
        let line_bytes = parse_byte_stream(rest)?;
        write_bytes_at_offset(&mut buf, boffs, &line_bytes);
    }

    let max_bytes = mem.len() * word_bytes;
    if buf.len() > max_bytes {
        buf.truncate(max_bytes);
    }
    pack_bytes_into_mem(&buf, mem, big_endian);
    Ok(warnings)
}

fn write_bytes_at_offset(buf: &mut Vec<u8>, boffs: usize, data: &[u8]) {
    if boffs + data.len() > buf.len() {
        buf.resize(boffs + data.len(), 0);
    }
    buf[boffs..boffs + data.len()].copy_from_slice(data);
}

fn parse_byte_stream(s: &str) -> Result<Vec<u8>, HexFileError> {
    let digits: String = s.chars().filter(|c| !c.is_whitespace()).collect();
    if digits.len() % 2 != 0 {
        return Err(HexFileError(format!("odd number of hex digits in '{s}'")));
    }
    let mut out = Vec::with_capacity(digits.len() / 2);
    for pair in digits.as_bytes().chunks(2) {
        let p = std::str::from_utf8(pair).unwrap();
        out.push(
            u8::from_str_radix(p, 16)
                .map_err(|_| HexFileError(format!("invalid hex byte '{p}'")))?,
        );
    }
    Ok(out)
}

fn parse_hex_word(tok: &str) -> Result<u64, HexFileError> {
    let cleaned = tok.strip_prefix("0x").or_else(|| tok.strip_prefix("0X")).unwrap_or(tok);
    u64::from_str_radix(cleaned, 16)
        .map_err(|_| HexFileError(format!("invalid hex value '{tok}'")))
}

fn pack_bytes_into_mem(bytes: &[u8], mem: &mut MemContents, big_endian: bool) {
    mem.clear_zero();
    let d = mem.data_bits() as usize;
    let bpw = (d + 7) / 8;
    let total_words = (bytes.len() + bpw - 1) / bpw;
    let limit = total_words.min(mem.len());
    let mask = mem.mask();
    for w in 0..limit {
        let mut word = 0u64;
        for b_idx in 0..bpw {
            let byte = bytes.get(w * bpw + b_idx).copied().unwrap_or(0) as u64;
            if big_endian {
                word = (word << 8) | byte;
            } else {
                word |= byte << (8 * b_idx);
            }
        }
        mem.set(w, word & mask);
    }
}

fn unpack_mem_to_bytes(mem: &MemContents, big_endian: bool) -> Vec<u8> {
    let n = mem.trimmed_len();
    let bpw = ((mem.data_bits() as usize) + 7) / 8;
    let mut bytes = Vec::with_capacity(n * bpw);
    for w in 0..n {
        let val = mem.get(w);
        if big_endian {
            for b_idx in (0..bpw).rev() {
                bytes.push(((val >> (8 * b_idx)) & 0xff) as u8);
            }
        } else {
            for b_idx in 0..bpw {
                bytes.push(((val >> (8 * b_idx)) & 0xff) as u8);
            }
        }
    }
    bytes
}

fn decode_escaped_ascii(text: &str) -> Result<Vec<u8>, HexFileError> {
    let mut out = Vec::new();
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\\' {
            let esc = chars
                .next()
                .ok_or_else(|| HexFileError("trailing '\\' in escaped ASCII".to_string()))?;
            match esc {
                'n' => out.push(b'\n'),
                'r' => out.push(b'\r'),
                't' => out.push(b'\t'),
                '0' => out.push(0),
                '\\' => out.push(b'\\'),
                '\'' => out.push(b'\''),
                '"' => out.push(b'"'),
                'a' => out.push(0x07),
                'b' => out.push(0x08),
                'v' => out.push(0x0b),
                'f' => out.push(0x0c),
                '?' => out.push(b'?'),
                'x' => {
                    let h1 = chars
                        .next()
                        .ok_or_else(|| HexFileError("incomplete \\xHH escape".to_string()))?;
                    let h2 = chars
                        .next()
                        .ok_or_else(|| HexFileError("incomplete \\xHH escape".to_string()))?;
                    let byte = u8::from_str_radix(&format!("{h1}{h2}"), 16)
                        .map_err(|_| HexFileError(format!("invalid \\x{h1}{h2} escape")))?;
                    out.push(byte);
                }
                other => return Err(HexFileError(format!("unknown escape '\\{other}'"))),
            }
        } else if (' '..='~').contains(&c) {
            out.push(c as u8);
        }
    }
    Ok(out)
}

fn encode_escaped_ascii(bytes: &[u8]) -> String {
    let mut out = String::new();
    for &b in bytes {
        match b {
            b'\n' => out.push_str("\\n"),
            b'\r' => out.push_str("\\r"),
            b'\t' => out.push_str("\\t"),
            0 => out.push_str("\\0"),
            b'\\' => out.push_str("\\\\"),
            b'\'' => out.push_str("\\'"),
            b'"' => out.push_str("\\\""),
            0x07 => out.push_str("\\a"),
            0x08 => out.push_str("\\b"),
            0x0b => out.push_str("\\v"),
            0x0c => out.push_str("\\f"),
            0x20..=0x7e => out.push(b as char),
            other => out.push_str(&format!("\\x{other:02x}")),
        }
    }
    out
}
