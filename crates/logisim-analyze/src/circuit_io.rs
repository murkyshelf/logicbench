use crate::model::{
    AnalyzerModel, Entry, Expression, TruthTable, Var, VariableList, MAX_INPUTS,
};
use logisim_core::circuit::assign_pin_labels;
use logisim_core::component::ComponentSpecialKind;
use logisim_core::project::Project;
use logisim_core::state::{CircuitState, StateId};
use logisim_core::wire::Wire;
use logisim_core::{Circuit, FactoryRegistry};
use logisim_data::{AttributeValue, BitWidth, Direction, Location, StandardAttrs, Value};
use std::collections::HashMap;
use std::sync::Arc;
use thiserror::Error;

#[derive(Debug, Error)]
#[error("combinational analysis error: {0}")]
pub struct AnalyzeError(pub String);

/// Analyzes a circuit by brute-force simulating all `2^N` input combinations
/// (supports single- and multi-bit pins up to `MAX_INPUTS` total input bits).
pub fn analyze_circuit(project: &Project, circuit_name: &str) -> Result<AnalyzerModel, AnalyzeError> {
    let circ = project
        .file
        .circuits
        .get(circuit_name)
        .ok_or_else(|| AnalyzeError(format!("Circuit '{circuit_name}' not found")))?;

    let pin_labels = assign_pin_labels(circ);
    let mut in_pins = Vec::new();
    let mut out_pins = Vec::new();
    let mut in_vars = VariableList::default();
    let mut out_vars = VariableList::default();

    for pin in circ.pins() {
        let label = pin_labels[&pin.id].clone();
        let w = pin.attrs.get_width(StandardAttrs::WIDTH, BitWidth::ONE).width();
        if pin.attrs.get_str("type", "input") == "input" {
            in_vars.push(Var::new(label, w)).map_err(AnalyzeError)?;
            in_pins.push((pin.id, pin.location, w));
        } else {
            out_vars.push(Var::new(label, w)).map_err(AnalyzeError)?;
            out_pins.push((pin.id, pin.location, w));
        }
    }

    let total_in_bits = in_vars.total_bits();
    if total_in_bits > MAX_INPUTS {
        return Err(AnalyzeError(format!(
            "Too many input bits ({total_in_bits} > {MAX_INPUTS})"
        )));
    }

    let mut model = AnalyzerModel::new();
    model.reset_variables(in_vars, out_vars);
    let row_count = 1usize << total_in_bits;

    for row in 0..row_count {
        let mut circuits_clone = project.file.circuits.clone();
        let mut sim_state = CircuitState::new_root(
            &circuits_clone,
            circuit_name,
            project.file.options.clone(),
        );
        let mut prop = logisim_core::Propagator::new(&project.file.options);

        let mut bit_off = 0usize;
        for &(id, loc, w) in &in_pins {
            let mut val = 0u64;
            for b in (0..w as usize).rev() {
                if TruthTable::is_input_set(row, bit_off, total_in_bits) {
                    val |= 1u64 << b;
                }
                bit_off += 1;
            }
            sim_state.set_pin_value(StateId(0), id, Value::create_known_u8(w, val), loc);
        }

        let osc = prop.propagate(&mut circuits_clone, &mut sim_state);
        let mut out_col = 0usize;
        for &(_, loc, w) in &out_pins {
            let val = sim_state.value_at(StateId(0), loc);
            for b in (0..w as usize).rev() {
                let entry = if osc {
                    Entry::OscillateError
                } else {
                    let bit = val.get(b);
                    if bit == Value::TRUE {
                        Entry::One
                    } else if bit == Value::FALSE {
                        Entry::Zero
                    } else if bit == Value::UNKNOWN {
                        Entry::DontCare
                    } else {
                        Entry::BusError
                    }
                };
                model.table.set(row, out_col, entry);
                out_col += 1;
            }
        }
    }

    model.table.compact_visible_rows();
    model.recompute_minimal_all();
    Ok(model)
}

