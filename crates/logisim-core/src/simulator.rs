use crate::circuit::Circuit;
use crate::propagator::Propagator;
use crate::state::CircuitState;
use std::collections::HashMap;
use std::time::{Duration, Instant};

/// Interactive / automated simulation controller matching `com.cburch.logisim.circuit.Simulator`.
#[derive(Clone, Debug)]
pub struct Simulator {
    pub auto_propagating: bool,
    pub auto_ticking: bool,
    pub tick_frequency_hz: f64,
    pub propagator: Propagator,
    last_tick_time: Instant,
    pub measured_hz: f64,
}

impl Simulator {
    pub fn new(options: &crate::project::Options) -> Self {
        Self {
            auto_propagating: true,
            auto_ticking: false,
            tick_frequency_hz: 1.0,
            propagator: Propagator::new(options),
            last_tick_time: Instant::now(),
            measured_hz: 0.0,
        }
    }

    pub fn set_auto_ticking(&mut self, enabled: bool) {
        self.auto_ticking = enabled;
        self.last_tick_time = Instant::now();
    }

    pub fn tick(&mut self, circuits: &mut HashMap<String, Circuit>, state: &mut CircuitState, half_ticks: u64) -> bool {
        let mut osc = false;
        for _ in 0..half_ticks {
            self.propagator.toggle_clocks(circuits, state);
            if self.auto_propagating {
                if self.propagator.propagate(circuits, state) {
                    self.auto_propagating = false;
                    self.auto_ticking = false;
                    osc = true;
                    break;
                }
            } else {
                self.propagator.step(circuits, state);
            }
        }
        osc
    }

    pub fn step(&mut self, circuits: &mut HashMap<String, Circuit>, state: &mut CircuitState) {
        if self.auto_ticking && !self.propagator.is_pending() {
            self.propagator.toggle_clocks(circuits, state);
        }
        self.propagator.step(circuits, state);
    }

    pub fn nudge(&mut self, circuits: &mut HashMap<String, Circuit>, state: &mut CircuitState) -> bool {
        if self.propagator.propagate(circuits, state) {
            self.auto_propagating = false;
            self.auto_ticking = false;
            true
        } else {
            false
        }
    }

    pub fn reset(&mut self, circuits: &mut HashMap<String, Circuit>, state: &mut CircuitState) {
        self.propagator.reset(circuits, state);
        if self.auto_propagating {
            self.propagator.propagate(circuits, state);
        }
    }

    /// Drives scheduled auto-ticks on frame updates (for GUI interactive loop).
    pub fn poll_auto_tick(&mut self, circuits: &mut HashMap<String, Circuit>, state: &mut CircuitState) -> bool {
        if !self.auto_ticking || !self.auto_propagating || self.tick_frequency_hz <= 0.0 {
            return false;
        }
        // Half-period per toggle (2 half-cycles per Hz)
        let period = Duration::from_secs_f64((0.5 / self.tick_frequency_hz).max(1e-5));
        let now = Instant::now();
        let elapsed = now.duration_since(self.last_tick_time);
        if elapsed < period {
            return false;
        }
        let steps = ((elapsed.as_secs_f64() / period.as_secs_f64()).floor() as u64).min(64);
        self.last_tick_time = now;
        if steps > 0 {
            self.measured_hz = (steps as f64) / (2.0 * elapsed.as_secs_f64().max(1e-6));
            self.tick(circuits, state, steps);
            return true;
        }
        false
    }
}
