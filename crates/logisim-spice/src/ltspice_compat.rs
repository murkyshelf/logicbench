use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};

/// One parametric sweep axis extracted from an LTspice `.step` directive.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct StepAxis {
    /// Target kind: `"param"`, `"temp"`, or source element name (e.g. `"V1"`).
    pub target_kind: String,
    /// Parameter or source name (e.g. `"R"`, `"temp"`, `"V1"`).
    pub target_name: String,
    /// Discrete ordered sweep values evaluated in order.
    pub values: Vec<f64>,
}

/// One instantiated point in a `.step` sweep run.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct StepAssignment {
    pub pairs: Vec<(String, f64)>,
}

impl StepAssignment {
    /// Human-readable label for a stepped waveform trace set (e.g. `"R=1k, temp=50"`).
    pub fn label(&self) -> String {
        if self.pairs.is_empty() {
            return String::new();
        }
        self.pairs
            .iter()
            .map(|(k, v)| format!("{k}={}", thevenin_types::format_si(*v)))
            .collect::<Vec<_>>()
            .join(", ")
    }
}

/// Decodes text bytes that may be UTF-8 (with optional BOM), UTF-16LE (with/without BOM),
/// UTF-16BE, or ISO-8859-1/Windows-1252 (common in LTspice `.asc`/`.asy`/`.raw`/`.lib` files).
pub fn decode_ltspice_bytes(bytes: &[u8]) -> String {
    if bytes.starts_with(&[0xEF, 0xBB, 0xBF]) {
        return decode_utf8_or_latin1(&bytes[3..]);
    }
    if bytes.starts_with(&[0xFF, 0xFE]) {
        return decode_utf16_le(&bytes[2..]);
    }
    if bytes.starts_with(&[0xFE, 0xFF]) {
        return decode_utf16_be(&bytes[2..]);
    }
    // Heuristic BOM-less UTF-16LE detection: LTspice XVII+ writes UTF-16LE without BOM
    // on Windows/Wine (every ASCII byte paired with 0x00 high byte).
    if bytes.len() >= 8 && bytes.len() % 2 == 0 {
        let odd_zeros = bytes.iter().skip(1).step_by(2).take(32).filter(|&&b| b == 0).count();
        let even_nonzero = bytes.iter().step_by(2).take(32).filter(|&&b| b != 0).count();
        if odd_zeros >= 8 && even_nonzero >= 8 {
            return decode_utf16_le(bytes);
        }
    }
    decode_utf8_or_latin1(bytes)
}

fn decode_utf8_or_latin1(bytes: &[u8]) -> String {
    match std::str::from_utf8(bytes) {
        Ok(s) => s.to_owned(),
        Err(_) => bytes.iter().map(|&b| b as char).collect(),
    }
}

fn decode_utf16_le(bytes: &[u8]) -> String {
    let units: Vec<u16> = bytes
        .chunks_exact(2)
        .map(|c| u16::from_le_bytes([c[0], c[1]]))
        .collect();
    String::from_utf16_lossy(&units)
}

fn decode_utf16_be(bytes: &[u8]) -> String {
    let units: Vec<u16> = bytes
        .chunks_exact(2)
        .map(|c| u16::from_be_bytes([c[0], c[1]]))
        .collect();
    String::from_utf16_lossy(&units)
}

/// Parses a SPICE numeric literal with SI suffixes, normalizing LTspice's `µ`/`μ` to `u`
/// and optional unit tails (`V`, `A`, `Hz`, `Ohm`, `H`, `F`, `s`).
pub fn parse_spice_value(raw: &str) -> Option<f64> {
    let mut s = raw
        .trim()
        .replace('\u{00B5}', "u")
        .replace('\u{03BC}', "u");
    if s.is_empty() {
        return None;
    }
    // Strip optional enclosing braces only if pure number inside
    if let Some(inner) = s.strip_prefix('{').and_then(|v| v.strip_suffix('}')) {
        s = inner.trim().to_string();
    }
    // Common SPICE value parser handles T, G, Meg, k, m, u, n, p, f, a, mil
    if let Some(v) = thevenin_types::parse::parse_spice_number(&s) {
        return Some(v);
    }
    // Fallback strip trailing unit markers like `Ohm`, `Ω`, `Hz`, `V`, `A`
    let cleaned = s
        .trim_end_matches(['Ω', 'V', 'v', 'A', 'a', 'H', 'h', 'F', 'f', 's', 'S'])
        .trim_end_matches("Ohm")
        .trim_end_matches("ohm")
        .trim_end_matches("Hz")
        .trim_end_matches("hz");
    thevenin_types::parse::parse_spice_number(cleaned)
}

