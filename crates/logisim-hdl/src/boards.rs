//! FPGA board definitions, nextpnr routing arguments, and constraint generation.

use std::collections::HashSet;
use std::fs;
use std::path::Path;

use anyhow::{bail, Context, Result};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

pub(crate) const ROUTE_SEED: u32 = 1;

/// Target FPGA board toolchain configuration.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Board {
    pub synth: &'static str,
    pub router: &'static str,
    pub packer: &'static str,
    pub frequency: u32,
    pub extension: &'static str,
    profile: Profile,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct PinSpec {
    port: String,
    direction: String,
    pin: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Profile {
    schema_version: u32,
    board: String,
    pins: Vec<PinSpec>,
}

impl Board {
    pub fn id(&self) -> &str {
        &self.profile.board
    }

    /// Validated logical port, direction and package pin in profile order.
    pub fn assignments(&self) -> impl Iterator<Item = (&str, &str, &str)> {
        self.profile
            .pins
            .iter()
            .map(|p| (p.port.as_str(), p.direction.as_str(), p.pin.as_str()))
    }

    /// Accept a bundled ID or a JSON copy with renamed ports and optional LEDs omitted.
    pub fn lookup(board: &str) -> Result<Self> {
        let custom = if board.ends_with(".json") {
            let data = fs::read(board).with_context(|| format!("cannot read profile {board}"))?;
            Some(
                serde_json::from_slice::<Profile>(&data)
                    .with_context(|| format!("invalid board profile {board}"))?,
            )
        } else {
            None
        };
        let id = custom.as_ref().map_or(board, |p| p.board.as_str());
        let (bundled, synth, router, packer, frequency, extension) = match id {
            "icestick-hx1k" => (
                include_str!("../../../boards/icestick-hx1k.json"),
                "synth_ice40",
                "nextpnr-ice40",
                "icepack",
                12,
                "bin",
            ),
            "ulx3s-85f" => (
                include_str!("../../../boards/ulx3s-85f.json"),
                "synth_ecp5",
                "nextpnr-ecp5",
                "ecppack",
                25,
                "bit",
            ),
            other => bail!("unsupported FPGA board '{other}'"),
        };
        let base: Profile = serde_json::from_str(bundled)?;
        if base.board != id || base.schema_version != 1 {
            bail!("invalid bundled profile for {id}");
        }
        let profile = if let Some(profile) = custom {
            if profile.schema_version != 1 {
                bail!(
                    "unsupported board profile version {}",
                    profile.schema_version
                );
            }
            for pin in &profile.pins {
                if !base
                    .pins
                    .iter()
                    .any(|p| p.pin == pin.pin && p.direction == pin.direction)
                {
                    bail!(
                        "{} is not an allowed {} pin on {}",
                        pin.pin,
                        pin.direction,
                        base.board
                    );
                }
            }
            profile
        } else {
            base
        };
        let pins = &profile.pins;
        let mut used = HashSet::new();
        let mut names = HashSet::new();
        for pin in pins {
            crate::synthesis::validate_identifier(&pin.port)?;
            if !names.insert(&pin.port) || !used.insert(&pin.pin) {
                bail!("duplicate port or pin for {} on {}", pin.port, pin.pin);
            }
        }
        if pins.len() < 2 || pins.iter().filter(|p| p.direction == "input").count() != 1 {
            bail!("profile requires one clock input and at least one LED output");
        }
        Ok(Self {
            synth,
            router,
            packer,
            frequency,
            extension,
            profile,
        })
    }

    /// Snapshot the validated mapping used by this run, even if its source changed.
    pub(crate) fn write_profile(&self, path: &Path) -> Result<()> {
        fs::write(path, serde_json::to_vec_pretty(&self.profile)?)
            .with_context(|| format!("writing board profile '{}'", path.display()))
    }

    /// Returns `nextpnr` CLI arguments targeting this board at `freq` MHz.
    pub fn route_args(&self, freq: u32) -> Vec<String> {
        let mut args = match self.synth {
            "synth_ice40" => vec![
                "--hx1k".to_string(),
                "--package".to_string(),
                "tq144".to_string(),
                "--pcf".to_string(),
                "constraints.pcf".to_string(),
                "--asc".to_string(),
                "routed.config".to_string(),
            ],
            "synth_ecp5" => vec![
                "--85k".to_string(),
                "--package".to_string(),
                "CABGA381".to_string(),
                "--speed".to_string(),
                "6".to_string(),
                "--lpf".to_string(),
                "constraints.lpf".to_string(),
                "--textcfg".to_string(),
                "routed.config".to_string(),
            ],
            other => panic!("unsupported board synth tool '{other}'"),
        };

        args.extend([
            "--json".to_string(),
            "design.json".to_string(),
            "--freq".to_string(),
            freq.to_string(),
            "--seed".to_string(),
            ROUTE_SEED.to_string(),
            "--report".to_string(),
            "timing.json".to_string(),
            "--detailed-timing-report".to_string(),
        ]);
        args
    }

    /// Validates `out/design.json` ports for `top` and writes matching board constraints.
    pub fn write_constraints(&self, out: &Path, top: &str) -> Result<()> {
        let design_path = out.join("design.json");
        let raw = fs::read_to_string(&design_path)
            .with_context(|| format!("failed to read {}", design_path.display()))?;
        let json: Value = serde_json::from_str(&raw)
            .with_context(|| format!("failed to parse {}", design_path.display()))?;

        let ports = extract_top_ports(&json, top)?;
        validate_ports(ports, top, &self.profile.pins)?;

        let (filename, content) = match self.synth {
            "synth_ice40" => ("constraints.pcf", format_pcf(ports, &self.profile.pins)),
            "synth_ecp5" => ("constraints.lpf", format_lpf(ports, &self.profile.pins)),
            other => bail!("unsupported board synth tool '{other}'"),
        };

        let constraint_path = out.join(filename);
        fs::write(&constraint_path, content)
            .with_context(|| format!("failed to write {}", constraint_path.display()))?;
        Ok(())
    }
}

fn extract_top_ports<'a>(json: &'a Value, top: &str) -> Result<&'a Map<String, Value>> {
    let modules = json
        .get("modules")
        .and_then(Value::as_object)
        .context("design.json missing 'modules' object")?;
    let module = modules
        .get(top)
        .and_then(Value::as_object)
        .with_context(|| format!("top module '{top}' not found in design.json"))?;
    module
        .get("ports")
        .and_then(Value::as_object)
        .with_context(|| format!("module '{top}' missing 'ports' object"))
}