/// Synthesizes a Logisim `Circuit` from an `AnalyzerModel`'s expressions
/// matching `std/gates/CircuitBuilder.java`.
pub fn build_circuit(
    model: &AnalyzerModel,
    circuit_name: &str,
    registry: &FactoryRegistry,
    two_inputs: bool,
    nand_only: bool,
) -> Result<Circuit, AnalyzeError> {
    let mut circ = Circuit::new(circuit_name);
    let pin_factory = registry
        .get(Some("Wiring"), "Pin")
        .ok_or_else(|| AnalyzeError("Missing Wiring/Pin factory".to_string()))?;
    let splitter_factory = registry
        .get(Some("Wiring"), "Splitter")
        .ok_or_else(|| AnalyzeError("Missing Wiring/Splitter factory".to_string()))?;
    let not_factory = registry
        .get(Some("Gates"), "NOT Gate")
        .ok_or_else(|| AnalyzeError("Missing Gates/NOT Gate factory".to_string()))?;
    let const_factory = registry
        .get(Some("Wiring"), "Constant")
        .ok_or_else(|| AnalyzeError("Missing Wiring/Constant factory".to_string()))?;

    // Map each input bit name -> vertical rail x-coordinate
    let in_names = model.inputs.bit_names();
    let mut rail_x: HashMap<String, i32> = HashMap::new();
    let mut inv_rail_x: HashMap<String, i32> = HashMap::new();

    let mut cur_x = 80i32;
    let mut pin_y = 60i32;
    let max_y = 120 + (model.outputs.total_bits() as i32) * 100;

    for var in &model.inputs.vars {
        let mut attrs = pin_factory.default_attributes();
        attrs.set("type", AttributeValue::Option("input".to_string()));
        attrs.set(
            StandardAttrs::WIDTH,
            AttributeValue::BitWidth(BitWidth::create(var.width)),
        );
        attrs.set(StandardAttrs::LABEL, AttributeValue::String(var.name.clone()));
        attrs.set(
            StandardAttrs::FACING,
            AttributeValue::Direction(Direction::East),
        );
        circ.add_component(pin_factory.clone(), Location::new(60, pin_y), attrs);

        if var.width == 1 {
            let x = cur_x;
            rail_x.insert(var.name.clone(), x);
            circ.add_wires_raw([
                Wire::new(Location::new(60, pin_y), Location::new(x, pin_y)),
                Wire::new(Location::new(x, pin_y), Location::new(x, max_y)),
            ]);
            cur_x += 30;
        } else {
            let sp_x = 80;
            let mut sattrs = splitter_factory.default_attributes();
            sattrs.set(
                "incoming",
                AttributeValue::BitWidth(BitWidth::create(var.width)),
            );
            sattrs.set("fanout", AttributeValue::Int(var.width as i32));
            sattrs.set("appear", AttributeValue::Option("right".to_string()));
            splitter_factory.configure(&mut sattrs, None);
            let sp_id = circ.add_component(
                splitter_factory.clone(),
                Location::new(sp_x, pin_y),
                sattrs,
            );
            circ.add_wire(Wire::new(Location::new(60, pin_y), Location::new(sp_x, pin_y)));
            let sp_ports = circ.get_component(sp_id).unwrap().ports();
            cur_x = cur_x.max(120);
            for b in 0..var.width as usize {
                let bit_name = format!("{}[{}]", var.name, b);
                let end_loc = sp_ports[b + 1].location;
                let rx = cur_x;
                rail_x.insert(bit_name, rx);
                circ.add_wires_raw([
                    Wire::new(end_loc, Location::new(rx, end_loc.y)),
                    Wire::new(Location::new(rx, end_loc.y), Location::new(rx, max_y)),
                ]);
                cur_x += 20;
            }
        }
        pin_y += (var.width as i32) * 20 + 40;
    }

    let mut gate_x_base = cur_x + 80;
    let mut out_y = 80i32;

    for (out_col, out_name) in model.outputs.bit_names().iter().enumerate() {
        let expr = model
            .expressions
            .get(out_col)
            .and_then(|e| e.as_ref())
            .or_else(|| model.minimal_expressions.get(out_col).and_then(|e| e.as_ref()))
            .cloned()
            .unwrap_or(Expression::Constant(false));

        let lowered = lower_expression(&expr, two_inputs, nand_only);
        let (src_loc, next_x) = emit_node(
            &mut circ,
            &lowered,
            gate_x_base,
            out_y,
            &rail_x,
            &mut inv_rail_x,
            registry,
            &not_factory,
            &const_factory,
            max_y,
        )?;
        gate_x_base = gate_x_base.max(next_x);

        let out_x = src_loc.x + 60;
        let mut oattrs = pin_factory.default_attributes();
        oattrs.set("type", AttributeValue::Option("output".to_string()));
        oattrs.set(
            StandardAttrs::FACING,
            AttributeValue::Direction(Direction::West),
        );
        oattrs.set(StandardAttrs::LABEL, AttributeValue::String(out_name.clone()));
        circ.add_component(pin_factory.clone(), Location::new(out_x, src_loc.y), oattrs);
        circ.add_wire(Wire::new(src_loc, Location::new(out_x, src_loc.y)));

        out_y += 100;
    }

    let _ = (in_names, ComponentSpecialKind::Normal);
    circ.repair_wires();
    Ok(circ)
}