/// Formats a numeric value using compact SPICE SI suffix notation (`1k`, `4.7u`, `100Meg`).
pub fn format_spice_si(val: f64) -> String {
    thevenin_types::format_si(val)
}

/// Built-in default models commonly referenced in LTspice schematics without explicit `.model` cards.
fn builtin_ltspice_model_card(name: &str) -> Option<&'static str> {
    match name.to_ascii_uppercase().as_str() {
        "1N4148" | "D1N4148" => Some(
            ".model 1N4148 D(Is=2.52n Rs=0.568 N=1.752 Cjo=4p M=0.4 tt=20n BV=100 IBV=100u)",
        ),
        "1N4007" | "D1N4007" => Some(
            ".model 1N4007 D(Is=7.02e-9 Rs=0.034 N=1.808 BV=1000 IBV=5u Cjo=26p VJ=0.6 M=0.33 tt=5.7u)",
        ),
        "1N5819" => Some(
            ".model 1N5819 D(Is=3.17e-5 Rs=0.042 N=1.18 Cjo=110p M=0.5 EG=0.69 XTI=2 BV=40 IBV=1m)",
        ),
        "1N4733" | "D_ZENER" | "ZENER_5V1" => Some(
            ".model 1N4733 D(Is=1e-14 Rs=1.5 N=1.05 BV=5.1 IBV=5m Cjo=40p)",
        ),
        "LED" | "LED_RED" => Some(
            ".model LED D(Is=1e-22 Rs=2.5 N=1.8 BV=5 IBV=10u Cjo=15p)",
        ),
        "2N2222" | "Q2N2222" | "2N2222A" => Some(
            ".model 2N2222 NPN(Is=14.34f Xti=3 Eg=1.11 Vaf=74.03 Bf=255.9 Ne=1.307 Ise=14.34f Ikf=0.2847 Xtb=1.5 Br=6.092 Nc=2 Isc=0 Ikr=0 Rc=1 Cjc=7.306p Mjc=0.3416 Vjc=0.75 Fc=0.5 Cje=22.01p Mje=0.377 Vje=0.75 Tr=46.91n Tf=411.1p Itf=0.6 Vtf=1.7 Xtf=3 Rb=10)",
        ),
        "2N3904" | "Q2N3904" => Some(
            ".model 2N3904 NPN(Is=6.734f Xti=3 Eg=1.11 Vaf=74.03 Bf=416.4 Ne=1.259 Ise=6.734f Ikf=66.78m Xtb=1.5 Br=0.7371 Rc=1 Cjc=3.638p Mjc=0.3085 Vjc=0.75 Fc=0.5 Cje=4.493p Mje=0.2593 Vje=0.75 Tr=239.5n Tf=301.2p Itf=0.4 Vtf=4 Xtf=2 Rb=10)",
        ),
        "2N3906" | "Q2N3906" => Some(
            ".model 2N3906 PNP(Is=1.41f Xti=3 Eg=1.11 Vaf=18.7 Bf=180.7 Ne=1.5 Ise=0 Ikf=80m Xtb=1.5 Br=4.977 Rc=2.5 Cjc=9.728p Mjc=0.5776 Vjc=0.75 Fc=0.5 Cje=8.063p Mje=0.3677 Vje=0.75 Tr=33.42n Tf=179.3p Itf=0.4 Vtf=4 Xtf=2 Rb=10)",
        ),
        "2N7002" | "NMOS" | "NMOS_STD" => Some(
            ".model NMOS_STD VDMOS(Rg=3 Vto=1.6 Kp=0.8 Rd=0.5 Rs=0.3 Cgdmax=50p Cgdmin=5p Cgs=50p Cjo=30p Is=1p)",
        ),
        "IRFZ44N" => Some(
            ".model IRFZ44N VDMOS(Rg=3 Vto=3.7 Rd=8m Rs=5m Rb=10m Kp=45 Cgdmax=2n Cgdmin=150p Cgs=1.5n Cjo=1n Is=5p)",
        ),
        "PMOS" | "PMOS_STD" | "IRF9540" => Some(
            ".model PMOS_STD VDMOS(pchan Rg=3 Vto=-3.5 Rd=0.08 Rs=0.05 Rb=0.05 Kp=15 Cgdmax=1.2n Cgdmin=100p Cgs=1n Cjo=800p Is=5p)",
        ),
        "2N5457" | "NJF" => Some(
            ".model 2N5457 NJF(Beta=1.125m Betatce=-0.5 Rd=1 Rs=1 Lambda=2.3m Vto=-1.5 Vtotc=-2.5m Is=181.3f Cgd=4p Pb=1 Fc=0.5 Cgs=4.627p Kf=1.045e-17 Af=1)",
        ),
        "SW" | "SW_STD" => Some(".model SW_STD SW(Ron=0.1 Roff=1e9 Vt=2.5 Vh=0.1)"),
        _ => None,
    }
}

