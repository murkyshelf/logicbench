//! Bind child pins in the same order and orientation as the simulator.
use logisim_core::{CircuitWires, ComponentInstance, PortKind, ProjectFile};
use logisim_data::{Direction, StandardAttrs};
use std::collections::HashSet;

pub(crate) fn validate(
    file: &ProjectFile,
    comp: &ComponentInstance,
    wires: &CircuitWires,
) -> Result<(), String> {
    let name = comp
        .factory
        .subcircuit_name(&comp.attrs)
        .ok_or("Missing subcircuit name")?;
    let child = file
        .circuits
        .get(&name)
        .ok_or_else(|| format!("Missing circuit '{name}'"))?;
    let facing = comp
        .attrs
        .get_direction(StandardAttrs::FACING, Direction::East);
    let pins = child.subcircuit_ports(facing);
    let ports = comp.ports();
    if pins.is_empty() || pins.len() != child.pins().len() || pins.len() != ports.len() {
        return Err(format!("Missing or stale ports for '{name}'"));
    }
    let mut seen = HashSet::new();
    for ((offset, id, input, width, label), port) in pins.into_iter().zip(ports) {
        let direction = if input {
            PortKind::Input
        } else {
            PortKind::Output
        };
        if !seen.insert(id)
            || label.is_empty()
            || port.tooltip != label
            || port.location != offset.translate(comp.location.x, comp.location.y)
            || port.kind != direction
            || port.width != width
        {
            return Err(format!("Invalid or stale binding for {name}.{label}"));
        }
        let bus = wires
            .connectivity
            .point_to_bundle
            .get(&port.location)
            .and_then(|&index| wires.buses.get(index))
            .ok_or_else(|| format!("Missing net for {name}.{label}"))?;
        if !bus.valid || bus.width == 0 || bus.width != width.width() {
            return Err(format!("Invalid net width for {name}.{label}"));
        }
    }
    Ok(())
}

pub(crate) fn emit(
    file: &ProjectFile,
    comp: &ComponentInstance,
    wires: &CircuitWires,
    vhdl: bool,
    out: &mut String,
) {
    // DRC checked the complete interface before emission. Never substitute a constant.
    let name = comp
        .factory
        .subcircuit_name(&comp.attrs)
        .expect("validated subcircuit");
    let facing = comp
        .attrs
        .get_direction(StandardAttrs::FACING, Direction::East);
    let pins = file.circuits[&name].subcircuit_ports(facing);
    let mappings = pins
        .into_iter()
        .map(|(offset, _, _, _, label)| {
            let point = offset.translate(comp.location.x, comp.location.y);
            let net = wires.connectivity.point_to_bundle[&point];
            if vhdl {
                format!("{label} => s_logisimNet{net}")
            } else {
                format!(".{label}(s_logisimNet{net})")
            }
        })
        .collect::<Vec<_>>()
        .join(", ");
    // The s_logisimNet prefix is reserved by DRC, so user names cannot collide.
    let instance = format!("s_logisimNetInstance{}", comp.id.0);
    if vhdl {
        out.push_str(&format!(
            "  {instance} : entity work.{name} port map ({mappings});\n"
        ));
    } else {
        out.push_str(&format!("  {name} {instance} ({mappings});\n"));
    }
}