fn validate_ports(ports: &Map<String, Value>, top: &str, pins: &[PinSpec]) -> Result<()> {
    let mut has_input = false;
    let mut has_output = false;
    for (name, spec_val) in ports {
        let Some(pin) = pins.iter().find(|p| &p.port == name) else {
            bail!("unknown port '{name}' in module '{top}' for selected board profile");
        };
        let port_obj = spec_val
            .as_object()
            .with_context(|| format!("port '{name}' in module '{top}' must be a JSON object"))?;
        let direction = port_obj
            .get("direction")
            .and_then(Value::as_str)
            .with_context(|| format!("port '{name}' in module '{top}' missing 'direction'"))?;
        if direction != pin.direction {
            bail!(
                "port '{name}' in module '{top}' must have direction '{}', found '{direction}'",
                pin.direction
            );
        }
        has_input |= direction == "input";
        has_output |= direction == "output";
        let bits = port_obj
            .get("bits")
            .and_then(Value::as_array)
            .with_context(|| format!("port '{name}' in module '{top}' missing 'bits' array"))?;
        if bits.len() != 1 {
            bail!(
                "port '{name}' in module '{top}' must be a scalar (1-bit), found {} bits",
                bits.len()
            );
        }
    }
    if !has_input || !has_output {
        bail!("module '{top}' requires a clock input and at least one LED output");
    }
    Ok(())
}