/// Output of preparing an LTspice-flavored netlist for standard SPICE3 / `thevenin` execution.
#[derive(Clone, Debug)]
pub struct PreparedDeck {
    /// Clean SPICE netlist text (without `.step` directives).
    pub deck: String,
    /// Extracted `.step` axes (if any).
    pub step_axes: Vec<StepAxis>,
    /// Warnings / notes emitted during LTspice dialect normalization.
    pub warnings: Vec<String>,
}

/// Normalizes an LTspice / PSpice / ngspice netlist into clean SPICE syntax:
/// - Handles UTF-16 / BOM / `µ` micro prefix -> `u`
/// - Expands LTspice `Rser`/`Rpar`/`IC` component parasitics cleanly
/// - Strips cosmetic LTspice attributes (`mfg=`, `tol=`, `pwr=`, `.backanno`, `plotwinsize`, etc.)
/// - Strips standard LTspice `.lib standard.*` references when built-in models satisfy them
/// - Extracts `.step` sweep axes into `PreparedDeck::step_axes`
/// - Injects default `.model` cards for referenced built-in diodes/BJTs/MOSFETs if missing
pub fn prepare_ltspice_deck(raw: &str) -> PreparedDeck {
    let text = raw
        .trim_start_matches('\u{FEFF}')
        .replace("\r\n", "\n")
        .replace('\r', "\n")
        .replace('\u{00B5}', "u")
        .replace('\u{03BC}', "u");

    // Step 1: unfold `+` continuation lines so element & `.model` parsing handles multi-line cards cleanly
    let mut logical_lines: Vec<String> = Vec::new();
    let mut in_control = false;
    for raw_line in text.lines() {
        let trimmed = raw_line.trim();
        let lower = trimmed.to_ascii_lowercase();
        if lower.starts_with(".control") {
            in_control = true;
            logical_lines.push(raw_line.to_string());
            continue;
        }
        if lower.starts_with(".endc") {
            in_control = false;
            logical_lines.push(raw_line.to_string());
            continue;
        }
        if !in_control && trimmed.starts_with('+') {
            if let Some(prev) = logical_lines.last_mut() {
                prev.push(' ');
                prev.push_str(trimmed[1..].trim());
                continue;
            }
        }
        logical_lines.push(raw_line.to_string());
    }

    let mut out_lines: Vec<String> = Vec::new();
    let mut step_axes: Vec<StepAxis> = Vec::new();
    let mut warnings: Vec<String> = Vec::new();
    let mut defined_models: HashSet<String> = HashSet::new();
    let mut referenced_models: Vec<String> = Vec::new();
    let mut end_line_seen = false;
    let mut aux_counter = 0usize;

    // Ensure a title line exists at line 0 (SPICE requires line 0 not to be eaten if it's an element)
    if let Some(first) = logical_lines.first() {
        let t = first.trim();
        let starts_like_element_or_dot = t.starts_with('.')
            || t.split_whitespace().next().is_some_and(|tok| {
                let b = tok.as_bytes().first().copied().unwrap_or(0);
                matches!(
                    b.to_ascii_uppercase(),
                    b'R' | b'C' | b'L' | b'D' | b'Q' | b'M' | b'J' | b'V' | b'I' | b'E' | b'F'
                        | b'G' | b'H' | b'B' | b'S' | b'W' | b'K' | b'T' | b'O' | b'X'
                ) && tok.len() >= 2
            });
        if !t.starts_with('*') && starts_like_element_or_dot {
            out_lines.push("* Logisim-evolution LTspice netlist".to_string());
        }
    } else {
        out_lines.push("* Empty SPICE netlist".to_string());
    }

    for line in &logical_lines {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('*') || trimmed.starts_with(';') {
            out_lines.push(line.clone());
            continue;
        }

        let lower = trimmed.to_ascii_lowercase();
        if lower == ".end" {
            end_line_seen = true;
            continue;
        }
        if lower == ".backanno" {
            continue;
        }
        // LTspice often embeds `.lib C:\...\standard.dio` or `.lib standard.bjt`
        if (lower.starts_with(".lib ") || lower.starts_with(".inc ") || lower.starts_with(".include "))
            && (lower.contains("standard.dio")
                || lower.contains("standard.bjt")
                || lower.contains("standard.mos")
                || lower.contains("standard.jft")
                || lower.contains("standard.res")
                || lower.contains("standard.cap")
                || lower.contains("standard.ind"))
        {
            warnings.push(format!("Substituted built-in model library for `{trimmed}`"));
            continue;
        }

        // Handle `.step`
        if lower.starts_with(".step ") {
            if let Some(axis) = parse_step_directive(trimmed) {
                step_axes.push(axis);
            } else {
                warnings.push(format!("Ignored unsupported `.step` syntax: `{trimmed}`"));
            }
            continue;
        }

        // Alias `.measure` -> `.meas`
        if lower.starts_with(".measure ") {
            let replaced = format!(".meas {}", &trimmed[9..]);
            out_lines.push(replaced);
            continue;
        }

        // Filter LTspice UI-only `.options plotwinsize=... nomarch ...`
        if lower.starts_with(".opt ") || lower.starts_with(".option ") || lower.starts_with(".options ") {
            let cleaned = clean_ltspice_options(trimmed);
            if !cleaned.is_empty() {
                out_lines.push(cleaned);
            }
            continue;
        }

        // Track & clean `.model` cards (strip datasheet-only fields like mfg= Vds= Ron= Qg= Ipk= typ=)
        if lower.starts_with(".model ") {
            let cleaned = clean_model_card(trimmed, &mut defined_models);
            out_lines.push(cleaned);
            continue;
        }

        // Check passive & semiconductor elements for LTspice-specific inline parameters (`Rser=`, `Rpar=`, `tol=`, etc.)
        let first_char = trimmed.chars().next().unwrap_or(' ').to_ascii_uppercase();
        if !trimmed.starts_with('.') {
            if let Some(rewritten) = rewrite_ltspice_element(
                trimmed,
                first_char,
                &mut aux_counter,
                &mut referenced_models,
            ) {
                out_lines.extend(rewritten);
                continue;
            }
        }

        out_lines.push(trimmed.to_string());
    }

    // Inject any missing built-in LTspice models before `.end`
    let mut injected: HashSet<String> = HashSet::new();
    for m in &referenced_models {
        let key = m.to_ascii_uppercase();
        if !defined_models.contains(&key) && injected.insert(key.clone()) {
            if let Some(card) = builtin_ltspice_model_card(&key) {
                out_lines.push(card.to_string());
            } else if matches!(key.as_str(), "D" | "D_DEFAULT") {
                out_lines.push(".model D D(Is=1e-14 N=1 Rs=0.05 Cjo=2p)".to_string());
            } else if key == "NPN" {
                out_lines.push(".model NPN NPN(Bf=150 Is=1e-15 Vaf=100)".to_string());
            } else if key == "PNP" {
                out_lines.push(".model PNP PNP(Bf=150 Is=1e-15 Vaf=100)".to_string());
            }
        }
    }

    if end_line_seen || !out_lines.iter().any(|l| l.trim().eq_ignore_ascii_case(".end")) {
        out_lines.push(".end".to_string());
    }

    PreparedDeck {
        deck: out_lines.join("\n"),
        step_axes,
        warnings,
    }
}

