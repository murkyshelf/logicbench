use crate::circuit::{assign_pin_labels, Circuit};
use crate::component::{ComponentId, ComponentSpecialKind};
use crate::project::Project;
use crate::state::StateId;
use logisim_data::{Location, StandardAttrs, TestVector, TestVectorCell, Value};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TestFailure {
    pub row_index: usize,
    pub set: usize,
    pub seq: usize,
    pub pin_name: String,
    pub expected: String,
    pub actual: Value,
}

#[derive(Clone, Debug, Default)]
pub struct TestVectorReport {
    pub total_rows: usize,
    pub passed_rows: usize,
    pub failures: Vec<TestFailure>,
}

impl TestVectorReport {
    pub fn passed(&self) -> bool {
        self.failures.is_empty()
    }
}

enum MatchedPin {
    InputPin {
        id: ComponentId,
        loc: Location,
    },
    OutputPin {
        loc: Location,
        name: String,
    },
    ClockPin {
        loc: Location,
        name: String,
    },
}

/// Evaluates a `TestVector` against a circuit matching `TestVectorEvaluator.java`.
pub struct TestVectorRunner;

impl TestVectorRunner {
    pub fn run(project: &mut Project, circuit_name: &str, tv: &TestVector) -> Result<TestVectorReport, String> {
        Self::run_observed(project, circuit_name, tv, |_, _, _| {}, |_| Ok(()))
    }

    pub fn run_observed(
        project: &mut Project,
        circuit_name: &str,
        tv: &TestVector,
        mut sample: impl FnMut(usize, Location, Value),
        mut probe: impl FnMut(&crate::state::CircuitState) -> Result<(), String>,
    ) -> Result<TestVectorReport, String> {
        let circ = project
            .file
            .circuits
            .get(circuit_name)
            .ok_or_else(|| format!("Circuit '{circuit_name}' not found"))?
            .clone();

        let matched = match_pins(&circ, tv)?;
        project.switch_circuit(circuit_name);

        let mut report = TestVectorReport {
            total_rows: tv.rows.len(),
            passed_rows: 0,
            failures: Vec::new(),
        };

        let mut current_set = 0usize;
        let mut current_seq = 0usize;

        for (row_idx, row) in tv.rows.iter().enumerate() {
            let need_reset = row.seq == 0 || current_seq == 0 || row.set != current_set;
            if need_reset {
                project.simulator.reset(&mut project.file.circuits, &mut project.root_state);
            } else {
                project
                    .simulator
                    .propagator
                    .toggle_clocks(&mut project.file.circuits, &mut project.root_state);
            }
            current_set = row.set;
            current_seq = row.seq;

            // Drive all input pins (and clocks if explicitly specified)
            for (col_idx, cell) in row.values.iter().enumerate() {
                if let TestVectorCell::Value(val) = cell {
                    match &matched[col_idx] {
                        MatchedPin::InputPin { id, loc, .. } => {
                            project
                                .root_state
                                .set_pin_value(StateId(0), *id, *val, *loc);
                        }
                        MatchedPin::ClockPin { .. } => {}
                        MatchedPin::OutputPin { .. } => {}
                    }
                }
            }

            let osc = project
                .simulator
                .propagator
                .propagate(&mut project.file.circuits, &mut project.root_state);

            probe(&project.root_state)?;
            let mut row_ok = true;
            for (col_idx, cell) in row.values.iter().enumerate() {
                let (loc, name, width) = match &matched[col_idx] {
                    MatchedPin::OutputPin { loc, name, .. }
                    | MatchedPin::ClockPin { loc, name, .. } => {
                        (*loc, name.as_str(), tv.columns[col_idx].width)
                    }
                    MatchedPin::InputPin { loc, .. } => {
                        sample(col_idx, *loc, project.root_state.value_at(StateId(0), *loc));
                        continue;
                    }
                };
                let actual = if osc {
                    Value::create_error(width)
                } else {
                    project.root_state.value_at(StateId(0), loc)
                };

                sample(col_idx, loc, actual);
                let ok = match cell {
                    TestVectorCell::DontCare => true,
                    TestVectorCell::Float => actual.is_unknown(),
                    TestVectorCell::Value(expected) => expected.compatible(actual),
                };

                if !ok {
                    row_ok = false;
                    let exp_str = match cell {
                        TestVectorCell::DontCare => "<DC>".to_string(),
                        TestVectorCell::Float => "<FLOAT>".to_string(),
                        TestVectorCell::Value(v) => v.to_display_string(),
                    };
                    report.failures.push(TestFailure {
                        row_index: row_idx + 1,
                        set: row.set,
                        seq: row.seq,
                        pin_name: name.to_string(),
                        expected: exp_str,
                        actual,
                    });
                }
            }
            if row_ok {
                report.passed_rows += 1;
            }
        }

        Ok(report)
    }
}

