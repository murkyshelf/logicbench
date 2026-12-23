use crate::IdeController;
use logisim_core::{ComponentId, ComponentInstance, Wire};
use logisim_data::{AttributeValue, StandardAttrs};
use std::path::Path;

#[derive(Default)]
pub(crate) struct Selection {
    parts: Vec<ComponentInstance>,
    wires: Vec<Wire>,
}

impl IdeController {
    pub fn copy_selection(&mut self) -> bool {
        let circuit = &self.project.file.circuits[&self.project.current_circuit];
        let parts: Vec<_> = self
            .canvas
            .selected_comps
            .iter()
            .filter_map(|&id| circuit.get_component(ComponentId(id)).cloned())
            .collect();
        let wires: Vec<_> = self
            .canvas
            .selected_wires
            .iter()
            .filter(|wire| circuit.wires.contains(wire))
            .copied()
            .collect();
        if parts.is_empty() && wires.is_empty() {
            return false;
        }
        self.clipboard = Selection { parts, wires };
        true
    }

    pub fn paste_selection(&mut self) {
        let Selection { parts, wires } = &self.clipboard;
        if parts.is_empty() && wires.is_empty() {
            return;
        }
        let name = self.project.current_circuit.clone();
        let file = &self.project.file;
        for part in parts {
            if let Some(target) = part.factory.subcircuit_name(&part.attrs) {
                if !file.circuits.contains_key(&target) || file.would_create_cycle(&name, &target) {
                    self.status_msg = format!("Cannot place {target} inside {name}");
                    return;
                }
            }
        }
        // Start outside the occupied area to avoid silently joining unrelated nets.
        let dest = &file.circuits[&name];
        let right = dest
            .components
            .iter()
            .map(|c| c.bounds())
            .chain(dest.wires.iter().map(Wire::bounds))
            .map(|b| b.x + b.width)
            .max();
        let left = parts
            .iter()
            .map(|c| c.bounds().x)
            .chain(wires.iter().map(|w| w.e0.x))
            .min()
            .unwrap();
        let dx = right.map_or(0, |x| (x - left + 50).div_euclid(10) * 10);
        self.set_mode("edit");
        self.canvas.selected_comps.clear();
        self.canvas.selected_wires.clear();
        let Selection { parts, wires } = &self.clipboard;
        self.project.apply_edit(&name, |circuit| {
            for part in parts {
                let mut attrs = part.attrs.clone();
                let label = part.label();
                if !label.is_empty()
                    && part.factory.special_kind() == logisim_core::ComponentSpecialKind::Pin
                {
                    let mut next = label.to_owned();
                    let mut n = 2;
                    while circuit.components.iter().any(|c| c.label() == next) {
                        next = format!("{label}_{n}");
                        n += 1;
                    }
                    attrs.set(StandardAttrs::LABEL, AttributeValue::String(next));
                }
                let id = circuit.add_component_with_hint(
                    part.factory.clone(),
                    part.location.translate(dx, 0),
                    attrs,
                    part.library_hint.clone(),
                );
                self.canvas.selected_comps.push(id.0);
            }
            for wire in wires {
                let moved = Wire {
                    e0: wire.e0.translate(dx, 0),
                    e1: wire.e1.translate(dx, 0),
                    ..*wire
                };
                circuit.add_wire(moved);
                self.canvas.selected_wires.push(moved);
            }
        });
        let loc = parts
            .first()
            .map(|c| c.location)
            .unwrap_or_else(|| wires[0].e0);
        self.focus_world_point(loc.x + dx, loc.y);
    }

    pub fn export_vector_run(&self, dir: &Path) -> anyhow::Result<()> {
        let tv = &self.tv;
        let report = tv
            .report
            .as_ref()
            .ok_or_else(|| anyhow::anyhow!("Run a vector first"))?;
        std::fs::create_dir(dir)?;
        std::fs::write(dir.join("design.circ"), &tv.snapshot)?;
        std::fs::write(dir.join("test.vec"), &tv.text)?;
        std::fs::write(dir.join("results.json"), self.test_vector_json())?;
        let metadata = serde_json::json!({
            "top": tv.top,
            "version": env!("CARGO_PKG_VERSION"),
            "backend": "digital",
            "passed": report.passed_rows,
            "total": report.total_rows,
            "replay": ["logisim-evolution-rs", "design.circ", "--test-vector", "test.vec"]
        });
        std::fs::write(dir.join("run.json"), serde_json::to_vec_pretty(&metadata)?)?;
        Ok(())
    }
}