fn clean_ltspice_options(line: &str) -> String {
    let mut kept = Vec::new();
    for tok in line.split_whitespace().skip(1) {
        let tl = tok.to_ascii_lowercase();
        let key = tl.split('=').next().unwrap_or(&tl);
        if matches!(
            key,
            "plotwinsize"
                | "nomarch"
                | "baudrate"
                | "numdgt"
                | "measdgt"
                | "plotreltol"
                | "plotvntol"
                | "plotabstol"
                | "topologycheck"
                | "meascplxfmt"
        ) {
            continue;
        }
        kept.push(tok);
    }
    if kept.is_empty() {
        String::new()
    } else {
        format!(".options {}", kept.join(" "))
    }
}

fn clean_model_card(line: &str, defined: &mut HashSet<String>) -> String {
    let tokens: Vec<&str> = line.split_whitespace().collect();
    if tokens.len() >= 2 {
        defined.insert(tokens[1].to_ascii_uppercase());
    }
    // Strip datasheet metadata inside `.model Name Kind(...)`: mfg= Vds= Ron= Qg= Ipk= typ=
    if let Some(lparen) = line.find('(') {
        if let Some(rparen) = line.rfind(')') {
            let head = &line[..lparen].trim_end();
            let inner = &line[lparen + 1..rparen];
            let mut filtered_params = Vec::new();
            for p in inner.split_whitespace() {
                let k = p.split('=').next().unwrap_or("").to_ascii_lowercase();
                if matches!(k.as_str(), "mfg" | "vds" | "ron" | "qg" | "ipk" | "typ" | "vceo" | "icrating" | "iave" | "vpk") {
                    continue;
                }
                filtered_params.push(p);
            }
            return format!("{head} ({})", filtered_params.join(" "));
        }
    }
    line.to_string()
}