#[derive(Clone, Debug)]
enum SynthNode {
    Const(bool),
    Input(String),
    Not(Box<SynthNode>),
    Gate {
        factory_name: &'static str,
        args: Vec<SynthNode>,
    },
}

fn lower_expression(expr: &Expression, two_inputs: bool, nand_only: bool) -> SynthNode {
    match expr {
        Expression::Constant(b) => SynthNode::Const(*b),
        Expression::Variable(v) => SynthNode::Input(v.clone()),
        Expression::Not(sub) => {
            let inner = lower_expression(sub, two_inputs, nand_only);
            if nand_only {
                SynthNode::Gate {
                    factory_name: "NAND Gate",
                    args: vec![inner.clone(), inner],
                }
            } else {
                SynthNode::Not(Box::new(inner))
            }
        }
        Expression::And(args) => {
            let lowered: Vec<SynthNode> = args
                .iter()
                .map(|a| lower_expression(a, two_inputs, nand_only))
                .collect();
            if nand_only {
                let n = SynthNode::Gate {
                    factory_name: "NAND Gate",
                    args: lowered,
                };
                let n = split_if_needed(n, two_inputs, nand_only);
                SynthNode::Gate {
                    factory_name: "NAND Gate",
                    args: vec![n.clone(), n],
                }
            } else {
                split_if_needed(
                    SynthNode::Gate {
                        factory_name: "AND Gate",
                        args: lowered,
                    },
                    two_inputs,
                    nand_only,
                )
            }
        }
        Expression::Or(args) => {
            let lowered: Vec<SynthNode> = args
                .iter()
                .map(|a| lower_expression(a, two_inputs, nand_only))
                .collect();
            if nand_only {
                let inv_args: Vec<SynthNode> = lowered
                    .into_iter()
                    .map(|a| SynthNode::Gate {
                        factory_name: "NAND Gate",
                        args: vec![a.clone(), a],
                    })
                    .collect();
                split_if_needed(
                    SynthNode::Gate {
                        factory_name: "NAND Gate",
                        args: inv_args,
                    },
                    two_inputs,
                    nand_only,
                )
            } else {
                split_if_needed(
                    SynthNode::Gate {
                        factory_name: "OR Gate",
                        args: lowered,
                    },
                    two_inputs,
                    nand_only,
                )
            }
        }
        Expression::Xor(args) => {
            let lowered: Vec<SynthNode> = args
                .iter()
                .map(|a| lower_expression(a, two_inputs, nand_only))
                .collect();
            split_if_needed(
                SynthNode::Gate {
                    factory_name: "XOR Gate",
                    args: lowered,
                },
                two_inputs,
                nand_only,
            )
        }
        Expression::Xnor(args) => {
            let lowered: Vec<SynthNode> = args
                .iter()
                .map(|a| lower_expression(a, two_inputs, nand_only))
                .collect();
            split_if_needed(
                SynthNode::Gate {
                    factory_name: "XNOR Gate",
                    args: lowered,
                },
                two_inputs,
                nand_only,
            )
        }
        Expression::Eq(a, b) => SynthNode::Gate {
            factory_name: "XNOR Gate",
            args: vec![
                lower_expression(a, two_inputs, nand_only),
                lower_expression(b, two_inputs, nand_only),
            ],
        },
    }
}