fn format_pcf(ports: &Map<String, Value>, pins: &[PinSpec]) -> String {
    let mut lines = Vec::new();
    for pin in pins {
        if ports.contains_key(&pin.port) {
            lines.push(format!("set_io {} {}", pin.port, pin.pin));
        }
    }
    join_lines(lines)
}

fn format_lpf(ports: &Map<String, Value>, pins: &[PinSpec]) -> String {
    let mut lines = Vec::new();
    for pin in pins {
        if ports.contains_key(&pin.port) {
            lines.push(format!(
                "LOCATE COMP \"{}\" SITE \"{}\";",
                pin.port, pin.pin
            ));
            lines.push(format!("IOBUF PORT \"{}\" IO_TYPE=LVCMOS33;", pin.port));
        }
    }
    join_lines(lines)
}

fn join_lines(lines: Vec<String>) -> String {
    if lines.is_empty() {
        String::new()
    } else {
        let mut out = lines.join("\n");
        out.push('\n');
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use tempfile::TempDir;

    fn write_design(dir: &Path, top: &str, ports: Value) {
        let mut modules = Map::new();
        modules.insert(top.to_string(), json!({ "ports": ports }));
        let doc = json!({ "modules": modules });
        fs::write(
            dir.join("design.json"),
            serde_json::to_string_pretty(&doc).expect("serialize design.json"),
        )
        .expect("write design.json");
    }

    #[test]
    fn profile_renames_clock_and_led_and_preserves_sites() -> Result<()> {
        let dir = TempDir::new()?;
        let profile = dir.path().join("custom.json");
        let path = profile.to_str().unwrap();
        let mut custom = json!({
            "schema_version": 1, "board": "icestick-hx1k",
            "pins": [
                {"port":"clk","direction":"input","pin":"21"},
                {"port":"heartbeat","direction":"output","pin":"96"}
            ]
        });
        fs::write(path, custom.to_string())?;
        let board = Board::lookup(path)?;
        fs::write(path, "{}")?;
        let snapshot = dir.path().join("snapshot.json");
        board.write_profile(&snapshot)?;
        assert_eq!(
            serde_json::from_slice::<Value>(&fs::read(&snapshot)?)?,
            custom
        );
        assert_eq!(board.frequency, 12);
        write_design(
            dir.path(),
            "top",
            json!({
                "clk":{"direction":"input","bits":[2]},
                "heartbeat":{"direction":"output","bits":[3]}
            }),
        );
        board.write_constraints(dir.path(), "top")?;
        assert_eq!(
            fs::read_to_string(dir.path().join("constraints.pcf"))?,
            "set_io clk 21\nset_io heartbeat 96\n"
        );

        for (field, value) in [
            ("pin", "G2"),
            ("pin", "21"),
            ("direction", "input"),
            ("port", "clk"),
            ("port", "bad\nname"),
            ("port", "-foo"),
        ] {
            let mut bad = custom.clone();
            bad["pins"][1][field] = json!(value);
            fs::write(path, bad.to_string())?;
            assert!(Board::lookup(path).is_err(), "{bad}");
        }
        for (field, value) in [
            ("board", json!("unknown")),
            ("schema_version", json!(2)),
            ("command", json!("tool")),
            ("pins", json!([])),
            ("pins", json!([custom["pins"][1]])),
        ] {
            let mut bad = custom.clone();
            bad[field] = value;
            fs::write(path, bad.to_string())?;
            assert!(Board::lookup(path).is_err(), "{bad}");
        }
        custom["pins"].as_array_mut().unwrap().push(json!({
            "port":"status","direction":"output","pin":"96"
        }));
        fs::write(path, custom.to_string())?;
        assert!(Board::lookup(path).is_err());
        Ok(())
    }

    #[test]
    fn lookup_known_and_unknown_boards() {
        let ice = Board::lookup("icestick-hx1k").expect("icestick-hx1k");
        assert_eq!(ice.synth, "synth_ice40");
        assert_eq!(ice.router, "nextpnr-ice40");
        assert_eq!(ice.packer, "icepack");
        assert_eq!(ice.frequency, 12);
        assert_eq!(ice.extension, "bin");

        let ulx = Board::lookup("ulx3s-85f").expect("ulx3s-85f");
        assert_eq!(ulx.synth, "synth_ecp5");
        assert_eq!(ulx.router, "nextpnr-ecp5");
        assert_eq!(ulx.packer, "ecppack");
        assert_eq!(ulx.frequency, 25);
        assert_eq!(ulx.extension, "bit");

        assert!(Board::lookup("").is_err());
        assert!(Board::lookup("icebreaker").is_err());
        assert!(Board::lookup("ulx3s").is_err());
    }

    #[test]
    fn route_args_match_board_toolchains() {
        let ice = Board::lookup("icestick-hx1k").expect("icestick");
        assert_eq!(
            ice.route_args(ice.frequency),
            vec![
                "--hx1k",
                "--package",
                "tq144",
                "--pcf",
                "constraints.pcf",
                "--asc",
                "routed.config",
                "--json",
                "design.json",
                "--freq",
                "12",
                "--seed",
                "1",
                "--report",
                "timing.json",
                "--detailed-timing-report",
            ]
        );

        let ulx = Board::lookup("ulx3s-85f").expect("ulx3s");
        assert_eq!(
            ulx.route_args(50),
            vec![
                "--85k",
                "--package",
                "CABGA381",
                "--speed",
                "6",
                "--lpf",
                "constraints.lpf",
                "--textcfg",
                "routed.config",
                "--json",
                "design.json",
                "--freq",
                "50",
                "--seed",
                "1",
                "--report",
                "timing.json",
                "--detailed-timing-report",
            ]
        );
    }

    #[test]
    fn write_constraints_emits_full_pcf_for_icestick() {
        let dir = TempDir::new().expect("temp dir");
        write_design(
            dir.path(),
            "top",
            json!({
                "clki": { "direction": "input", "bits": [2] },
                "led1": { "direction": "output", "bits": [3] },
                "led2": { "direction": "output", "bits": [4] },
                "led3": { "direction": "output", "bits": [5] },
                "led4": { "direction": "output", "bits": [6] },
                "led5": { "direction": "output", "bits": [7] }
            }),
        );

        let ice = Board::lookup("icestick-hx1k").expect("icestick");
        ice.write_constraints(dir.path(), "top").expect("write pcf");

        let pcf = fs::read_to_string(dir.path().join("constraints.pcf")).expect("read pcf");
        assert_eq!(
            pcf,
            "set_io clki 21\nset_io led1 99\nset_io led2 98\nset_io led3 97\nset_io led4 96\nset_io led5 95\n"
        );
    }

    #[test]
    fn write_constraints_emits_full_lpf_for_ulx3s() {
        let dir = TempDir::new().expect("temp dir");
        write_design(
            dir.path(),
            "top",
            json!({
                "clki": { "direction": "input", "bits": [2] },
                "led1": { "direction": "output", "bits": [3] },
                "led2": { "direction": "output", "bits": [4] },
                "led3": { "direction": "output", "bits": [5] },
                "led4": { "direction": "output", "bits": [6] },
                "led5": { "direction": "output", "bits": [7] }
            }),
        );

        let ulx = Board::lookup("ulx3s-85f").expect("ulx3s");
        ulx.write_constraints(dir.path(), "top").expect("write lpf");

        let lpf = fs::read_to_string(dir.path().join("constraints.lpf")).expect("read lpf");
        assert_eq!(
            lpf,
            concat!(
                "LOCATE COMP \"clki\" SITE \"G2\";\n",
                "IOBUF PORT \"clki\" IO_TYPE=LVCMOS33;\n",
                "LOCATE COMP \"led1\" SITE \"B2\";\n",
                "IOBUF PORT \"led1\" IO_TYPE=LVCMOS33;\n",
                "LOCATE COMP \"led2\" SITE \"C2\";\n",
                "IOBUF PORT \"led2\" IO_TYPE=LVCMOS33;\n",
                "LOCATE COMP \"led3\" SITE \"C1\";\n",
                "IOBUF PORT \"led3\" IO_TYPE=LVCMOS33;\n",
                "LOCATE COMP \"led4\" SITE \"D2\";\n",
                "IOBUF PORT \"led4\" IO_TYPE=LVCMOS33;\n",
                "LOCATE COMP \"led5\" SITE \"D1\";\n",
                "IOBUF PORT \"led5\" IO_TYPE=LVCMOS33;\n",
            )
        );
    }

    #[test]
    fn write_constraints_permits_port_subset() {
        let dir = TempDir::new().expect("temp dir");
        write_design(
            dir.path(),
            "blink",
            json!({
                "clki": { "direction": "input", "bits": [2] },
                "led1": { "direction": "output", "bits": [3] },
                "led4": { "direction": "output", "bits": [4] }
            }),
        );

        let ice = Board::lookup("icestick-hx1k").expect("icestick");
        ice.write_constraints(dir.path(), "blink")
            .expect("write pcf subset");
        let pcf = fs::read_to_string(dir.path().join("constraints.pcf")).expect("read pcf");
        assert_eq!(pcf, "set_io clki 21\nset_io led1 99\nset_io led4 96\n");
    }

    #[test]
    fn both_boards_require_clock_and_at_least_one_led() -> Result<()> {
        for board in ["icestick-hx1k", "ulx3s-85f"] {
            let board = Board::lookup(board)?;
            let dir = TempDir::new()?;
            let clock = json!({"direction": "input", "bits": [2]});
            let led = json!({"direction": "output", "bits": [3]});
            for ports in [json!({}), json!({"clki": clock}), json!({"led5": led})] {
                write_design(dir.path(), "top", ports);
                assert!(board.write_constraints(dir.path(), "top").is_err());
                assert!(!dir.path().join("constraints.pcf").exists());
                assert!(!dir.path().join("constraints.lpf").exists());
            }
            write_design(dir.path(), "top", json!({"clki": clock, "led5": led}));
            board.write_constraints(dir.path(), "top")?;
        }
        Ok(())
    }

    #[test]
    fn write_constraints_rejects_invalid_ports_and_missing_metadata() {
        let ice = Board::lookup("icestick-hx1k").expect("icestick");

        let dir = TempDir::new().expect("temp dir");
        assert!(ice.write_constraints(dir.path(), "top").is_err());

        write_design(
            dir.path(),
            "top",
            json!({
                "clki": { "direction": "input", "bits": [2] },
                "led6": { "direction": "output", "bits": [3] }
            }),
        );
        assert!(ice.write_constraints(dir.path(), "top").is_err());

        write_design(
            dir.path(),
            "top",
            json!({
                "clki": { "direction": "output", "bits": [2] }
            }),
        );
        assert!(ice.write_constraints(dir.path(), "top").is_err());

        write_design(
            dir.path(),
            "top",
            json!({
                "led1": { "direction": "input", "bits": [2] }
            }),
        );
        assert!(ice.write_constraints(dir.path(), "top").is_err());

        write_design(
            dir.path(),
            "top",
            json!({
                "led1": { "direction": "output", "bits": [2, 3] }
            }),
        );
        assert!(ice.write_constraints(dir.path(), "top").is_err());

        write_design(
            dir.path(),
            "top",
            json!({
                "clki": { "direction": "input", "bits": [] }
            }),
        );
        assert!(ice.write_constraints(dir.path(), "top").is_err());

        assert!(ice.write_constraints(dir.path(), "other_top").is_err());
    }
}