fn match_pins(circ: &Circuit, tv: &TestVector) -> Result<Vec<MatchedPin>, String> {
    let pin_labels = assign_pin_labels(circ);
    let mut out = Vec::with_capacity(tv.columns.len());

    for col in &tv.columns {
        if col.is_clock {
            let clk = circ
                .components
                .iter()
                .find(|c| c.factory.special_kind() == ComponentSpecialKind::Clock)
                .ok_or_else(|| "No Clock component found for <clk> column".to_string())?;
            out.push(MatchedPin::ClockPin {
                loc: clk.location,
                name: col.name.clone(),
            });
            continue;
        }

        if let Some(pin) = circ.components.iter().find(|c| {
            c.factory.special_kind() == ComponentSpecialKind::Pin
                && (c.label() == col.name
                    || pin_labels.get(&c.id).is_some_and(|l| l == &col.name))
        }) {
            let w = pin.attrs.get_width(StandardAttrs::WIDTH, logisim_data::BitWidth::ONE);
            if w != col.width {
                return Err(format!(
                    "Pin '{}' width mismatch: circuit has {}, test vector expects {}",
                    col.name,
                    w.width(),
                    col.width.width()
                ));
            }
            if pin.attrs.get_str("type", "input") == "input" {
                out.push(MatchedPin::InputPin {
                    id: pin.id,
                    loc: pin.location,
                });
            } else {
                out.push(MatchedPin::OutputPin {
                    loc: pin.location,
                    name: col.name.clone(),
                });
            }
            continue;
        }

        if let Some(clk) = circ.components.iter().find(|c| {
            c.factory.special_kind() == ComponentSpecialKind::Clock && c.label() == col.name
        }) {
            out.push(MatchedPin::ClockPin {
                loc: clk.location,
                name: col.name.clone(),
            });
            continue;
        }

        return Err(format!("Pin or Clock '{}' not found in circuit '{}'", col.name, circ.name));
    }

    Ok(out)
}

#[derive(Clone, Debug)]
pub struct TestBenchResult {
    pub passed: bool,
    pub ticks: u64,
    pub message: String,
}

/// Runs the `--test-circuit` (`logisim_test_verif`) testbench watching
/// `test_bench_done_o` and `test_bench_ok_o`.
pub fn run_test_bench(project: &mut Project, max_ticks: u64) -> TestBenchResult {
    let Some(circ) = project.file.circuits.get("logisim_test_verif").cloned() else {
        return TestBenchResult {
            passed: false,
            ticks: 0,
            message: "Circuit 'logisim_test_verif' not found".to_string(),
        };
    };

    let done_pin = circ.components.iter().find(|c| {
        c.factory.special_kind() == ComponentSpecialKind::Pin && c.label() == "test_bench_done_o"
    });
    let ok_pin = circ.components.iter().find(|c| {
        c.factory.special_kind() == ComponentSpecialKind::Pin && c.label() == "test_bench_ok_o"
    });
    let (Some(done_pin), Some(ok_pin)) = (done_pin.cloned(), ok_pin.cloned()) else {
        return TestBenchResult {
            passed: false,
            ticks: 0,
            message: "Missing output pin 'test_bench_done_o' or 'test_bench_ok_o'".to_string(),
        };
    };

    project.switch_circuit("logisim_test_verif");
    project.simulator.auto_propagating = true;

    for tick in 0..max_ticks {
        let done_val = project.root_state.value_at(StateId(0), done_pin.location);
        if done_val == Value::TRUE {
            let ok_val = project.root_state.value_at(StateId(0), ok_pin.location);
            let passed = ok_val == Value::TRUE;
            return TestBenchResult {
                passed,
                ticks: tick,
                message: if passed {
                    "Test bench pass".to_string()
                } else {
                    "Test bench fail".to_string()
                },
            };
        }
        if project.tick(1) {
            return TestBenchResult {
                passed: false,
                ticks: tick,
                message: "Oscillation detected during test bench".to_string(),
            };
        }
    }

    TestBenchResult {
        passed: false,
        ticks: max_ticks,
        message: "Test bench timed out".to_string(),
    }
}