fn rewrite_ltspice_element(
    line: &str,
    first_char: char,
    aux_counter: &mut usize,
    referenced_models: &mut Vec<String>,
) -> Option<Vec<String>> {
    let tokens: Vec<&str> = line.split_whitespace().collect();
    match first_char {
        'R' if tokens.len() >= 4 => {
            // Strip BOM attributes like `tol=1%`, `pwr=0.25`, `mfg=...`
            let mut kept = vec![tokens[0], tokens[1], tokens[2], tokens[3]];
            for t in &tokens[4..] {
                let tl = t.to_ascii_lowercase();
                if tl.starts_with("tol=") || tl.starts_with("pwr=") || tl.starts_with("mfg=") {
                    continue;
                }
                kept.push(t);
            }
            Some(vec![kept.join(" ")])
        }
        'C' | 'L' if tokens.len() >= 4 => {
            let name = tokens[0];
            let n1 = tokens[1];
            let n2 = tokens[2];
            let val = tokens[3];
            let mut rser: Option<f64> = None;
            let mut rpar: Option<f64> = None;
            let mut extras = Vec::new();
            for t in &tokens[4..] {
                let tl = t.to_ascii_lowercase();
                if let Some(rhs) = tl.strip_prefix("rser=") {
                    if let Some(v) = parse_spice_value(rhs) {
                        if v > 0.0 {
                            rser = Some(v);
                        }
                    }
                    continue;
                }
                if let Some(rhs) = tl.strip_prefix("rpar=") {
                    if let Some(v) = parse_spice_value(rhs) {
                        if v > 0.0 {
                            rpar = Some(v);
                        }
                    }
                    continue;
                }
                if tl.starts_with("ic=") {
                    extras.push(*t);
                }
                // Strip LTspice metadata parameters like Ipk=, Rms=, mfg=, pn=
            }
            let mut out = Vec::new();
            let mid_node = if rser.is_some() {
                *aux_counter += 1;
                let node = format!("__aux_{name}_{}", *aux_counter);
                out.push(format!(
                    "R__ser_{name}_{} {n1} {node} {}",
                    *aux_counter,
                    format_spice_si(rser.unwrap())
                ));
                node
            } else {
                n1.to_string()
            };
            let mut main_card = format!("{name} {mid_node} {n2} {val}");
            if !extras.is_empty() {
                main_card.push(' ');
                main_card.push_str(&extras.join(" "));
            }
            out.push(main_card);
            if let Some(rp) = rpar {
                *aux_counter += 1;
                out.push(format!(
                    "R__par_{name}_{} {n1} {n2} {}",
                    *aux_counter,
                    format_spice_si(rp)
                ));
            }
            Some(out)
        }
        'V' if tokens.len() >= 4 => {
            // Check for trailing LTspice `Rser=` on Voltage source
            let mut rser: Option<f64> = None;
            let mut kept: Vec<String> = Vec::with_capacity(tokens.len());
            for t in &tokens {
                let tl = t.to_ascii_lowercase();
                if let Some(rhs) = tl.strip_prefix("rser=") {
                    if let Some(v) = parse_spice_value(rhs) {
                        if v > 0.0 {
                            rser = Some(v);
                        }
                    }
                    continue;
                }
                kept.push((*t).to_string());
            }
            if let Some(rs) = rser {
                let name = &tokens[0];
                let n1 = &tokens[1];
                *aux_counter += 1;
                let mid = format!("__aux_{name}_{}", *aux_counter);
                kept[1] = mid.clone();
                Some(vec![
                    kept.join(" "),
                    format!("R__ser_{name}_{} {mid} {n1} {}", *aux_counter, format_spice_si(rs)),
                ])
            } else {
                None
            }
        }
        'D' if tokens.len() >= 4 => {
            referenced_models.push(tokens[3].to_string());
            None
        }
        'Q' if tokens.len() >= 5 => {
            let model_tok = if tokens.len() >= 6 && builtin_ltspice_model_card(tokens[5]).is_some() {
                tokens[5]
            } else {
                tokens[4]
            };
            referenced_models.push(model_tok.to_string());
            None
        }
        'M' if tokens.len() >= 5 => {
            // Handle 3-pin VDMOS (`M1 d g s model`) OR 4-pin (`M1 d g s b model`)
            let model_tok = if tokens.len() >= 6
                && !tokens[5].contains('=')
                && !tokens[4].eq_ignore_ascii_case("NMOS")
                && !tokens[4].eq_ignore_ascii_case("PMOS")
                && !tokens[4].eq_ignore_ascii_case("VDMOS")
            {
                tokens[5]
            } else {
                tokens[4]
            };
            referenced_models.push(model_tok.to_string());
            None
        }
        'J' if tokens.len() >= 5 => {
            referenced_models.push(tokens[4].to_string());
            None
        }
        'S' if tokens.len() >= 6 => {
            referenced_models.push(tokens[5].to_string());
            None
        }
        'B' => {
            // Convert LTspice `if(cond, t, f)` calls in behavioral B sources into `(cond) ? (t) : (f)`
            let rewritten = convert_ltspice_if_calls(line);
            if rewritten != line {
                Some(vec![rewritten])
            } else {
                None
            }
        }
        _ => None,
    }
}

