use crate::component::ComponentId;
use crate::state::CircuitState;
use logisim_data::{Location, RadixOption, Value};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum LogMode {
    Step,
    Real,
    ClockDual,
    ClockRising,
    ClockFalling,
    ClockHigh,
    ClockLow,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum LogGranularity {
    Coarse,
    Fine,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SignalPath {
    pub label: String,
    pub state_idx: usize,
    pub comp_id: ComponentId,
    pub location: Location,
    pub radix: RadixOption,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SignalRun {
    pub value: Value,
    pub duration: u64,
}

/// Run-length compressed signal history matching `com.cburch.logisim.gui.log.Signal`.
#[derive(Clone, Debug)]
pub struct SignalHistory {
    pub info: SignalPath,
    pub runs: Vec<SignalRun>,
    pub total_duration: u64,
    pub history_limit: usize,
}

impl SignalHistory {
    pub fn new(info: SignalPath, history_limit: usize) -> Self {
        Self {
            info,
            runs: Vec::new(),
            total_duration: 0,
            history_limit,
        }
    }

    pub fn record(&mut self, value: Value, duration: u64) {
        if duration == 0 {
            return;
        }
        if let Some(last) = self.runs.last_mut() {
            if Value::equal(last.value, value) {
                last.duration += duration;
                self.total_duration += duration;
                return;
            }
        }
        self.runs.push(SignalRun { value, duration });
        self.total_duration += duration;
        if self.history_limit > 0 && self.runs.len() > self.history_limit {
            let dropped = self.runs.remove(0);
            self.total_duration = self.total_duration.saturating_sub(dropped.duration);
        }
    }

    pub fn value_at_time(&self, t: u64) -> Option<Value> {
        let mut acc = 0u64;
        for run in &self.runs {
            if t < acc + run.duration {
                return Some(run.value);
            }
            acc += run.duration;
        }
        self.runs.last().map(|r| r.value)
    }

    pub fn clear(&mut self) {
        self.runs.clear();
        self.total_duration = 0;
    }
}

/// Signal logger & chronogram model supporting tab-delimited log output and WaveDrom JSON export.
#[derive(Clone, Debug)]
pub struct SignalModel {
    pub mode: LogMode,
    pub granularity: LogGranularity,
    pub signals: Vec<SignalHistory>,
    pub elapsed: u64,
}

impl Default for SignalModel {
    fn default() -> Self {
        Self {
            mode: LogMode::Step,
            granularity: LogGranularity::Coarse,
            signals: Vec::new(),
            elapsed: 0,
        }
    }
}

impl SignalModel {
    pub fn sample(&mut self, state: &CircuitState, duration: u64) {
        for sig in &mut self.signals {
            let val = state
                .nodes
                .get(sig.info.state_idx)
                .map(|n| n.value_at(sig.info.location))
                .unwrap_or(Value::NIL);
            sig.record(val, duration);
        }
        self.elapsed += duration;
    }

    pub fn clear_history(&mut self) {
        for sig in &mut self.signals {
            sig.clear();
        }
        self.elapsed = 0;
    }

    /// Exports captured waveforms as WaveDrom JSON matching `ChronoPanel.exportWaveDrom`.
    pub fn export_wavedrom_json(&self) -> String {
        let mut sig_entries = Vec::new();
        for sig in &self.signals {
            let mut wave = String::new();
            let mut data = Vec::new();
            for run in &sig.runs {
                let first_ch = if run.value.is_error_value() {
                    'x'
                } else if run.value.is_unknown() {
                    'z'
                } else if run.value.width() == 1 {
                    if run.value == Value::TRUE { '1' } else { '0' }
                } else {
                    data.push(sig.info.radix.format_value(run.value));
                    '='
                };
                wave.push(first_ch);
                for _ in 1..run.duration.min(64) {
                    wave.push('.');
                }
            }
            sig_entries.push(serde_json::json!({
                "name": sig.info.label,
                "wave": wave,
                "data": data,
            }));
        }
        serde_json::to_string_pretty(&serde_json::json!({ "signal": sig_entries }))
            .unwrap_or_else(|_| "{\"signal\":[]}".to_string())
    }

    /// Formats a tab-delimited capture log compatible with `LogThread.java`.
    pub fn format_log_text(&self) -> String {
        let mut out = format!("# mode: {:?} granularity: {:?}\n", self.mode, self.granularity);
        let headers: Vec<&str> = self.signals.iter().map(|s| s.info.label.as_str()).collect();
        out.push_str(&headers.join("\t"));
        out.push('\n');
        let mut t = 0u64;
        while t < self.elapsed {
            let row: Vec<String> = self
                .signals
                .iter()
                .map(|s| {
                    s.value_at_time(t)
                        .map(|v| s.info.radix.format_value(v))
                        .unwrap_or_else(|| "-".to_string())
                })
                .collect();
            out.push_str(&row.join("\t"));
            out.push('\n');
            t += 1;
        }
        out
    }
}
