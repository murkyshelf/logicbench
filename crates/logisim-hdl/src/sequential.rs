//! Edge-triggered sequential cells, using the port order in logisim-std's memory factories.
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
    width: u8,
    rising: bool,
}

fn cell(c: &ComponentInstance, w: &CircuitWires) -> Result<Cell, String> {
    let rising = match c.attrs.get_str(StandardAttrs::TRIGGER, "rising") {
        "rising" => true,
        "falling" => false,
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
    if dff && control(5).is_some() {
        return Err("asynchronous D flip-flop preset is unsupported".into());
    }
    Ok(Cell {
        d: net(d),
        clk: net(clk),
        q: net(q),
        qbar: dff.then(|| net(3)),
        clear: control(clear),
        enable: if dff { None } else { control(4) },
        width: ports[q].width.width(),
        rising,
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
        width,
        rising,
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
        let edge = if rising {
            "rising_edge"
        } else {
            "falling_edge"
        };
        let sensitivity = clear.as_ref().map_or(String::new(), |r| format!(", {r}"));
        writeln!(out, "  process ({clk}{sensitivity})").unwrap();
        writeln!(out, "    variable {state} : {ty} := {zero};\n  begin").unwrap();
        if let Some(r) = clear {
            writeln!(out, "    if {r} = '1' then\n      {state} := {zero};").unwrap();
            writeln!(out, "    elsif {edge}({clk}) then").unwrap();
        } else {
            writeln!(out, "    if {edge}({clk}) then").unwrap();
        }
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
        let edge = if rising { "posedge" } else { "negedge" };
        let sensitivity = clear
            .as_ref()
            .map_or(String::new(), |r| format!(" or posedge {r}"));
        writeln!(out, "  reg {range}{state} = 0;").unwrap();
        writeln!(out, "  always @({edge} {clk}{sensitivity}) begin").unwrap();
        if let Some(r) = clear {
            writeln!(out, "    if ({r}) {state} <= 0; else").unwrap();
        }
        if let Some(en) = enable {
            writeln!(out, "    if ({en}) {state} <= {d};").unwrap();
        } else {
            writeln!(out, "    {state} <= {d};").unwrap();
        }
        writeln!(out, "  end\n  assign {q} = {state};").unwrap();
        if let Some(nq) = qbar {
            writeln!(out, "  assign {nq} = ~{state};").unwrap();
        }
    }
}