/// Converts simple LTspice `if(cond, a, b)` function calls into SPICE ternary expressions.
pub fn convert_ltspice_if_calls(input: &str) -> String {
    let lower = input.to_ascii_lowercase();
    if !lower.contains("if(") {
        return input.to_string();
    }
    let mut out = String::with_capacity(input.len() + 16);
    let chars: Vec<char> = input.chars().collect();
    let lower_chars: Vec<char> = lower.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        let prev_is_ident = i > 0 && (chars[i - 1].is_ascii_alphanumeric() || chars[i - 1] == '_');
        if !prev_is_ident
            && i + 3 <= chars.len()
            && lower_chars[i] == 'i'
            && lower_chars[i + 1] == 'f'
            && lower_chars[i + 2] == '('
        {
            if let Some((end_idx, args)) = extract_call_args(&chars, i + 3) {
                if args.len() == 3 {
                    let c = convert_ltspice_if_calls(&args[0]);
                    let t = convert_ltspice_if_calls(&args[1]);
                    let f = convert_ltspice_if_calls(&args[2]);
                    out.push_str(&format!("(({c}) ? ({t}) : ({f}))"));
                    i = end_idx + 1;
                    continue;
                }
            }
        }
        out.push(chars[i]);
        i += 1;
    }
    out
}

fn extract_call_args(chars: &[char], start: usize) -> Option<(usize, Vec<String>)> {
    let mut depth = 1usize;
    let mut cur = String::new();
    let mut args = Vec::new();
    let mut i = start;
    while i < chars.len() {
        match chars[i] {
            '(' => {
                depth += 1;
                cur.push('(');
            }
            ')' => {
                depth -= 1;
                if depth == 0 {
                    args.push(cur.trim().to_string());
                    return Some((i, args));
                }
                cur.push(')');
            }
            ',' if depth == 1 => {
                args.push(cur.trim().to_string());
                cur.clear();
            }
            c => cur.push(c),
        }
        i += 1;
    }
    None
}

/// Parses LTspice `.step` directives:
/// - `.step [lin|oct|dec] param <name> <start> <stop> <step_or_pts>`
/// - `.step param <name> list <v1> <v2> ...`
/// - `.step [lin|oct|dec] temp <start> <stop> <step>` / `.step temp list ...`
/// - `.step [lin|oct|dec] <src> <start> <stop> <step>`
pub fn parse_step_directive(line: &str) -> Option<StepAxis> {
    let tokens: Vec<&str> = line.split_whitespace().collect();
    if tokens.len() < 5 || !tokens[0].eq_ignore_ascii_case(".step") {
        return None;
    }
    let mut idx = 1;
    let mut scale = "lin";
    let t1_lower = tokens[idx].to_ascii_lowercase();
    if matches!(t1_lower.as_str(), "lin" | "oct" | "dec") {
        scale = match t1_lower.as_str() {
            "oct" => "oct",
            "dec" => "dec",
            _ => "lin",
        };
        idx += 1;
    }
    if idx >= tokens.len() {
        return None;
    }
    let (target_kind, target_name) = if tokens[idx].eq_ignore_ascii_case("param") {
        idx += 1;
        let name = tokens.get(idx)?.to_string();
        idx += 1;
        ("param".to_string(), name)
    } else if tokens[idx].eq_ignore_ascii_case("temp") {
        idx += 1;
        ("temp".to_string(), "temp".to_string())
    } else {
        let name = tokens[idx].to_string();
        idx += 1;
        ("source".to_string(), name)
    };

    if tokens.get(idx).is_some_and(|t| t.eq_ignore_ascii_case("list")) {
        let values: Vec<f64> = tokens[idx + 1..]
            .iter()
            .filter_map(|t| parse_spice_value(t))
            .collect();
        if values.is_empty() {
            return None;
        }
        return Some(StepAxis {
            target_kind,
            target_name,
            values,
        });
    }

    if tokens.len() < idx + 3 {
        return None;
    }
    let start = parse_spice_value(tokens[idx])?;
    let stop = parse_spice_value(tokens[idx + 1])?;
    let step_or_pts = parse_spice_value(tokens[idx + 2])?;
    let values = expand_sweep_values(scale, start, stop, step_or_pts)?;
    Some(StepAxis {
        target_kind,
        target_name,
        values,
    })
}