impl IdeController {
    pub(crate) fn check_recovery(&mut self) {
        if self.recovery_path().is_some_and(|path| path.is_file()) {
            self.status_msg = "Recovery copy available · File → Recover Autosave".into();
        }
    }

    pub fn recovery_path(&self) -> Option<std::path::PathBuf> {
        let path = self.project.file.file_path.as_ref()?;
        path.extension()?
            .eq_ignore_ascii_case("circ")
            .then(|| logisim_file::autosave_path_for(path))
    }

    pub fn autosave(&mut self) -> anyhow::Result<()> {
        let Some(path) = self.recovery_path() else {
            return Ok(());
        };
        if !self.project.dirty || self.checkpoint == Some(self.project.revision) {
            return Ok(());
        }
        if self.checkpoint.is_none() && path.try_exists()? {
            anyhow::bail!("Recovery copy exists. Open it from File before continuing.");
        }
        logisim_file::write_circ_file(&self.project.file, path)?;
        self.checkpoint = Some(self.project.revision);
        Ok(())
    }

    pub fn recover(&mut self) -> anyhow::Result<()> {
        anyhow::ensure!(!self.project.dirty, "Save current edits before recovery");
        let path = self
            .recovery_path()
            .ok_or_else(|| anyhow::anyhow!("Open the original .circ first"))?;
        let mut file = logisim_file::open_project(&path, &self.project.registry)?;
        file.file_path = self.project.file.file_path.clone();
        self.project = logisim_core::project::Project::new(file, self.project.registry.clone());
        self.project.mark_changed();
        self.open_tabs = self.project.file.circuit_order.clone();
        self.instances.clear();
        self.circuit_stack = vec![self.project.current_circuit.clone()];
        self.checkpoint = Some(self.project.revision);
        self.tv = Default::default();
        self.spice = Default::default();
        self.fpga = Default::default();
        self.canvas = Default::default();
        self.status_msg = "Recovered edits. Save to replace the original.".into();
        Ok(())
    }
}

impl IdeController {
    pub fn probe_selection(&mut self) -> anyhow::Result<()> {
        anyhow::ensure!(
            self.tv.report.is_some() && self.tv.revision == self.project.revision,
            "Run vectors on the current design first"
        );
        anyhow::ensure!(
            self.circuit_stack.first() == Some(&self.tv.top),
            "Navigate from the tested circuit to the target instance"
        );
        let circuit = &self.project.file.circuits[&self.project.current_circuit];
        let loc = self
            .canvas
            .selected_wires
            .first()
            .map(|w| w.e0)
            .or_else(|| {
                self.canvas
                    .selected_comps
                    .first()
                    .and_then(|id| circuit.get_component(ComponentId(*id)))
                    .and_then(|c| c.ports().first().map(|p| p.location))
            })
            .ok_or_else(|| anyhow::anyhow!("Select a wire or pin to probe"))?;
        let instances: Vec<_> = self.instances.iter().map(|(id, _)| *id).collect();
        let row = self.tv.cursor;
        if let Some(index) = self
            .tv
            .traces
            .iter()
            .position(|t| t.instances == instances && t.location == loc)
        {
            self.focus_trace(index, row);
            return Ok(());
        }
        let mut name = self.tv.top.clone();
        for (index, id) in instances.iter().enumerate() {
            name.push_str(&format!("/{}#{}", self.circuit_stack[index + 1], id.0));
        }
        name.push_str(&format!("@{},{}", loc.x, loc.y));
        self.tv.probes.push(crate::controller::VectorTrace {
            name,
            instances,
            location: loc,
            samples: Vec::new(),
        });
        self.switch_circuit(&self.tv.top.clone());
        self.tv_run(&self.tv.text.clone());
        anyhow::ensure!(self.tv.report.is_some(), "{}", self.tv.error);
        self.focus_trace(self.tv.traces.len() - 1, row);
        Ok(())
    }
}