fn split_if_needed(node: SynthNode, two_inputs: bool, _nand_only: bool) -> SynthNode {
    if !two_inputs {
        return node;
    }
    match node {
        SynthNode::Gate {
            factory_name,
            mut args,
        } if args.len() > 2 => {
            let mut acc = args.remove(0);
            for arg in args {
                acc = SynthNode::Gate {
                    factory_name,
                    args: vec![acc, arg],
                };
            }
            acc
        }
        other => other,
    }
}

#[allow(clippy::too_many_arguments)]
fn emit_node(
    circ: &mut Circuit,
    node: &SynthNode,
    x: i32,
    y: i32,
    rail_x: &HashMap<String, i32>,
    inv_rail_x: &mut HashMap<String, i32>,
    registry: &FactoryRegistry,
    not_factory: &Arc<dyn logisim_core::ComponentFactory>,
    const_factory: &Arc<dyn logisim_core::ComponentFactory>,
    _max_y: i32,
) -> Result<(Location, i32), AnalyzeError> {
    match node {
        SynthNode::Const(b) => {
            let mut attrs = const_factory.default_attributes();
            attrs.set("value", AttributeValue::HexU64(if *b { 1 } else { 0 }));
            let loc = Location::new(x, y);
            circ.add_component(const_factory.clone(), loc, attrs);
            Ok((loc, x + 40))
        }
        SynthNode::Input(name) => {
            let rx = *rail_x
                .get(name)
                .ok_or_else(|| AnalyzeError(format!("Unknown input variable '{name}'")))?;
            let tap = Location::new(rx, y);
            let out = Location::new(x, y);
            circ.add_wire(Wire::new(tap, out));
            Ok((out, x))
        }
        SynthNode::Not(inner) => {
            let (in_loc, nx) = emit_node(
                circ,
                inner,
                x,
                y,
                rail_x,
                inv_rail_x,
                registry,
                not_factory,
                const_factory,
                _max_y,
            )?;
            let gate_x = nx.max(in_loc.x + 40);
            let loc = Location::new(gate_x, y);
            let id = circ.add_component(not_factory.clone(), loc, not_factory.default_attributes());
            let ports = circ.get_component(id).unwrap().ports();
            circ.add_wires_raw([
                Wire::new(in_loc, Location::new(ports[1].location.x, in_loc.y)),
                Wire::new(
                    Location::new(ports[1].location.x, in_loc.y),
                    ports[1].location,
                ),
            ]);
            Ok((ports[0].location, gate_x + 40))
        }
        SynthNode::Gate { factory_name, args } => {
            let factory = registry
                .get(Some("Gates"), factory_name)
                .ok_or_else(|| AnalyzeError(format!("Missing gate factory '{factory_name}'")))?;
            let n = args.len().clamp(2, 64);
            let mut child_locs = Vec::with_capacity(n);
            let mut max_child_x = x;
            let mut cur_y = y - ((n as i32 - 1) * 20) / 2;
            for arg in args {
                let (loc, cx) = emit_node(
                    circ,
                    arg,
                    x,
                    cur_y,
                    rail_x,
                    inv_rail_x,
                    registry,
                    not_factory,
                    const_factory,
                    _max_y,
                )?;
                child_locs.push(loc);
                max_child_x = max_child_x.max(cx);
                cur_y += 20;
            }
            let gate_x = max_child_x + 80;
            let mut attrs = factory.default_attributes();
            attrs.set("inputs", AttributeValue::Int(n as i32));
            attrs.set("size", AttributeValue::Option("30".to_string()));
            factory.configure(&mut attrs, Some("inputs"));
            let g_loc = Location::new(gate_x, y);
            let id = circ.add_component(factory, g_loc, attrs);
            let ports = circ.get_component(id).unwrap().ports();

            for (i, src) in child_locs.into_iter().enumerate() {
                if let Some(dst_port) = ports.get(i + 1) {
                    let dst = dst_port.location;
                    let mid_x = dst.x - 10 - (i as i32) * 10;
                    circ.add_wires_raw([
                        Wire::new(src, Location::new(mid_x, src.y)),
                        Wire::new(Location::new(mid_x, src.y), Location::new(mid_x, dst.y)),
                        Wire::new(Location::new(mid_x, dst.y), dst),
                    ]);
                }
            }
            Ok((ports[0].location, gate_x + 30))
        }
    }
}
