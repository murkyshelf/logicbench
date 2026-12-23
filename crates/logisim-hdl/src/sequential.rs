//! D flip-flops and registers (edge or level triggered), using the port order in logisim-std's memory factories.
use logisim_core::{CircuitWires, ComponentInstance};
use logisim_data::StandardAttrs;
use std::fmt::Write;

struct Cell {
    d: String,
    clk: String,
    q: String,
    qbar: Option<String>,
    clear: Option<String>,
    enable: Option<String>,
    preset: Option<String>,
    width: u8,
    /// `high`/`low` triggers make the cell a transparent latch.
    level: bool,
    /// Rising edge or high level; otherwise falling edge or low level.
    active_high: bool,
}

fn cell(c: &ComponentInstance, w: &CircuitWires) -> Result<Cell, String> {
    let (level, active_high) = match c.attrs.get_str(StandardAttrs::TRIGGER, "rising") {
        "rising" => (false, true),
        "falling" => (false, false),
        "high" => (true, true),
        "low" => (true, false),
        other => return Err(format!("unsupported sequential trigger '{other}'")),
    };
    let ports = c.ports();
    let (d, clk, q, clear) = match c.factory.name() {
        "D Flip-Flop" if ports.len() == 6 => (0, 1, 2, 4),
        "Register" if ports.len() == 5 => (1, 2, 0, 3),
        _ => return Err("unsupported sequential port layout".into()),
    };
    let mut nets = Vec::new();
    for (idx, port) in ports.iter().enumerate() {
        let Some(&bundle) = w.connectivity.point_to_bundle.get(&port.location) else {
            return Err(format!("missing net at {}", port.location));
        };
        let bus = &w.connectivity.bundles[bundle];
        if !bus.valid || bus.width == 0 || bus.width != port.width.width() {
            return Err(format!("invalid width at {}", port.location));
        }
        // Only an isolated control may use the simulator's open-pin default.
        // The shared DRC also checks every bit of connected nets for multiple drivers.
        let open = bus.connections.len() == 1
            && bus.locations.len() == 1
            && bus
                .thread_ids
                .iter()
                .all(|&id| w.connectivity.threads[id].steps.len() == 1);
        if open && (idx == d || idx == clk) {
            return Err(format!("unconnected data or clock at {}", port.location));
        }
        nets.push((format!("s_logisimNet{bundle}"), open));
    }
    let net = |i: usize| nets[i].0.clone();
    let control = |i: usize| (!nets[i].1).then(|| net(i));
    let dff = q == 2;
    Ok(Cell {
        d: net(d),
        clk: net(clk),
        q: net(q),
        qbar: dff.then(|| net(3)),
        clear: control(clear),
        enable: if dff { None } else { control(4) },
        preset: if dff { control(5) } else { None },
        width: ports[q].width.width(),
        level,
        active_high,
    })
}

pub(crate) fn validate(c: &ComponentInstance, w: &CircuitWires) -> Result<(), String> {
    cell(c, w).map(|_| ())
}

pub(crate) fn emit(c: &ComponentInstance, w: &CircuitWires, vhdl: bool, out: &mut String) {
    let Cell {
        d,
        clk,
        q,
        qbar,
        clear,
        enable,
        preset,
        width,
        level,
        active_high,
    } = cell(c, w).expect("sequential cell passed DRC");
    let state = format!("{q}_state");
    if vhdl {
        let (ty, zero) = if width == 1 {
            ("std_logic".into(), "'0'")
        } else {
            (
                format!("std_logic_vector({} downto 0)", width - 1),
                "(others => '0')",
            )
        };
        // A latch must also wake on its data and enable inputs.
        let mut sensitivity = vec![clk.as_str()];
        if level {
            sensitivity.push(&d);
            sensitivity.extend(enable.as_deref());
        }
        sensitivity.extend(clear.as_deref());
        sensitivity.extend(preset.as_deref());
        let trigger = match (level, active_high) {
            (false, true) => format!("rising_edge({clk})"),
            (false, false) => format!("falling_edge({clk})"),
            (true, true) => format!("{clk} = '1'"),
            (true, false) => format!("{clk} = '0'"),
        };
        writeln!(out, "  process ({})", sensitivity.join(", ")).unwrap();
        writeln!(out, "    variable {state} : {ty} := {zero};\n  begin").unwrap();
        // Clear wins over preset, as in the simulator. Only D flip-flops
        // (one bit wide) have a preset.
        let mut branch = "if";
        for (control, value) in [(&clear, zero), (&preset, "'1'")] {
            if let Some(control) = control {
                writeln!(
                    out,
                    "    {branch} {control} = '1' then\n      {state} := {value};"
                )
                .unwrap();
                branch = "elsif";
            }
        }
        writeln!(out, "    {branch} {trigger} then").unwrap();
        if let Some(en) = enable {
            writeln!(out, "      if {en} = '1' then {state} := {d}; end if;").unwrap();
        } else {
            writeln!(out, "      {state} := {d};").unwrap();
        }
        writeln!(out, "    end if;\n    {q} <= {state};").unwrap();
        if let Some(nq) = qbar {
            writeln!(out, "    {nq} <= not {state};").unwrap();
        }
        out.push_str("  end process;\n");
    } else {
        let range = if width == 1 {
            String::new()
        } else {
            format!("[{}:0] ", width - 1)
        };
        if level {
            // Yosys cannot map an initialized latch, so only simulators set one.
            writeln!(out, "  reg {range}{state};\n`ifndef SYNTHESIS").unwrap();
            writeln!(out, "  initial {state} = 0;\n`endif").unwrap();
        } else {
            writeln!(out, "  reg {range}{state} = 0;").unwrap();
        }
        // Releasing clear while preset is still high must set the cell. An edge
        // sensitive block only sees that if the set signal is gated by clear.
        let set = match (&preset, &clear) {
            (Some(p), Some(r)) if !level => {
                let set = format!("{q}_set");
                writeln!(out, "  wire {set} = {p} & ~{r};").unwrap();
                Some(set)
            }
            _ => preset,
        };
        if level {
            out.push_str("  always @* begin\n");
        } else {
            let edge = if active_high { "posedge" } else { "negedge" };
            let asynchronous: String = [&clear, &set]
                .into_iter()
                .flatten()
                .map(|signal| format!(" or posedge {signal}"))
                .collect();
            writeln!(out, "  always @({edge} {clk}{asynchronous}) begin").unwrap();
        }
        let assign = if level { "=" } else { "<=" };
        out.push_str("    ");
        for (control, value) in [(&clear, "0"), (&set, "1")] {
            if let Some(control) = control {
                write!(out, "if ({control}) {state} {assign} {value};\n    else ").unwrap();
            }
        }
        let mut conditions = Vec::new();
        if level {
            conditions.push(if active_high { clk } else { format!("!{clk}") });
        }
        conditions.extend(enable);
        if !conditions.is_empty() {
            write!(out, "if ({}) ", conditions.join(" && ")).unwrap();
        }
        writeln!(out, "{state} {assign} {d};").unwrap();
        writeln!(out, "  end\n  assign {q} = {state};").unwrap();
        if let Some(nq) = qbar {
            writeln!(out, "  assign {nq} = ~{state};").unwrap();
        }
    }
}