fn expand_sweep_values(scale: &str, start: f64, stop: f64, step: f64) -> Option<Vec<f64>> {
    if step <= 0.0 {
        return None;
    }
    let mut vals = Vec::new();
    match scale {
        "dec" | "oct" => {
            if start <= 0.0 || stop <= 0.0 || stop < start {
                return None;
            }
            let base = if scale == "oct" { 2.0_f64 } else { 10.0_f64 };
            let factor = base.powf(1.0 / step);
            let mut cur = start;
            for _ in 0..512 {
                vals.push(cur);
                cur *= factor;
                if cur > stop * (1.0 + 1e-9) {
                    break;
                }
            }
        }
        _ => {
            let dir = if stop >= start { 1.0 } else { -1.0 };
            let mut cur = start;
            for _ in 0..512 {
                vals.push(cur);
                cur += dir * step;
                if (dir > 0.0 && cur > stop + step * 1e-6) || (dir < 0.0 && cur < stop - step * 1e-6)
                {
                    break;
                }
            }
        }
    }
    if vals.is_empty() {
        None
    } else {
        Some(vals)
    }
}

/// Expands nested `.step` axes into ordered parameter assignment combinations (capped at 1024 runs).
pub fn expand_step_grid(axes: &[StepAxis]) -> Vec<StepAssignment> {
    if axes.is_empty() {
        return Vec::new();
    }
    let mut grid = vec![StepAssignment::default()];
    for axis in axes {
        let mut next = Vec::new();
        for existing in &grid {
            for &val in &axis.values {
                let mut cloned = existing.clone();
                cloned.pairs.push((axis.target_name.clone(), val));
                next.push(cloned);
                if next.len() >= 1024 {
                    return next;
                }
            }
        }
        grid = next;
    }
    grid
}

/// Evaluates `.param` assignments (plus optional `.step` overrides) using `thevenin::expr::EvalContext`
/// and substitutes `{expr}` tokens on passive/source element lines cleanly so both `thevenin`
/// and `ngspice` see exact evaluated values on stepped and parameterized LTspice decks.
pub fn resolve_deck_parameters(deck: &str, overrides: &HashMap<String, f64>) -> String {
    let mut ctx = thevenin::expr::EvalContext::default();
    let mut pending_exprs: Vec<(String, String)> = Vec::new();
    let mut ov_upper: HashMap<String, f64> = HashMap::new();
    for (k, &v) in overrides {
        let up = k.to_ascii_uppercase();
        ctx.params.insert(up.clone(), v);
        ov_upper.insert(up, v);
    }

    // Gather `.param` definitions
    for raw_line in deck.lines() {
        let trimmed = raw_line.trim();
        let lower = trimmed.to_ascii_lowercase();
        if lower.starts_with(".param ") || lower.starts_with(".csparam ") {
            for tok in split_param_assignments(trimmed) {
                if let Some((k, vraw)) = tok.split_once('=') {
                    let key = k.trim().to_ascii_uppercase();
                    if ov_upper.contains_key(&key) {
                        continue; // `.step` override takes precedence!
                    }
                    let expr = vraw.trim().trim_start_matches('{').trim_end_matches('}');
                    if let Some(num) = parse_spice_value(expr) {
                        ctx.params.insert(key, num);
                    } else {
                        pending_exprs.push((key, expr.to_string()));
                    }
                }
            }
        }
    }

    // Multi-pass resolution for dependent `.param` formulas
    for _ in 0..8 {
        let mut progress = false;
        let mut remaining = Vec::new();
        for (k, expr) in pending_exprs {
            if let Ok(val) = ctx.eval_str(&expr) {
                ctx.params.insert(k, val);
                progress = true;
            } else {
                remaining.push((k, expr));
            }
        }
        pending_exprs = remaining;
        if pending_exprs.is_empty() || !progress {
            break;
        }
    }

    if ctx.params.is_empty() {
        return deck.to_string();
    }

    let mut out = Vec::new();
    for raw_line in deck.lines() {
        let trimmed = raw_line.trim();
        let lower = trimmed.to_ascii_lowercase();
        if lower.starts_with(".param ") {
            let mut updated = Vec::new();
            for tok in split_param_assignments(trimmed) {
                if let Some((k, _)) = tok.split_once('=') {
                    let key = k.trim().to_ascii_uppercase();
                    if let Some(&v) = ov_upper.get(&key).or_else(|| ctx.params.get(&key)) {
                        updated.push(format!("{}={}", k.trim(), format_spice_si(v)));
                        continue;
                    }
                }
                updated.push(tok);
            }
            out.push(format!(".param {}", updated.join(" ")));
            continue;
        }
        if lower == ".end" {
            out.push(raw_line.to_string());
            continue;
        }
        // Substitute `{expr}` inside element lines (skip B behavioral lines & comments)
        let first = trimmed.chars().next().unwrap_or('*').to_ascii_uppercase();
        if !trimmed.starts_with('*') && !trimmed.starts_with('.') && first != 'B' && trimmed.contains('{') {
            out.push(substitute_brace_exprs(trimmed, &ctx));
            continue;
        }
        out.push(raw_line.to_string());
    }
    out.join("\n")
}

fn split_param_assignments(line: &str) -> Vec<String> {
    let rest = line
        .split_once(char::is_whitespace)
        .map(|x| x.1)
        .unwrap_or("")
        .trim();
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut depth = 0usize;
    for ch in rest.chars() {
        match ch {
            '{' | '(' => {
                depth += 1;
                cur.push(ch);
            }
            '}' | ')' => {
                depth = depth.saturating_sub(1);
                cur.push(ch);
            }
            c if c.is_whitespace() && depth == 0 => {
                if !cur.is_empty() {
                    out.push(std::mem::take(&mut cur));
                }
            }
            c => cur.push(c),
        }
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

fn substitute_brace_exprs(line: &str, ctx: &thevenin::expr::EvalContext) -> String {
    let mut out = String::with_capacity(line.len());
    let chars: Vec<char> = line.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        if chars[i] == '{' {
            if let Some(rel_end) = chars[i + 1..].iter().position(|&c| c == '}') {
                let inner: String = chars[i + 1..i + 1 + rel_end].iter().collect();
                if let Ok(val) = ctx.eval_str(inner.trim()) {
                    out.push_str(&format_spice_si(val));
                    i += rel_end + 2;
                    continue;
                }
            }
        }
        out.push(chars[i]);
        i += 1;
    }
    out
}

/// Applies one `StepAssignment` onto a normalized SPICE netlist by updating/injecting `.param`,
/// `.temp`, or matching voltage/current source DC value, then resolving `{expr}` parameters.
pub fn apply_step_assignment(deck: &str, axes: &[StepAxis], step: &StepAssignment) -> String {
    let mut param_overrides: HashMap<String, f64> = HashMap::new();
    let mut temp_override: Option<f64> = None;
    let mut source_overrides: HashMap<String, f64> = HashMap::new();

    for (axis, (_, val)) in axes.iter().zip(step.pairs.iter()) {
        match axis.target_kind.as_str() {
            "temp" => temp_override = Some(*val),
            "source" => {
                source_overrides.insert(axis.target_name.to_ascii_lowercase(), *val);
            }
            _ => {
                param_overrides.insert(axis.target_name.to_ascii_uppercase(), *val);
            }
        }
    }

    let mut lines: Vec<String> = Vec::new();
    for line in deck.lines() {
        let trimmed = line.trim();
        let lower = trimmed.to_ascii_lowercase();
        if lower == ".end" {
            continue;
        }
        if lower.starts_with(".temp ") && temp_override.is_some() {
            continue;
        }
        if let Some(first_tok) = trimmed.split_whitespace().next() {
            let key = first_tok.to_ascii_lowercase();
            if let Some(&src_val) = source_overrides.get(&key) {
                let parts: Vec<&str> = trimmed.split_whitespace().collect();
                if parts.len() >= 3 {
                    lines.push(format!(
                        "{} {} {} {}",
                        parts[0],
                        parts[1],
                        parts[2],
                        format_spice_si(src_val)
                    ));
                    continue;
                }
            }
        }
        lines.push(line.to_string());
    }

    if let Some(t) = temp_override {
        lines.push(format!(".temp {t}"));
    }
    lines.push(".end".to_string());
    let joined = lines.join("\n");
    resolve_deck_parameters(&joined, &param_overrides)
}
