use logisim_core::component::{ComponentFactory, PaintContext, Port, ShapeCmd};
use logisim_core::state::InstanceState;
use logisim_core::{impl_component_state, FactoryRegistry};
use logisim_data::{
    AttributeDef, AttributeKind, AttributeSet, AttributeValue, Bounds, Color, Direction, FontSpec,
    StandardAttrs, Value,
};
use std::sync::Arc;

#[derive(Clone, Debug)]
struct TtlState {
    clks: [Value; 4],
    bits: Vec<Value>,
    shift: Vec<Value>,
    shift_pos: usize,
    storage: Vec<Value>,
    qs2: Value,
    count_u64: u64,
    carry: Value,
    borrow: Value,
    // For 74123 dual monostable
    mono: [(Value, Value, Value, bool, u64); 2],
}

impl Default for TtlState {
    fn default() -> Self {
        Self {
            clks: [Value::FALSE; 4],
            bits: vec![Value::FALSE; 16],
            shift: vec![Value::FALSE; 8],
            shift_pos: 0,
            storage: vec![Value::FALSE; 8],
            qs2: Value::FALSE,
            count_u64: 0,
            carry: Value::TRUE,
            borrow: Value::TRUE,
            mono: [(Value::UNKNOWN, Value::UNKNOWN, Value::UNKNOWN, false, 0); 2],
        }
    }
}
impl_component_state!(TtlState);

impl TtlState {
    fn edge_rising(&mut self, slot: usize, clk: Value) -> bool {
        let prev = self.clks[slot];
        self.clks[slot] = clk;
        prev == Value::FALSE && clk == Value::TRUE
    }

    fn edge_falling(&mut self, slot: usize, clk: Value) -> bool {
        let prev = self.clks[slot];
        self.clks[slot] = clk;
        prev == Value::TRUE && clk == Value::FALSE
    }

    fn shift_clear(&mut self, len: usize) {
        self.shift.resize(len, Value::FALSE);
        self.shift.fill(Value::FALSE);
        self.shift_pos = 0;
    }

    fn shift_get(&self, idx: usize) -> Value {
        let len = self.shift.len();
        if len == 0 {
            return Value::FALSE;
        }
        self.shift[(self.shift_pos + idx) % len]
    }

    fn shift_set(&mut self, idx: usize, val: Value) {
        let len = self.shift.len();
        if len > 0 {
            let i = (self.shift_pos + idx) % len;
            self.shift[i] = val;
        }
    }

    fn shift_push_down(&mut self, len: usize, val: Value) {
        self.shift.resize(len, Value::FALSE);
        self.shift[self.shift_pos] = val;
        self.shift_pos = (self.shift_pos + 1) % len;
    }

    fn shift_push_up(&mut self, len: usize, val: Value) {
        self.shift.resize(len, Value::FALSE);
        self.shift_pos = (self.shift_pos + len - 1) % len;
        self.shift[self.shift_pos] = val;
    }
}

#[derive(Clone, Debug)]
struct DipPkgSpec {
    id: &'static str,
    pins: u8,
    outputs: &'static [u8],
    unused: &'static [u8],
    inouts: &'static [u8],
    vcc_pin: u8,
    gnd_pin: u8,
    height: i32,
}

impl DipPkgSpec {
    const fn std14(id: &'static str, outputs: &'static [u8]) -> Self {
        Self {
            id,
            pins: 14,
            outputs,
            unused: &[],
            inouts: &[],
            vcc_pin: 14,
            gnd_pin: 7,
            height: 60,
        }
    }

    const fn std16(id: &'static str, outputs: &'static [u8]) -> Self {
        Self {
            id,
            pins: 16,
            outputs,
            unused: &[],
            inouts: &[],
            vcc_pin: 16,
            gnd_pin: 8,
            height: 60,
        }
    }

    const fn std20(id: &'static str, outputs: &'static [u8]) -> Self {
        Self {
            id,
            pins: 20,
            outputs,
            unused: &[],
            inouts: &[],
            vcc_pin: 20,
            gnd_pin: 10,
            height: 60,
        }
    }

    fn pin_to_port(&self, physical_pin: u8) -> usize {
        let mut idx = 0usize;
        for p in 1..=self.pins {
            if p == physical_pin {
                return idx;
            }
            if p == self.gnd_pin || p == self.vcc_pin || self.unused.contains(&p) {
                continue;
            }
            idx += 1;
        }
        0
    }
}

#[derive(Clone, Copy, Debug)]
pub enum TtlImpl {
    // 14-pin quad 2-input standard pinout {3,6,8,11}
    Quad2Nand,     // 7400, 7424, 74132
    Quad2NandOc,   // 7438
    Quad2NorOut1,  // 7402 {1,4,10,13}
    Quad2NorOut3,  // 7436 {3,6,8,11}
    Quad2And,      // 7408
    Quad2Or,       // 7432
    Quad2Xor,      // 7486
    Quad2Xnor3,    // 747266 {3,6,8,11}
    Quad2XnorOc4,  // 74266 {3,4,10,11} open collector
    // 14-pin hex 1-input {2,4,6,8,10,12}
    HexNot,        // 7404, 7414, 7419
    HexNotOc,      // 7405
    HexBuf,        // 7434
    // 14-pin triple 3-input {6,8,12} or {6,9,10}
    Triple3 { and: bool, inv: bool }, // 7410(T,T), 7411(T,F), 7427(F,T)
    Triple3Or4075,                    // 744075 {6,9,10}
    // 14-pin dual 4-input & 8-input & AOI
    Dual4 { inv: bool }, // 7413, 7418, 7420, 7421
    Single8Nand,         // 7430
    Aoi7451,
    Aoi7454,
    Ao7458,
    Aoi7464,
    // Decoders, muxes, arithmetic, comparators, latches
    Dec42 { mode: u8 }, // 7442(0), 7443(1=excess3), 7444(2=gray)
    Bcd7Seg47,          // 7447
    Comp85,             // 7485
    TrueComp87,         // 7487
    Dec138,             // 74138
    Dec139,             // 74139
    Pri148,             // 74148
    Mux151,             // 74151
    Mux153,             // 74153
    Mux157 { inv: bool }, // 74157(F), 74158(T)
    Alu181,             // 74181
    Cla182,             // 74182
    Mux257,             // 74257
    Latch259,           // 74259
    Add283,             // 74283
    Comp688,            // 74688
    // Buffers / transceivers (14, 16, 20 pins)
    QuadTri125,         // 74125
    OctalBuf { ch1_inv: bool, ch2_inv: bool, en1_inv: bool, en2_inv: bool }, // 74240, 74241, 74244
    Xcvr245 { inv: bool }, // 74245, 74640
    HexBuf365,             // 74365
    OctalBuf541,           // 74541
    // Sequential: flip-flops, counters, shift registers, register files
    DualDff74,          // 7474
    DualJk76,           // 7476
    Ctr93,              // 7493
    DualJk107,          // 74107
    DualMono123,        // 74123
    Ctr16x { async_clr: bool }, // 74161(T), 74163(F)
    Sr164,              // 74164
    Sr165,              // 74165
    Sr166,              // 74166
    Reg173,             // 74173
    QuadDff175,         // 74175
    Ctr190,             // 74190
    UpDown19x { max_val: u64 }, // 74192(9), 74193(15)
    Sr194,              // 74194
    OctalFlop { has_we: bool }, // 74273(F), 74377(T)
    Sr299,              // 74299
    OctalFlop374,       // 74374
    Alu381,             // 74381
    DualCtr390,         // 74390
    DualCtr393,         // 74393
    Sr594,              // 74594
    Sr595,              // 74595
    RegFile670,         // 74670
    Decade4017,         // 744017
    Ctr4060,            // 744060
    Sr4094,             // 744094
}

#[derive(Debug)]
pub struct TtlFactory {
    pkg: DipPkgSpec,
    kind: TtlImpl,
}

impl TtlFactory {
    fn has_vcc_gnd(&self, attrs: &AttributeSet) -> bool {
        attrs.get_bool("VccGndPorts", false)
    }

    fn port_by_pin(&self, state: &InstanceState<'_>, ds_pin: u8) -> Value {
        state.get_port_value(self.pkg.pin_to_port(ds_pin))
    }

    fn set_by_pin(&self, state: &mut InstanceState<'_>, ds_pin: u8, v: Value, delay: u32) {
        state.set_port(self.pkg.pin_to_port(ds_pin), v, delay);
    }
}

impl ComponentFactory for TtlFactory {
    fn library_id(&self) -> &'static str {
        "TTL"
    }

    fn name(&self) -> &'static str {
        self.pkg.id
    }

    fn default_attributes(&self) -> AttributeSet {
        AttributeSet::new(vec![
            AttributeDef::new(
                StandardAttrs::FACING,
                "Facing",
                AttributeKind::Direction,
                AttributeValue::Direction(Direction::East),
            ),
            AttributeDef::new(
                "VccGndPorts",
                "VCC & GND Ports",
                AttributeKind::Bool,
                AttributeValue::Bool(false),
            ),
            AttributeDef::new(
                "ShowInternalStructure",
                "Show Internal Structure",
                AttributeKind::Bool,
                AttributeValue::Bool(false),
            ),
            AttributeDef::new(
                StandardAttrs::LABEL,
                "Label",
                AttributeKind::String,
                AttributeValue::String(String::new()),
            ),
        ])
    }

    fn offset_bounds(&self, attrs: &AttributeSet) -> Bounds {
        let dir = attrs.get_direction(StandardAttrs::FACING, Direction::East);
        Bounds::new(0, -30, (self.pkg.pins as i32) * 10, self.pkg.height)
            .rotate(Direction::East, dir, 0, 0)
    }

    fn ports(&self, attrs: &AttributeSet) -> Vec<Port> {
        let dir = attrs.get_direction(StandardAttrs::FACING, Direction::East);
        let bds = Bounds::new(0, -30, (self.pkg.pins as i32) * 10, self.pkg.height);
        let width = bds.width;
        let height = bds.height;
        let has_pwr = self.has_vcc_gnd(attrs);
        let half = (self.pkg.pins / 2) as i32;

        let mut io_ports = Vec::new();
        let mut gnd_xy = (0, 0);
        let mut vcc_xy = (0, 0);

        for i in 0..self.pkg.pins {
            let p = i + 1;
            let ii = i as i32;
            let (dx, dy) = if ii < half {
                (ii * 20 + 10, height - 30)
            } else {
                (width - (ii - half) * 20 - 10, -30)
            };
            let rotated = Bounds::new(dx, dy, 0, 0).rotate(Direction::East, dir, 0, 0);
            let (rx, ry) = (rotated.x, rotated.y);
            if self.pkg.unused.contains(&p) {
                continue;
            }
            if p == self.pkg.gnd_pin {
                gnd_xy = (rx, ry);
                continue;
            }
            if p == self.pkg.vcc_pin {
                vcc_xy = (rx, ry);
                continue;
            }
            if self.pkg.outputs.contains(&p) {
                io_ports.push(Port::output(rx, ry, 1));
            } else if self.pkg.inouts.contains(&p) {
                io_ports.push(Port::inout(rx, ry, 1));
            } else {
                io_ports.push(Port::input(rx, ry, 1));
            }
        }
        if has_pwr {
            io_ports.push(Port::input(gnd_xy.0, gnd_xy.1, 1));
            io_ports.push(Port::input(vcc_xy.0, vcc_xy.1, 1));
        }
        io_ports
    }

    fn propagate(&self, state: &mut InstanceState<'_>) {
        // Explicit power pins gating when VccGndPorts == true
        if state.attrs.get_bool("VccGndPorts", false) {
            let pwr_base = state.ports.len().saturating_sub(2);
            if state.get_port_value(pwr_base) != Value::FALSE
                || state.get_port_value(pwr_base + 1) != Value::TRUE
            {
                for p in self.pkg.outputs {
                    state.set_port(self.pkg.pin_to_port(*p), Value::UNKNOWN, 1);
                }
                return;
            }
        }

        match self.kind {
            TtlImpl::Quad2Nand => {
                for i in (2..6).step_by(3) {
                    let v = state.get_port_value(i - 1).and(state.get_port_value(i - 2)).not();
                    state.set_port(i, v, 1);
                }
                for i in (6..12).step_by(3) {
                    let v = state.get_port_value(i + 1).and(state.get_port_value(i + 2)).not();
                    state.set_port(i, v, 1);
                }
            }
            TtlImpl::Quad2NandOc => {
                let pairs = [(1u8, 2u8, 3u8), (4, 5, 6), (9, 10, 8), (12, 13, 11)];
                for (a, b, y) in pairs {
                    let hi = self.port_by_pin(state, a) == Value::TRUE
                        && self.port_by_pin(state, b) == Value::TRUE;
                    self.set_by_pin(state, y, if hi { Value::FALSE } else { Value::UNKNOWN }, 1);
                }
            }
            TtlImpl::Quad2NorOut1 => {
                for i in (0..6).step_by(3) {
                    let v = state.get_port_value(i + 1).or(state.get_port_value(i + 2)).not();
                    state.set_port(i, v, 1);
                }
                for i in (8..12).step_by(3) {
                    let v = state.get_port_value(i - 1).or(state.get_port_value(i - 2)).not();
                    state.set_port(i, v, 1);
                }
            }
            TtlImpl::Quad2NorOut3 => {
                for i in (2..6).step_by(3) {
                    let v = state.get_port_value(i - 1).or(state.get_port_value(i - 2)).not();
                    state.set_port(i, v, 1);
                }
                for i in (6..12).step_by(3) {
                    let v = state.get_port_value(i + 1).or(state.get_port_value(i + 2)).not();
                    state.set_port(i, v, 1);
                }
            }
            TtlImpl::Quad2And => {
                for i in (2..6).step_by(3) {
                    state.set_port(i, state.get_port_value(i - 1).and(state.get_port_value(i - 2)), 1);
                }
                for i in (6..12).step_by(3) {
                    state.set_port(i, state.get_port_value(i + 1).and(state.get_port_value(i + 2)), 1);
                }
            }
            TtlImpl::Quad2Or => {
                for i in (2..6).step_by(3) {
                    state.set_port(i, state.get_port_value(i - 1).or(state.get_port_value(i - 2)), 1);
                }
                for i in (6..12).step_by(3) {
                    state.set_port(i, state.get_port_value(i + 1).or(state.get_port_value(i + 2)), 1);
                }
            }
            TtlImpl::Quad2Xor => {
                for i in (2..6).step_by(3) {
                    state.set_port(i, state.get_port_value(i - 1).xor(state.get_port_value(i - 2)), 1);
                }
                for i in (6..12).step_by(3) {
                    state.set_port(i, state.get_port_value(i + 1).xor(state.get_port_value(i + 2)), 1);
                }
            }
            TtlImpl::Quad2Xnor3 => {
                for i in (2..6).step_by(3) {
                    state.set_port(i, state.get_port_value(i - 1).xor(state.get_port_value(i - 2)).not(), 1);
                }
                for i in (6..12).step_by(3) {
                    state.set_port(i, state.get_port_value(i + 1).xor(state.get_port_value(i + 2)).not(), 1);
                }
            }
            TtlImpl::Quad2XnorOc4 => {
                for (a, b, y) in [(0, 1, 2), (4, 5, 3), (6, 7, 8), (10, 11, 9)] {
                    let res = if state.get_port_value(a).xor(state.get_port_value(b)).not() == Value::TRUE {
                        Value::UNKNOWN
                    } else {
                        Value::FALSE
                    };
                    state.set_port(y, res, 1);
                }
            }
            TtlImpl::HexNot => {
                for i in (1..6).step_by(2) {
                    state.set_port(i, state.get_port_value(i - 1).not(), 1);
                }
                for i in (6..12).step_by(2) {
                    state.set_port(i, state.get_port_value(i + 1).not(), 1);
                }
            }
            TtlImpl::HexNotOc => {
                for i in (1..6).step_by(2) {
                    let v = state.get_port_value(i - 1);
                    state.set_port(i, if v == Value::TRUE { Value::FALSE } else if v == Value::FALSE { Value::UNKNOWN } else { Value::ERROR }, 1);
                }
                for i in (6..12).step_by(2) {
                    let v = state.get_port_value(i + 1);
                    state.set_port(i, if v == Value::TRUE { Value::FALSE } else if v == Value::FALSE { Value::UNKNOWN } else { Value::ERROR }, 1);
                }
            }
            TtlImpl::HexBuf => {
                for i in (1..6).step_by(2) {
                    state.set_port(i, state.get_port_value(i - 1), 1);
                }
                for i in (6..12).step_by(2) {
                    state.set_port(i, state.get_port_value(i + 1), 1);
                }
            }
            TtlImpl::Triple3 { and, inv } => {
                let eval = |a: Value, b: Value, c: Value| {
                    let r = if and { a.and(b).and(c) } else { a.or(b).or(c) };
                    if inv { r.not() } else { r }
                };
                state.set_port(5, eval(state.get_port_value(2), state.get_port_value(3), state.get_port_value(4)), 2);
                state.set_port(10, eval(state.get_port_value(0), state.get_port_value(1), state.get_port_value(11)), 2);
                state.set_port(6, eval(state.get_port_value(7), state.get_port_value(8), state.get_port_value(9)), 2);
            }
            TtlImpl::Triple3Or4075 => {
                let or3 = |s: &InstanceState<'_>, a, b, c| s.get_port_value(a).or(s.get_port_value(b)).or(s.get_port_value(c));
                state.set_port(5, or3(state, 2, 3, 4), 1);
                state.set_port(7, or3(state, 0, 1, 6), 1);
                state.set_port(8, or3(state, 9, 10, 11), 1);
            }
            TtlImpl::Dual4 { inv } => {
                let v0 = state.get_port_value(0).and(state.get_port_value(1)).and(state.get_port_value(2)).and(state.get_port_value(3));
                state.set_port(4, if inv { v0.not() } else { v0 }, 3);
                let v1 = state.get_port_value(6).and(state.get_port_value(7)).and(state.get_port_value(8)).and(state.get_port_value(9));
                state.set_port(5, if inv { v1.not() } else { v1 }, 4);
            }
            TtlImpl::Single8Nand => {
                let mut v = state.get_port_value(0);
                for i in [1, 2, 3, 4, 5, 7, 8] {
                    v = v.and(state.get_port_value(i));
                }
                state.set_port(6, v.not(), 1);
            }
            TtlImpl::Aoi7451 => {
                let v1 = state.get_port_value(1).and(state.get_port_value(2));
                let v2 = state.get_port_value(3).and(state.get_port_value(4));
                state.set_port(5, v1.or(v2).not(), 3);
                let u1 = state.get_port_value(0).and(state.get_port_value(9));
                let u2 = state.get_port_value(7).and(state.get_port_value(8));
                state.set_port(6, u1.or(u2).not(), 3);
            }
            TtlImpl::Aoi7454 => {
                let v = state.get_port_value(0).and(state.get_port_value(8))
                    .or(state.get_port_value(1).and(state.get_port_value(2)))
                    .or(state.get_port_value(3).and(state.get_port_value(4)))
                    .or(state.get_port_value(6).and(state.get_port_value(7)));
                state.set_port(5, v.not(), 3);
            }
            TtlImpl::Ao7458 => {
                let a = state.get_port_value(1).and(state.get_port_value(2)).or(state.get_port_value(3).and(state.get_port_value(4)));
                state.set_port(5, a, 5);
                let b = state.get_port_value(0).and(state.get_port_value(11)).and(state.get_port_value(10))
                    .or(state.get_port_value(9).and(state.get_port_value(8)).and(state.get_port_value(7)));
                state.set_port(6, b, 5);
            }
            TtlImpl::Aoi7464 => {
                let v1 = state.get_port_value(1).and(state.get_port_value(2));
                let v2 = state.get_port_value(3).and(state.get_port_value(4)).and(state.get_port_value(5));
                let v3 = state.get_port_value(7).and(state.get_port_value(8));
                let v4 = state.get_port_value(9).and(state.get_port_value(10)).and(state.get_port_value(11)).and(state.get_port_value(0));
                state.set_port(6, v1.or(v2).or(v3).or(v4).not(), 7);
            }
            TtlImpl::Dec42 { mode } => {
                let a = state.get_port_value(13);
                let b = state.get_port_value(12);
                let c = state.get_port_value(11);
                let d = state.get_port_value(10);
                if !(a.is_fully_defined() && b.is_fully_defined() && c.is_fully_defined() && d.is_fully_defined()) {
                    for i in 0..10 { state.set_port(i, Value::UNKNOWN, 1); }
                } else {
                    let code = (if a == Value::TRUE { 1i32 } else { 0 })
                        | (if b == Value::TRUE { 2 } else { 0 })
                        | (if c == Value::TRUE { 4 } else { 0 })
                        | (if d == Value::TRUE { 8 } else { 0 });
                    if mode == 2 {
                        let map = [2i32, 6, 7, 5, 4, 12, 13, 15, 14, 10];
                        for (i, &m) in map.iter().enumerate() {
                            state.set_port(i, if code == m { Value::FALSE } else { Value::TRUE }, 1);
                        }
                    } else {
                        let target = if mode == 1 { code - 3 } else { code };
                        for i in 0..10i32 {
                            state.set_port(i as usize, if target == i { Value::FALSE } else { Value::TRUE }, 1);
                        }
                    }
                }
            }
            TtlImpl::Bcd7Seg47 => {
                let a = state.get_port_value(6) == Value::TRUE;
                let b = state.get_port_value(0) == Value::TRUE;
                let c = state.get_port_value(1) == Value::TRUE;
                let d = state.get_port_value(5) == Value::TRUE;
                let digit = (u8::from(a)) | (u8::from(b) << 1) | (u8::from(c) << 2) | (u8::from(d) << 3);
                let lt = state.get_port_value(2) == Value::FALSE;
                let bi = state.get_port_value(3) == Value::FALSE;
                let rbi = state.get_port_value(4) == Value::FALSE;
                let eff = if bi { 15 } else if lt { 8 } else if rbi && digit == 0 { 15 } else { digit };
                // Active-low 7-segment table (bit 0 = a .. bit 6 = g, 1 = ON = FALSE output)
                const PAT7447: [u8; 16] = [
                    0b011_1111, 0b000_0110, 0b101_1011, 0b100_1111,
                    0b110_0110, 0b110_1101, 0b111_1101, 0b000_0111,
                    0b111_1111, 0b110_1111, 0b101_1000, 0b100_1100,
                    0b110_0010, 0b110_1001, 0b111_1001, 0b000_0000,
                ];
                let mask = PAT7447[eff.min(15) as usize];
                let ports = [11usize, 10, 9, 8, 7, 13, 12]; // a,b,c,d,e,f,g
                for (bit, &p) in ports.iter().enumerate() {
                    let on = ((mask >> bit) & 1) != 0;
                    state.set_port(p, if on { Value::FALSE } else { Value::TRUE }, 1);
                }
                let blank_zero = rbi && digit == 0 && !lt;
                state.set_port(3, if blank_zero { Value::FALSE } else { Value::UNKNOWN }, 1);
            }
            TtlImpl::Comp85 => {
                let bit = |s: &InstanceState<'_>, p, sh| if s.get_port_value(p) == Value::TRUE { 1u8 << sh } else { 0u8 };
                let a = bit(state, 8, 0) | bit(state, 10, 1) | bit(state, 11, 2) | bit(state, 13, 3);
                let b = bit(state, 7, 0) | bit(state, 9, 1) | bit(state, 12, 2) | bit(state, 0, 3);
                let (gt, eq, lt) = if a > b {
                    (Value::TRUE, Value::FALSE, Value::FALSE)
                } else if a < b {
                    (Value::FALSE, Value::FALSE, Value::TRUE)
                } else if state.get_port_value(2) == Value::TRUE {
                    (Value::FALSE, Value::TRUE, Value::FALSE)
                } else {
                    let c_lt = state.get_port_value(1) == Value::TRUE;
                    let c_gt = state.get_port_value(3) == Value::TRUE;
                    match (c_lt, c_gt) {
                        (true, true) => (Value::FALSE, Value::FALSE, Value::FALSE),
                        (true, false) => (Value::FALSE, Value::FALSE, Value::TRUE),
                        (false, true) => (Value::TRUE, Value::FALSE, Value::FALSE),
                        (false, false) => (Value::TRUE, Value::FALSE, Value::TRUE),
                    }
                };
                state.set_port(4, gt, 1);
                state.set_port(5, eq, 1);
                state.set_port(6, lt, 1);
            }
            TtlImpl::TrueComp87 => {
                let b_v = state.get_port_value(5);
                let c_v = state.get_port_value(0);
                let ys = [2usize, 4, 6, 8];
                let a_ps = [1usize, 3, 7, 9];
                if b_v == Value::TRUE {
                    for y in ys { state.set_port(y, c_v.not(), 1); }
                } else if b_v == Value::FALSE {
                    if c_v == Value::TRUE {
                        for i in 0..4 { state.set_port(ys[i], state.get_port_value(a_ps[i]), 1); }
                    } else if c_v == Value::FALSE {
                        for i in 0..4 { state.set_port(ys[i], state.get_port_value(a_ps[i]).not(), 1); }
                    } else {
                        for y in ys { state.set_port(y, Value::ERROR, 1); }
                    }
                } else {
                    for y in ys { state.set_port(y, Value::ERROR, 1); }
                }
            }
            TtlImpl::Dec138 => {
                let en = self.port_by_pin(state, 6) == Value::TRUE
                    && self.port_by_pin(state, 4) == Value::FALSE
                    && self.port_by_pin(state, 5) == Value::FALSE;
                let idx = (u8::from(self.port_by_pin(state, 1) == Value::TRUE))
                    | (u8::from(self.port_by_pin(state, 2) == Value::TRUE) << 1)
                    | (u8::from(self.port_by_pin(state, 3) == Value::TRUE) << 2);
                let ys = [15u8, 14, 13, 12, 11, 10, 9, 7];
                for (i, &p) in ys.iter().enumerate() {
                    let v = if en && i as u8 == idx { Value::FALSE } else { Value::TRUE };
                    self.set_by_pin(state, p, v, 1);
                }
            }
            TtlImpl::Dec139 => {
                let dec = |en_pin, a_pin, b_pin, ys: [u8; 4], st: &mut InstanceState<'_>| {
                    let en = self.port_by_pin(st, en_pin) == Value::FALSE;
                    let idx = (u8::from(self.port_by_pin(st, a_pin) == Value::TRUE))
                        | (u8::from(self.port_by_pin(st, b_pin) == Value::TRUE) << 1);
                    for (i, &p) in ys.iter().enumerate() {
                        self.set_by_pin(st, p, if en && i as u8 == idx { Value::FALSE } else { Value::TRUE }, 1);
                    }
                };
                dec(1, 2, 3, [4, 5, 6, 7], state);
                dec(15, 14, 13, [12, 11, 10, 9], state);
            }
            TtlImpl::Pri148 => {
                let in_pins = [10u8, 11, 12, 13, 1, 2, 3, 4];
                let ei = self.port_by_pin(state, 5) == Value::FALSE;
                let mut code: Option<u8> = None;
                if ei {
                    for idx in (0..8u8).rev() {
                        if self.port_by_pin(state, in_pins[idx as usize]) == Value::FALSE {
                            code = Some(idx);
                            break;
                        }
                    }
                }
                let set_inv = |st: &mut InstanceState<'_>, p, active: bool| {
                    self.set_by_pin(st, p, if active { Value::FALSE } else { Value::TRUE }, 1);
                };
                match code {
                    Some(c) => {
                        set_inv(state, 9, (c & 1) != 0);
                        set_inv(state, 7, (c & 2) != 0);
                        set_inv(state, 6, (c & 4) != 0);
                        set_inv(state, 14, true);  // GS asserted low
                        set_inv(state, 15, false); // EO deasserted high
                    }
                    None => {
                        set_inv(state, 9, false);
                        set_inv(state, 7, false);
                        set_inv(state, 6, false);
                        set_inv(state, 14, false);
                        set_inv(state, 15, ei);
                    }
                }
            }
            TtlImpl::Mux151 => {
                let ds = [4u8, 3, 2, 1, 15, 14, 13, 12];
                let sel = (usize::from(self.port_by_pin(state, 11) == Value::TRUE))
                    | (usize::from(self.port_by_pin(state, 10) == Value::TRUE) << 1)
                    | (usize::from(self.port_by_pin(state, 9) == Value::TRUE) << 2);
                let g = self.port_by_pin(state, 7) == Value::TRUE;
                let d_bit = self.port_by_pin(state, ds[sel]) == Value::TRUE;
                self.set_by_pin(state, 5, if !g && d_bit { Value::TRUE } else { Value::FALSE }, 1);
                self.set_by_pin(state, 6, if g || !d_bit { Value::TRUE } else { Value::FALSE }, 1);
            }
            TtlImpl::Mux153 => {
                let sel = (usize::from(self.port_by_pin(state, 14) == Value::TRUE))
                    | (usize::from(self.port_by_pin(state, 2) == Value::TRUE) << 1);
                let d1 = [6u8, 5, 4, 3];
                let d2 = [10u8, 11, 12, 13];
                let y1 = self.port_by_pin(state, 1) != Value::TRUE && self.port_by_pin(state, d1[sel]) == Value::TRUE;
                let y2 = self.port_by_pin(state, 15) != Value::TRUE && self.port_by_pin(state, d2[sel]) == Value::TRUE;
                self.set_by_pin(state, 7, if y1 { Value::TRUE } else { Value::FALSE }, 1);
                self.set_by_pin(state, 9, if y2 { Value::TRUE } else { Value::FALSE }, 1);
            }
            TtlImpl::Mux157 { inv } => {
                let strobe = self.port_by_pin(state, 15) == Value::TRUE;
                let sel = self.port_by_pin(state, 1) == Value::TRUE;
                for (a, b, y) in [(2u8, 3u8, 4u8), (5, 6, 7), (11, 10, 9), (14, 13, 12)] {
                    let av = self.port_by_pin(state, a) == Value::TRUE;
                    let bv = self.port_by_pin(state, b) == Value::TRUE;
                    let mut out = if strobe { false } else if sel { bv } else { av };
                    if inv { out = !out; }
                    self.set_by_pin(state, y, if out { Value::TRUE } else { Value::FALSE }, 1);
                }
            }
            TtlImpl::Alu181 => {
                let pal = |inputs: &[bool], prods: &[u32]| -> bool {
                    let mut or = false;
                    for &pr in prods {
                        let mut and = true;
                        for j in 0..32 {
                            if (pr & (1 << j)) != 0 {
                                and &= inputs[j];
                                if !and { break; }
                            }
                        }
                        if and { or = true; break; }
                    }
                    !or
                };
                let g = |p| self.port_by_pin(state, p) == Value::TRUE;
                let a = [g(2), g(23), g(21), g(19)];
                let b = [g(1), g(22), g(20), g(18)];
                let bn = [!b[0], !b[1], !b[2], !b[3]];
                let s = [g(6), g(5), g(4), g(3)];
                let ci = g(7);
                let m = g(8);
                let l1: Vec<bool> = a.into_iter().chain(b).chain(bn).chain(s).collect();
                let x = [
                    pal(&l1, &[0x8011, 0x4101]),
                    pal(&l1, &[0x8022, 0x4202]),
                    pal(&l1, &[0x8044, 0x4404]),
                    pal(&l1, &[0x8088, 0x4808]),
                ];
                let y = [
                    pal(&l1, &[0x2100, 0x1010, 0x0001]),
                    pal(&l1, &[0x2200, 0x1020, 0x0002]),
                    pal(&l1, &[0x2400, 0x1040, 0x0004]),
                    pal(&l1, &[0x2800, 0x1080, 0x0008]),
                ];
                let mut l2 = Vec::with_capacity(10);
                l2.extend(x);
                l2.extend(y);
                l2.push(!m);
                l2.push(ci);
                let z = [
                    pal(&l2, &[0x300]),
                    pal(&l2, &[0x301, 0x110]),
                    pal(&l2, &[0x303, 0x112, 0x120]),
                    pal(&l2, &[0x307, 0x116, 0x124, 0x140]),
                ];
                let p_out = pal(&l2, &[0x00f]);
                let g_out = pal(&l2, &[0x080, 0x048, 0x02c, 0x01e]);
                let co = !pal(&l2, &[0x20f]) || !g_out;
                let f: [bool; 4] = std::array::from_fn(|i| x[i] ^ y[i] ^ z[i]);
                let eq = f[0] && f[1] && f[2] && f[3];
                let b2v = |b| if b { Value::TRUE } else { Value::FALSE };
                self.set_by_pin(state, 15, b2v(p_out), 1);
                self.set_by_pin(state, 17, b2v(g_out), 1);
                self.set_by_pin(state, 16, b2v(co), 1);
                self.set_by_pin(state, 14, if eq { Value::UNKNOWN } else { Value::FALSE }, 1);
                for (pin, val) in [(9u8, f[0]), (10, f[1]), (11, f[2]), (13, f[3])] {
                    self.set_by_pin(state, pin, b2v(val), 1);
                }
            }
            TtlImpl::Cla182 => {
                let g = |p| self.port_by_pin(state, p) != Value::TRUE;
                let pv = [g(4), g(2), g(15), g(6)];
                let gv = [g(3), g(1), g(14), g(5)];
                let ci = self.port_by_pin(state, 13) == Value::TRUE;
                let po = pv[3] && pv[2] && pv[1] && pv[0];
                let go = gv[3] || (pv[3] && gv[2]) || (pv[3] && pv[2] && gv[1]) || (pv[3] && pv[2] && pv[1] && gv[0]);
                let cx = gv[0] || (pv[0] && ci);
                let cy = gv[1] || (pv[1] && gv[0]) || (pv[1] && pv[0] && ci);
                let cz = gv[2] || (pv[2] && gv[1]) || (pv[2] && pv[1] && gv[0]) || (pv[2] && pv[1] && pv[0] && ci);
                let b2v = |b| if b { Value::TRUE } else { Value::FALSE };
                self.set_by_pin(state, 7, b2v(!po), 1);
                self.set_by_pin(state, 10, b2v(!go), 1);
                self.set_by_pin(state, 12, b2v(cx), 1);
                self.set_by_pin(state, 11, b2v(cy), 1);
                self.set_by_pin(state, 9, b2v(cz), 1);
            }
            TtlImpl::Mux257 => {
                let oe = self.port_by_pin(state, 15);
                let sel = self.port_by_pin(state, 1);
                for (i0, i1, y) in [(2u8, 3u8, 4u8), (5, 6, 7), (11, 10, 9), (14, 13, 12)] {
                    let s0 = self.port_by_pin(state, i0);
                    let s1 = self.port_by_pin(state, i1);
                    let v = if oe == Value::TRUE {
                        Value::UNKNOWN
                    } else if sel == Value::TRUE {
                        s1
                    } else if sel == Value::FALSE {
                        s0
                    } else if s0 == s1 {
                        s0
                    } else {
                        Value::UNKNOWN
                    };
                    self.set_by_pin(state, y, v, 1);
                }
            }
            TtlImpl::Latch259 => {
                let mr = self.port_by_pin(state, 15);
                let le = self.port_by_pin(state, 14);
                let d_in = self.port_by_pin(state, 13);
                let addr_pins = [1u8, 2, 3];
                let a_vals = [
                    self.port_by_pin(state, addr_pins[0]),
                    self.port_by_pin(state, addr_pins[1]),
                    self.port_by_pin(state, addr_pins[2]),
                ];
                let outs = [4u8, 5, 6, 7, 9, 10, 11, 12];
                let st = state.get_or_init_data(TtlState::default);
                if mr == Value::FALSE && le == Value::TRUE {
                    for i in 0..8 { st.bits[i] = Value::FALSE; }
                } else if le == Value::FALSE && (mr == Value::FALSE || mr == Value::TRUE) {
                    let clear_unselected = mr == Value::FALSE;
                    for i in 0..8 {
                        let idle = if clear_unselected { Value::FALSE } else { st.bits[i] };
                        let excluded = (0..3).any(|p| {
                            let exp_hi = ((i >> p) & 1) == 1;
                            (exp_hi && a_vals[p] == Value::FALSE) || (!exp_hi && a_vals[p] == Value::TRUE)
                        });
                        if excluded {
                            st.bits[i] = idle;
                        } else if a_vals.iter().all(|v| *v == Value::TRUE || *v == Value::FALSE) {
                            st.bits[i] = d_in;
                        } else {
                            st.bits[i] = Value::UNKNOWN;
                        }
                    }
                }
                let copy: Vec<Value> = st.bits[..8].to_vec();
                for (i, &pin) in outs.iter().enumerate() {
                    self.set_by_pin(state, pin, copy[i], 1);
                }
            }
            TtlImpl::Add283 => {
                let b = |p, sh| if state.get_port_value(p) == Value::TRUE { 1u8 << sh } else { 0u8 };
                let av = b(4, 0) | b(2, 1) | b(12, 2) | b(10, 3);
                let bv = b(5, 0) | b(1, 1) | b(13, 2) | b(9, 3);
                let cin = if state.get_port_value(6) == Value::TRUE { 1 } else { 0 };
                let sum = av + bv + cin;
                let out = Value::create_known_u8(5, sum as u64);
                state.set_port(3, out.get(0), 1);
                state.set_port(0, out.get(1), 1);
                state.set_port(11, out.get(2), 1);
                state.set_port(8, out.get(3), 1);
                state.set_port(7, out.get(4), 1);
            }
            TtlImpl::Comp688 => {
                let e = self.port_by_pin(state, 1) == Value::FALSE;
                let ps = [2u8, 4, 6, 8, 11, 13, 15, 17];
                let qs = [3u8, 5, 7, 9, 12, 14, 16, 18];
                let eq = e && (0..8).all(|i| {
                    let pv = self.port_by_pin(state, ps[i]);
                    let qv = self.port_by_pin(state, qs[i]);
                    pv.is_fully_defined() && pv == qv
                });
                self.set_by_pin(state, 19, if eq { Value::FALSE } else { Value::TRUE }, 1);
            }
            TtlImpl::QuadTri125 => {
                for i in (2..6).step_by(3) {
                    let v = if state.get_port_value(i - 2) == Value::TRUE {
                        Value::UNKNOWN
                    } else {
                        state.get_port_value(i - 1)
                    };
                    state.set_port(i, v, 1);
                }
                for i in (6..11).step_by(3) {
                    let v = if state.get_port_value(i + 2) == Value::TRUE {
                        Value::UNKNOWN
                    } else {
                        state.get_port_value(i + 1)
                    };
                    state.set_port(i, v, 1);
                }
            }
            TtlImpl::OctalBuf { ch1_inv, ch2_inv, en1_inv, en2_inv } => {
                let dis1 = state.get_port_value(0) == if en1_inv { Value::TRUE } else { Value::FALSE };
                for &(in_p, out_p) in &[(1, 16), (3, 14), (5, 12), (7, 10)] {
                    let v = if dis1 { Value::UNKNOWN } else if ch1_inv { state.get_port_value(in_p).not() } else { state.get_port_value(in_p) };
                    state.set_port(out_p, v, 1);
                }
                let dis2 = state.get_port_value(17) == if en2_inv { Value::TRUE } else { Value::FALSE };
                for &(in_p, out_p) in &[(9, 8), (11, 6), (13, 4), (15, 2)] {
                    let v = if dis2 { Value::UNKNOWN } else if ch2_inv { state.get_port_value(in_p).not() } else { state.get_port_value(in_p) };
                    state.set_port(out_p, v, 1);
                }
            }
            TtlImpl::Xcvr245 { inv } => {
                let oe_dis = state.get_port_value(17);
                let dir = state.get_port_value(0);
                if oe_dis != Value::FALSE {
                    for p in 1..=16 { state.set_port(p, Value::UNKNOWN, 1); }
                } else if dir == Value::TRUE {
                    for p in 1..=8 { state.set_port(p, Value::UNKNOWN, 1); }
                    for i in 0..8 {
                        let v = state.get_port_value(8 - i);
                        state.set_port(9 + i, if inv { v.not() } else { v }, 1);
                    }
                } else if dir == Value::FALSE {
                    for p in 9..=16 { state.set_port(p, Value::UNKNOWN, 1); }
                    for i in 0..8 {
                        let v = state.get_port_value(16 - i);
                        state.set_port(1 + i, if inv { v.not() } else { v }, 1);
                    }
                } else {
                    for p in 1..=16 { state.set_port(p, Value::UNKNOWN, 1); }
                }
            }
            TtlImpl::HexBuf365 => {
                let en = self.port_by_pin(state, 1) == Value::FALSE && self.port_by_pin(state, 15) == Value::FALSE;
                for (inp, outp) in [(2u8, 3u8), (4, 5), (6, 7), (10, 9), (12, 11), (14, 13)] {
                    let v = if en { self.port_by_pin(state, inp) } else { Value::UNKNOWN };
                    self.set_by_pin(state, outp, v, 1);
                }
            }
            TtlImpl::OctalBuf541 => {
                let en = self.port_by_pin(state, 1) == Value::FALSE && self.port_by_pin(state, 19) == Value::FALSE;
                let ins = [2u8, 3, 4, 5, 6, 7, 8, 9];
                let outs = [18u8, 17, 16, 15, 14, 13, 12, 11];
                for i in 0..8 {
                    let v = if en { self.port_by_pin(state, ins[i]) } else { Value::UNKNOWN };
                    self.set_by_pin(state, outs[i], v, 1);
                }
            }
            TtlImpl::DualDff74 => {
                let trig1 = state.get_port_value(2);
                let trig2 = state.get_port_value(9);
                let c1 = state.get_port_value(0);
                let d1 = state.get_port_value(1);
                let p1 = state.get_port_value(3);
                let c2 = state.get_port_value(11);
                let d2 = state.get_port_value(10);
                let p2 = state.get_port_value(8);
                let st = state.get_or_init_data(TtlState::default);
                let e1 = st.edge_rising(0, trig1);
                let e2 = st.edge_rising(1, trig2);
                let mut step = |idx: usize, clr: Value, pre: Value, e: bool, d: Value| {
                    if clr == Value::FALSE && pre == Value::FALSE {
                        st.bits[idx] = Value::UNKNOWN;
                    } else if clr == Value::FALSE {
                        st.bits[idx] = Value::FALSE;
                    } else if pre == Value::FALSE {
                        st.bits[idx] = Value::TRUE;
                    } else if e {
                        st.bits[idx] = d;
                    }
                };
                step(0, c1, p1, e1, d1);
                step(1, c2, p2, e2, d2);
                let (q1, q2) = (st.bits[0], st.bits[1]);
                state.set_port(4, q1, 8);
                state.set_port(5, q1.not(), 8);
                state.set_port(6, q2.not(), 8);
                state.set_port(7, q2, 8);
            }
            TtlImpl::DualJk76 => {
                let (c1, p1, r1, j1, k1) = (state.get_port_value(0), state.get_port_value(1), state.get_port_value(2), state.get_port_value(3), state.get_port_value(13));
                let (c2, p2, r2, j2, k2) = (state.get_port_value(4), state.get_port_value(5), state.get_port_value(6), state.get_port_value(7), state.get_port_value(10));
                let st = state.get_or_init_data(TtlState::default);
                let e1 = st.edge_falling(0, c1);
                let e2 = st.edge_falling(1, c2);
                let mut jk = |idx: usize, pre: Value, clr: Value, e: bool, j: Value, k: Value| {
                    if pre == Value::FALSE && clr == Value::FALSE { st.bits[idx] = Value::UNKNOWN; }
                    else if pre == Value::FALSE { st.bits[idx] = Value::TRUE; }
                    else if clr == Value::FALSE { st.bits[idx] = Value::FALSE; }
                    else if e {
                        if j == Value::TRUE && k == Value::TRUE { st.bits[idx] = st.bits[idx].not(); }
                        else if j == Value::TRUE && k == Value::FALSE { st.bits[idx] = Value::TRUE; }
                        else if j == Value::FALSE && k == Value::TRUE { st.bits[idx] = Value::FALSE; }
                    }
                };
                jk(0, p1, r1, e1, j1, k1);
                jk(1, p2, r2, e2, j2, k2);
                let (q1, q2) = (st.bits[0], st.bits[1]);
                state.set_port(8, q2.not(), 8);
                state.set_port(9, q2, 8);
                state.set_port(11, q1.not(), 8);
                state.set_port(12, q1, 8);
            }
            TtlImpl::Ctr93 => {
                let cka = state.get_port_value(7);
                let ckb = state.get_port_value(0);
                let r1 = state.get_port_value(1);
                let r2 = state.get_port_value(2);
                let st = state.get_or_init_data(TtlState::default);
                let ea = st.edge_falling(0, cka);
                let eb = st.edge_falling(1, ckb);
                if r1 == Value::TRUE && r2 == Value::TRUE {
                    for i in 0..4 { st.bits[i] = Value::FALSE; }
                } else {
                    if ea { st.bits[0] = st.bits[0].not(); }
                    if eb {
                        let mut carry = Value::TRUE;
                        for i in 1..4 {
                            let old = st.bits[i];
                            st.bits[i] = old.xor(carry);
                            carry = old.and(carry);
                        }
                    }
                }
                let q: Vec<Value> = st.bits[..4].to_vec();
                state.set_port(6, q[0], 4);
                state.set_port(4, q[1], 4);
                state.set_port(3, q[2], 4);
                state.set_port(5, q[3], 4);
            }
            TtlImpl::DualJk107 => {
                let (j1, k1, cp1, r1) = (state.get_port_value(0), state.get_port_value(3), state.get_port_value(10), state.get_port_value(11));
                let (j2, k2, cp2, r2) = (state.get_port_value(6), state.get_port_value(9), state.get_port_value(7), state.get_port_value(8));
                let st = state.get_or_init_data(TtlState::default);
                let e1 = st.edge_falling(0, cp1);
                let e2 = st.edge_falling(1, cp2);
                let mut step = |idx: usize, rst: Value, e: bool, j: Value, k: Value| {
                    if rst == Value::FALSE { st.bits[idx] = Value::FALSE; }
                    else if e {
                        if j == Value::TRUE && k == Value::TRUE { st.bits[idx] = st.bits[idx].not(); }
                        else if j == Value::TRUE && k == Value::FALSE { st.bits[idx] = Value::TRUE; }
                        else if j == Value::FALSE && k == Value::TRUE { st.bits[idx] = Value::FALSE; }
                    }
                };
                step(0, r1, e1, j1, k1);
                step(1, r2, e2, j2, k2);
                let (q1, q2) = (st.bits[0], st.bits[1]);
                state.set_port(2, q1, 8);
                state.set_port(1, q1.not(), 8);
                state.set_port(4, q2, 8);
                state.set_port(5, q2.not(), 8);
            }
            TtlImpl::DualMono123 => {
                let tick = state.sim_tick;
                let halves = [(0usize, 1usize, 2usize, 9usize, 3usize), (5, 6, 7, 4, 8)];
                let inputs: Vec<_> = halves
                    .iter()
                    .map(|&(pa, pb, pr, pq, pqb)| {
                        (
                            state.get_port_value(pa),
                            state.get_port_value(pb),
                            state.get_port_value(pr),
                            pq,
                            pqb,
                        )
                    })
                    .collect();
                let (dirty, outs) = {
                    let st = state.get_or_init_data(TtlState::default);
                    let mut dirty = false;
                    let mut outs = Vec::with_capacity(2);
                    for (hi, (a, b, r, pq, pqb)) in inputs.into_iter().enumerate() {
                        let (old_a, old_b, old_r, mut active, mut ends) = st.mono[hi];
                        let trig = (old_b == Value::FALSE && b == Value::TRUE && a == Value::FALSE)
                            || (old_a == Value::TRUE && a == Value::FALSE && b == Value::TRUE)
                            || (old_r == Value::FALSE && r == Value::TRUE && a == Value::FALSE && b == Value::TRUE);
                        if r == Value::FALSE {
                            active = false;
                        } else if trig {
                            active = true;
                            ends = tick + 4;
                            dirty = true;
                        } else if active && tick >= ends {
                            active = false;
                        } else if active {
                            dirty = true;
                        }
                        st.mono[hi] = (a, b, r, active, ends);
                        outs.push((pq, pqb, active));
                    }
                    (dirty, outs)
                };
                if dirty {
                    state.mark_dirty();
                }
                for (pq, pqb, active) in outs {
                    state.set_port(pq, if active { Value::TRUE } else { Value::FALSE }, 4);
                    state.set_port(pqb, if active { Value::FALSE } else { Value::TRUE }, 4);
                }
            }
            TtlImpl::Ctr16x { async_clr } => {
                let clk = state.get_port_value(1);
                let clr = state.get_port_value(0);
                let ld = state.get_port_value(7);
                let din = (state.get_port_value(2).value_bits() & 1)
                    | ((state.get_port_value(3).value_bits() & 1) << 1)
                    | ((state.get_port_value(4).value_bits() & 1) << 2)
                    | ((state.get_port_value(5).value_bits() & 1) << 3);
                let enp = state.get_port_value(6);
                let ent = state.get_port_value(8);
                let st = state.get_or_init_data(TtlState::default);
                let trig = st.edge_rising(0, clk);
                if async_clr && clr == Value::FALSE {
                    st.count_u64 = 0;
                } else if trig {
                    if !async_clr && clr == Value::FALSE {
                        st.count_u64 = 0;
                    } else if ld == Value::FALSE {
                        st.count_u64 = din;
                    } else if enp == Value::TRUE && ent == Value::TRUE {
                        st.count_u64 = (st.count_u64 + 1) & 15;
                    }
                }
                let c = st.count_u64;
                state.set_port(12, if (c & 1) != 0 { Value::TRUE } else { Value::FALSE }, 1);
                state.set_port(11, if (c & 2) != 0 { Value::TRUE } else { Value::FALSE }, 1);
                state.set_port(10, if (c & 4) != 0 { Value::TRUE } else { Value::FALSE }, 1);
                state.set_port(9, if (c & 8) != 0 { Value::TRUE } else { Value::FALSE }, 1);
                state.set_port(13, if c == 15 && ent == Value::TRUE { Value::TRUE } else { Value::FALSE }, 1);
            }
            TtlImpl::Sr164 => {
                let (a, b, clk, clr) = (state.get_port_value(0), state.get_port_value(1), state.get_port_value(6), state.get_port_value(7));
                let st = state.get_or_init_data(TtlState::default);
                let trig = st.edge_rising(0, clk);
                if clr == Value::FALSE {
                    st.shift_clear(8);
                } else if trig {
                    let prev_q = [st.shift_get(0), st.shift_get(1), st.shift_get(2), st.shift_get(3), st.shift_get(4), st.shift_get(5), st.shift_get(6)];
                    let s_in = a.and(b);
                    st.shift_push_up(8, s_in);
                    for i in 1..8 { st.shift_set(i, prev_q[i - 1]); }
                }
                let qs = [2usize, 3, 4, 5, 8, 9, 10, 11];
                let out: Vec<Value> = (0..8).map(|i| st.shift_get(i)).collect();
                for (i, &p) in qs.iter().enumerate() { state.set_port(p, out[i], 4); }
            }
            TtlImpl::Sr165 => {
                let sh_ld = state.get_port_value(0);
                let clk = state.get_port_value(1);
                let ih = state.get_port_value(13);
                let ser = state.get_port_value(8);
                let pins = [5usize, 4, 3, 2, 12, 11, 10, 9].map(|p| state.get_port_value(p));
                let st = state.get_or_init_data(TtlState::default);
                let trig = st.edge_rising(0, clk);
                if sh_ld == Value::FALSE {
                    st.shift_clear(8);
                    for v in pins { st.shift_push_down(8, v); }
                } else if trig && ih == Value::FALSE {
                    st.shift_push_down(8, ser);
                }
                let q7 = st.shift_get(0);
                state.set_port(6, q7.not(), 4);
                state.set_port(7, q7, 4);
            }
            TtlImpl::Sr166 => {
                let ser = state.get_port_value(0);
                let ih = state.get_port_value(5);
                let clk = state.get_port_value(6);
                let clr = state.get_port_value(7);
                let sh_ld = state.get_port_value(13);
                let p_vals = [12usize, 10, 9, 8, 4, 3, 2, 1].map(|p| state.get_port_value(p));
                let st = state.get_or_init_data(TtlState::default);
                let trig = st.edge_rising(0, clk);
                if clr == Value::FALSE {
                    st.shift_clear(8);
                } else if trig && ih != Value::TRUE {
                    if sh_ld == Value::FALSE {
                        st.shift_clear(8);
                        for v in p_vals { st.shift_push_down(8, v); }
                    } else if sh_ld == Value::TRUE {
                        st.shift_push_down(8, ser);
                    }
                }
                let q7 = st.shift_get(0);
                state.set_port(11, q7, 4);
            }
            TtlImpl::Reg173 => {
                let clk = self.port_by_pin(state, 7);
                let clr = self.port_by_pin(state, 15);
                let g1 = self.port_by_pin(state, 9);
                let g2 = self.port_by_pin(state, 10);
                let m = self.port_by_pin(state, 1);
                let n = self.port_by_pin(state, 2);
                let ds = [11u8, 12, 13, 14].map(|p| self.port_by_pin(state, p));
                let st = state.get_or_init_data(TtlState::default);
                let trig = st.edge_rising(0, clk);
                if clr == Value::TRUE {
                    for i in 0..4 { st.bits[i] = Value::FALSE; }
                } else if g1 == Value::FALSE && g2 == Value::FALSE && trig {
                    for i in 0..4 { st.bits[i] = ds[i]; }
                }
                let en = m == Value::FALSE && n == Value::FALSE;
                let vals: Vec<Value> = st.bits[..4].to_vec();
                for (i, pin) in [6u8, 5, 4, 3].into_iter().enumerate() {
                    self.set_by_pin(state, pin, if en { vals[i] } else { Value::UNKNOWN }, 1);
                }
            }
            TtlImpl::QuadDff175 => {
                let clr = state.get_port_value(0);
                let clk = state.get_port_value(7);
                let ds = [3usize, 4, 10, 11].map(|p| state.get_port_value(p));
                let st = state.get_or_init_data(TtlState::default);
                let trig = st.edge_rising(0, clk);
                if clr == Value::FALSE {
                    for i in 0..4 { st.bits[i] = Value::FALSE; }
                } else if trig {
                    for i in 0..4 { st.bits[i] = ds[i]; }
                }
                let vals: Vec<Value> = st.bits[..4].to_vec();
                for (idx, (qp, nqp)) in [(1usize, 2usize), (6, 5), (8, 9), (13, 12)].into_iter().enumerate() {
                    state.set_port(qp, vals[idx], 8);
                    state.set_port(nqp, vals[idx].not(), 8);
                }
            }
            TtlImpl::Ctr190 => {
                let cp = self.port_by_pin(state, 14);
                let pl = self.port_by_pin(state, 11);
                let ce = self.port_by_pin(state, 4);
                let du = self.port_by_pin(state, 5) == Value::TRUE;
                let din = (u64::from(self.port_by_pin(state, 15) == Value::TRUE))
                    | (u64::from(self.port_by_pin(state, 1) == Value::TRUE) << 1)
                    | (u64::from(self.port_by_pin(state, 10) == Value::TRUE) << 2)
                    | (u64::from(self.port_by_pin(state, 9) == Value::TRUE) << 3);
                const UP: [u64; 16] = [1, 2, 3, 4, 5, 6, 7, 8, 9, 0, 9, 4, 9, 0, 9, 0];
                const DN: [u64; 16] = [9, 0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 3, 4, 5, 6];
                let st = state.get_or_init_data(TtlState::default);
                let trig = st.edge_rising(0, cp);
                if pl == Value::FALSE {
                    st.count_u64 = din & 15;
                } else if trig && ce == Value::FALSE {
                    st.count_u64 = if du { DN } else { UP }[(st.count_u64 & 15) as usize];
                }
                let c = st.count_u64;
                let tc = if du { c == 0 } else { c == 9 };
                let rc = !(tc && ce == Value::FALSE && cp == Value::FALSE);
                for (bit, pin) in [3u8, 2, 6, 7].into_iter().enumerate() {
                    self.set_by_pin(state, pin, if ((c >> bit) & 1) != 0 { Value::TRUE } else { Value::FALSE }, 1);
                }
                self.set_by_pin(state, 12, if tc { Value::TRUE } else { Value::FALSE }, 1);
                self.set_by_pin(state, 13, if rc { Value::TRUE } else { Value::FALSE }, 1);
            }
            TtlImpl::UpDown19x { max_val } => {
                let clr = state.get_port_value(12);
                let ld = state.get_port_value(9);
                let dn = state.get_port_value(3);
                let up = state.get_port_value(4);
                let din = (state.get_port_value(13).value_bits() & 1)
                    | ((state.get_port_value(0).value_bits() & 1) << 1)
                    | ((state.get_port_value(8).value_bits() & 1) << 2)
                    | ((state.get_port_value(7).value_bits() & 1) << 3);
                let st = state.get_or_init_data(TtlState::default);
                let prev_dn = st.clks[0];
                let prev_up = st.clks[1];
                st.clks[0] = dn;
                st.clks[1] = up;
                let dn_fall = prev_dn == Value::TRUE && dn == Value::FALSE;
                let dn_rise = prev_dn == Value::FALSE && dn == Value::TRUE;
                let up_fall = prev_up == Value::TRUE && up == Value::FALSE;
                let up_rise = prev_up == Value::FALSE && up == Value::TRUE;
                let dn_hi = prev_dn == Value::TRUE && dn == Value::TRUE;
                let up_hi = prev_up == Value::TRUE && up == Value::TRUE;
                let mut carry = Value::TRUE;
                let mut borrow = Value::TRUE;
                if clr == Value::TRUE {
                    st.count_u64 = 0;
                } else if ld == Value::FALSE {
                    st.count_u64 = if din > max_val { 0 } else { din };
                } else if dn_rise && up_hi {
                    st.count_u64 = if st.count_u64 == 0 { max_val } else { st.count_u64 - 1 };
                } else if up_rise && dn_hi {
                    st.count_u64 = if st.count_u64 >= max_val { 0 } else { st.count_u64 + 1 };
                } else if up_fall && dn_hi {
                    if st.count_u64 == max_val { carry = Value::FALSE; }
                } else if dn_fall && up_hi {
                    if st.count_u64 == 0 { borrow = Value::FALSE; }
                } else {
                    carry = st.carry;
                    borrow = st.borrow;
                }
                st.carry = carry;
                st.borrow = borrow;
                let c = st.count_u64;
                state.set_port(2, if (c & 1) != 0 { Value::TRUE } else { Value::FALSE }, 1);
                state.set_port(1, if (c & 2) != 0 { Value::TRUE } else { Value::FALSE }, 1);
                state.set_port(5, if (c & 4) != 0 { Value::TRUE } else { Value::FALSE }, 1);
                state.set_port(6, if (c & 8) != 0 { Value::TRUE } else { Value::FALSE }, 1);
                state.set_port(10, carry, 1);
                state.set_port(11, borrow, 1);
            }
            TtlImpl::Sr194 => {
                let clr = self.port_by_pin(state, 1);
                let clk = self.port_by_pin(state, 11);
                let s0 = self.port_by_pin(state, 9) == Value::TRUE;
                let s1 = self.port_by_pin(state, 10) == Value::TRUE;
                let sr = self.port_by_pin(state, 2);
                let sl = self.port_by_pin(state, 7);
                let ds = [6u8, 5, 4, 3].map(|p| self.port_by_pin(state, p));
                let st = state.get_or_init_data(TtlState::default);
                let trig = st.edge_rising(0, clk);
                if clr == Value::FALSE {
                    st.shift_clear(4);
                } else if trig {
                    match (s1, s0) {
                        (true, true) => { st.shift_clear(4); for (i, v) in ds.into_iter().enumerate() { st.shift_set(i, v); } }
                        (true, false) => st.shift_push_up(4, sl),
                        (false, true) => st.shift_push_down(4, sr),
                        (false, false) => {}
                    }
                }
                let qs = [12u8, 13, 14, 15]; // QD..QA
                let out: Vec<Value> = (0..4).map(|i| st.shift_get(i)).collect();
                for (i, pin) in qs.into_iter().enumerate() { self.set_by_pin(state, pin, out[i], 1); }
            }
            TtlImpl::OctalFlop { has_we } => {
                let p0 = state.get_port_value(0);
                let clk = state.get_port_value(9);
                let ds = [2usize, 3, 6, 7, 11, 12, 15, 16].map(|p| state.get_port_value(p));
                let st = state.get_or_init_data(TtlState::default);
                let trig = st.edge_rising(0, clk);
                if !has_we && p0 == Value::FALSE {
                    for i in 0..8 { st.bits[i] = Value::FALSE; }
                } else if trig && (!has_we || p0 == Value::FALSE) {
                    for i in 0..8 { st.bits[i] = ds[i]; }
                }
                let copy: Vec<Value> = st.bits[..8].to_vec();
                for (i, qp) in [1usize, 4, 5, 8, 10, 13, 14, 17].into_iter().enumerate() {
                    state.set_port(qp, copy[i], 8);
                }
            }
            TtlImpl::Sr299 => {
                let s0 = self.port_by_pin(state, 1);
                let s1 = self.port_by_pin(state, 19);
                let oe1 = self.port_by_pin(state, 2);
                let oe2 = self.port_by_pin(state, 3);
                let clr = self.port_by_pin(state, 9);
                let clk = self.port_by_pin(state, 12);
                let sr = self.port_by_pin(state, 11);
                let sl = self.port_by_pin(state, 18);
                let io_pins = [16u8, 4, 15, 5, 14, 6, 13, 7]; // IOH..IOA matching Java DATA
                let io_vals = io_pins.map(|p| self.port_by_pin(state, p));
                let st = state.get_or_init_data(TtlState::default);
                let trig = st.edge_rising(0, clk);
                if clr == Value::FALSE {
                    st.shift_clear(8);
                } else if trig {
                    match (s1 == Value::TRUE, s0 == Value::TRUE) {
                        (true, true) => { st.shift_clear(8); for (i, v) in io_vals.into_iter().enumerate() { st.shift_set(i, v); } }
                        (true, false) => st.shift_push_up(8, sl),
                        (false, true) => st.shift_push_down(8, sr),
                        (false, false) => {}
                    }
                }
                let out: Vec<Value> = (0..8).map(|i| st.shift_get(i)).collect();
                self.set_by_pin(state, 8, out[7], 1);
                self.set_by_pin(state, 17, out[0], 1);
                let out_en = oe1 == Value::FALSE && oe2 == Value::FALSE && (s0 == Value::FALSE || s1 == Value::FALSE);
                for (i, pin) in io_pins.into_iter().enumerate() {
                    self.set_by_pin(state, pin, if out_en { out[i] } else { Value::UNKNOWN }, 1);
                }
            }
            TtlImpl::OctalFlop374 => {
                let noe = state.get_port_value(0);
                let clk = state.get_port_value(9);
                let ds = [2usize, 3, 6, 7, 11, 12, 15, 16].map(|p| state.get_port_value(p));
                let st = state.get_or_init_data(TtlState::default);
                if st.edge_rising(0, clk) {
                    for i in 0..8 { st.bits[i] = ds[i]; }
                }
                let en = noe == Value::FALSE;
                let copy: Vec<Value> = st.bits[..8].to_vec();
                for (i, qp) in [1usize, 4, 5, 8, 10, 13, 14, 17].into_iter().enumerate() {
                    state.set_port(qp, if en { copy[i] } else { Value::UNKNOWN }, 1);
                }
            }
            TtlImpl::Alu381 => {
                let pal = |inputs: &[bool], prods: &[u32]| -> bool {
                    let mut or = false;
                    for &pr in prods {
                        let mut and = true;
                        for j in 0..32 {
                            if (pr & (1 << j)) != 0 {
                                and &= inputs[j];
                                if !and { break; }
                            }
                        }
                        if and { or = true; break; }
                    }
                    !or
                };
                let g = |p| self.port_by_pin(state, p) == Value::TRUE;
                let s = [g(5), g(6), g(7)];
                let a = [g(3), g(1), g(19), g(17)];
                let b = [g(4), g(2), g(18), g(16)];
                let an = [!a[0], !a[1], !a[2], !a[3]];
                let bn = [!b[0], !b[1], !b[2], !b[3]];
                let ci = g(15);
                let u = s[0] || s[1];
                let v = s[1] || s[2];
                let w = s[0] || !s[1];
                let x = !(s[0] && s[1]) || s[2];
                let y = (s[0] && s[1]) || !s[2];
                let z = !s[2] && u;
                let l1: Vec<bool> = a.into_iter().chain(an).chain(b).chain(bn).chain([y, x, w, v, u]).collect();
                let j = [
                    pal(&l1, &[0xc1010, 0x161001, 0xa0110]),
                    pal(&l1, &[0xc2020, 0x162002, 0xa0220]),
                    pal(&l1, &[0xc4040, 0x164004, 0xa0440]),
                    pal(&l1, &[0xc8080, 0x168008, 0xa0880]),
                ];
                let k = [
                    pal(&l1, &[0x131010, 0xc1001, 0xc0110, 0x120101]),
                    pal(&l1, &[0x132020, 0xc2002, 0xc0220, 0x120202]),
                    pal(&l1, &[0x134040, 0xc4004, 0xc0440, 0x120404]),
                    pal(&l1, &[0x138080, 0xc8008, 0xc0880, 0x120808]),
                ];
                let mut l2 = Vec::with_capacity(10);
                l2.extend(j);
                l2.extend(k);
                l2.push(z);
                l2.push(ci);
                let lv = [
                    pal(&l2, &[0x300]),
                    pal(&l2, &[0x301, 0x111]),
                    pal(&l2, &[0x303, 0x113, 0x122]),
                    pal(&l2, &[0x307, 0x117, 0x126, 0x144]),
                ];
                let b2v = |bv| if bv { Value::TRUE } else { Value::FALSE };
                self.set_by_pin(state, 14, b2v(pal(&l2, &[0x00f])), 1);
                self.set_by_pin(state, 13, b2v(pal(&l2, &[0x088, 0x04c, 0x02e, 0x01f])), 1);
                for (i, pin) in [8u8, 9, 11, 12].into_iter().enumerate() {
                    self.set_by_pin(state, pin, b2v(lv[i] ^ k[i]), 1);
                }
            }
            TtlImpl::DualCtr390 => {
                let halves = [(0usize, 3usize, 1usize, 2usize, 4usize, 5usize, 6usize), (13, 10, 12, 11, 9, 8, 7)];
                let inputs: Vec<_> = halves
                    .iter()
                    .map(|&(cp0, cp1, mr, q0, q1, q2, q3)| {
                        (
                            state.get_port_value(cp0),
                            state.get_port_value(cp1),
                            state.get_port_value(mr) == Value::TRUE,
                            q0,
                            q1,
                            q2,
                            q3,
                        )
                    })
                    .collect();
                let results: Vec<_> = {
                    let st = state.get_or_init_data(TtlState::default);
                    inputs
                        .into_iter()
                        .enumerate()
                        .map(|(h, (v_cp0, v_cp1, rst, q0, q1, q2, q3))| {
                            let c0 = st.edge_falling(h * 2, v_cp0);
                            let c1 = st.edge_falling(h * 2 + 1, v_cp1);
                            let base = h * 4;
                            if rst {
                                for b in 0..4 {
                                    st.bits[base + b] = Value::FALSE;
                                }
                            } else {
                                if c0 {
                                    st.bits[base] = st.bits[base].not();
                                }
                                if c1 {
                                    let cur = (usize::from(st.bits[base + 1] == Value::TRUE))
                                        | (usize::from(st.bits[base + 2] == Value::TRUE) << 1)
                                        | (usize::from(st.bits[base + 3] == Value::TRUE) << 2);
                                    let nxt = match cur {
                                        0 => 1,
                                        1 => 2,
                                        2 => 3,
                                        3 => 4,
                                        _ => 0,
                                    };
                                    st.bits[base + 1] = if (nxt & 1) != 0 { Value::TRUE } else { Value::FALSE };
                                    st.bits[base + 2] = if (nxt & 2) != 0 { Value::TRUE } else { Value::FALSE };
                                    st.bits[base + 3] = if (nxt & 4) != 0 { Value::TRUE } else { Value::FALSE };
                                }
                            }
                            let outs = [st.bits[base], st.bits[base + 1], st.bits[base + 2], st.bits[base + 3]];
                            (q0, q1, q2, q3, outs)
                        })
                        .collect()
                };
                for (q0, q1, q2, q3, outs) in results {
                    state.set_port(q0, outs[0], 4);
                    state.set_port(q1, outs[1], 4);
                    state.set_port(q2, outs[2], 4);
                    state.set_port(q3, outs[3], 4);
                }
            }
            TtlImpl::DualCtr393 => {
                let cp = [state.get_port_value(0), state.get_port_value(11)];
                let mr = [state.get_port_value(1) == Value::TRUE, state.get_port_value(10) == Value::TRUE];
                let st = state.get_or_init_data(TtlState::default);
                for h in 0..2usize {
                    let clk = st.edge_falling(h, cp[h]);
                    let shift = h * 4;
                    let mut v = (st.count_u64 >> shift) & 15;
                    if mr[h] { v = 0; } else if clk { v = (v + 1) & 15; }
                    st.count_u64 = (st.count_u64 & !(15u64 << shift)) | (v << shift);
                }
                let outs = [(2usize, 0usize), (3, 1), (4, 2), (5, 3), (9, 4), (8, 5), (7, 6), (6, 7)];
                let c = st.count_u64;
                for (port, bit) in outs {
                    state.set_port(port, if ((c >> bit) & 1) != 0 { Value::TRUE } else { Value::FALSE }, 4);
                }
            }
            TtlImpl::Sr594 => {
                let ser = self.port_by_pin(state, 14);
                let srclk = self.port_by_pin(state, 11);
                let rclk = self.port_by_pin(state, 12);
                let srclr = self.port_by_pin(state, 10) == Value::FALSE;
                let rclr = self.port_by_pin(state, 13) == Value::FALSE;
                let st = state.get_or_init_data(TtlState::default);
                let se = st.edge_rising(0, srclk);
                let re = st.edge_rising(1, rclk);
                let pre_shift = st.shift.clone();
                if srclr { st.shift.fill(Value::FALSE); }
                else if se {
                    for i in (1..8).rev() { st.shift[i] = st.shift[i - 1]; }
                    st.shift[0] = ser;
                }
                if rclr { st.storage.fill(Value::FALSE); }
                else if re {
                    st.storage = if se && !srclr { pre_shift } else { st.shift.clone() };
                }
                let qhp = st.shift[7];
                let outs: Vec<Value> = st.storage.clone();
                for (i, pin) in [15u8, 1, 2, 3, 4, 5, 6, 7].into_iter().enumerate() {
                    self.set_by_pin(state, pin, outs[i], 1);
                }
                self.set_by_pin(state, 9, qhp, 1);
            }
            TtlImpl::Sr595 => {
                let ser = self.port_by_pin(state, 14);
                let srclk = self.port_by_pin(state, 11);
                let rclk = self.port_by_pin(state, 12);
                let srclr = self.port_by_pin(state, 10) == Value::FALSE;
                let oe = self.port_by_pin(state, 13) == Value::FALSE;
                let st = state.get_or_init_data(TtlState::default);
                let se = st.edge_rising(0, srclk);
                let re = st.edge_rising(1, rclk);
                let pre_shift = st.shift.clone();
                if srclr { st.shift.fill(Value::FALSE); }
                else if se {
                    for i in (1..8).rev() { st.shift[i] = st.shift[i - 1]; }
                    st.shift[0] = ser;
                }
                if re {
                    st.storage = if se && !srclr { pre_shift } else { st.shift.clone() };
                }
                let qhp = st.shift[7];
                let outs: Vec<Value> = st.storage.clone();
                for (i, pin) in [15u8, 1, 2, 3, 4, 5, 6, 7].into_iter().enumerate() {
                    self.set_by_pin(state, pin, if oe { outs[i] } else { Value::UNKNOWN }, 1);
                }
                self.set_by_pin(state, 9, qhp, 1);
            }
            TtlImpl::RegFile670 => {
                let d1 = self.port_by_pin(state, 15);
                let d2 = self.port_by_pin(state, 1);
                let d3 = self.port_by_pin(state, 2);
                let d4 = self.port_by_pin(state, 3);
                let wa = (usize::from(self.port_by_pin(state, 13) == Value::TRUE) << 1)
                    | usize::from(self.port_by_pin(state, 14) == Value::TRUE);
                let ra = (usize::from(self.port_by_pin(state, 4) == Value::TRUE) << 1)
                    | usize::from(self.port_by_pin(state, 5) == Value::TRUE);
                let nwe = self.port_by_pin(state, 12);
                let noe = self.port_by_pin(state, 11) == Value::FALSE;
                let st = state.get_or_init_data(TtlState::default);
                if nwe == Value::FALSE {
                    let base = wa * 4;
                    st.bits[base] = d1;
                    st.bits[base + 1] = d2;
                    st.bits[base + 2] = d3;
                    st.bits[base + 3] = d4;
                }
                let rbase = ra * 4;
                let out: [Value; 4] = [st.bits[rbase], st.bits[rbase + 1], st.bits[rbase + 2], st.bits[rbase + 3]];
                for (i, pin) in [10u8, 9, 7, 6].into_iter().enumerate() {
                    self.set_by_pin(state, pin, if noe { out[i] } else { Value::UNKNOWN }, 1);
                }
            }
            TtlImpl::Decade4017 => {
                let cp0 = state.get_port_value(12);
                let cp1 = state.get_port_value(11);
                let mr = state.get_port_value(13);
                let st = state.get_or_init_data(TtlState::default);
                let e0 = st.edge_rising(0, cp0);
                let e1 = st.edge_falling(1, cp1);
                if mr == Value::TRUE {
                    st.count_u64 = 0;
                } else if (e0 && cp1 == Value::FALSE) || (e1 && cp0 == Value::TRUE) {
                    st.count_u64 = (st.count_u64 + 1) % 10;
                }
                let step = st.count_u64 as usize;
                let dec_ports = [2usize, 1, 3, 6, 8, 0, 4, 5, 7, 9];
                for (i, &p) in dec_ports.iter().enumerate() {
                    state.set_port(p, if i == step { Value::TRUE } else { Value::FALSE }, 4);
                }
                state.set_port(10, if step < 5 { Value::TRUE } else { Value::FALSE }, 4);
            }
            TtlImpl::Ctr4060 => {
                let rs = state.get_port_value(7);
                let mr = state.get_port_value(8);
                let st = state.get_or_init_data(TtlState::default);
                let clk = st.edge_falling(0, rs);
                if mr == Value::TRUE {
                    st.count_u64 = 0;
                } else if clk {
                    st.count_u64 = (st.count_u64 + 1) & ((1 << 14) - 1);
                }
                let c = st.count_u64;
                for (port, stage_bit) in [(0usize, 11usize), (1, 12), (2, 13), (3, 5), (4, 4), (5, 6), (6, 3), (9, 8), (10, 7), (11, 9)] {
                    state.set_port(port, if ((c >> stage_bit) & 1) != 0 { Value::TRUE } else { Value::FALSE }, 4);
                }
            }
            TtlImpl::Sr4094 => {
                let str_pin = self.port_by_pin(state, 1);
                let d_in = self.port_by_pin(state, 2);
                let cp = self.port_by_pin(state, 3);
                let oe = self.port_by_pin(state, 15) == Value::TRUE;
                let st = state.get_or_init_data(TtlState::default);
                let prev = st.clks[0];
                st.clks[0] = cp;
                let rising = prev == Value::FALSE && cp == Value::TRUE;
                let falling = prev == Value::TRUE && cp == Value::FALSE;
                if rising {
                    for i in (1..8).rev() { st.shift[i] = st.shift[i - 1]; }
                    st.shift[0] = d_in;
                }
                if falling {
                    st.qs2 = st.shift[7];
                }
                if str_pin == Value::TRUE {
                    st.storage = st.shift.clone();
                }
                let qs1 = st.shift[7];
                let qs2 = st.qs2;
                let storage = st.storage.clone();
                for (i, pin) in [4u8, 5, 6, 7, 14, 13, 12, 11].into_iter().enumerate() {
                    self.set_by_pin(state, pin, if oe { storage[i] } else { Value::UNKNOWN }, 1);
                }
                self.set_by_pin(state, 9, qs1, 1);
                self.set_by_pin(state, 10, qs2, 1);
            }
        }
    }

    fn paint(&self, ctx: &PaintContext<'_>, cmds: &mut Vec<ShapeCmd>) {
        let bds = self.offset_bounds(ctx.attrs);
        let x = ctx.location.x as f32 + bds.x as f32;
        let y = ctx.location.y as f32 + bds.y as f32;
        cmds.push(ShapeCmd::Rect {
            x,
            y,
            w: bds.width as f32,
            h: bds.height as f32,
            fill: Some(Color::rgb(245, 245, 245)),
            stroke: Some((ctx.stroke_color, 1.8)),
            radius: 2.0,
        });
        cmds.push(ShapeCmd::Text {
            x: x + bds.width as f32 * 0.5,
            y: y + bds.height as f32 * 0.5,
            text: self.pkg.id.to_string(),
            font: FontSpec::default(),
            color: ctx.stroke_color,
            h_align: 0,
            v_align: 0,
        });
    }
}

pub fn register_ttl_library(reg: &mut FactoryRegistry) {
    let chips: &[(DipPkgSpec, TtlImpl)] = &[
        (DipPkgSpec::std14("7400", &[3, 6, 8, 11]), TtlImpl::Quad2Nand),
        (DipPkgSpec::std14("7402", &[1, 4, 10, 13]), TtlImpl::Quad2NorOut1),
        (DipPkgSpec::std14("7404", &[2, 4, 6, 8, 10, 12]), TtlImpl::HexNot),
        (DipPkgSpec::std14("7405", &[2, 4, 6, 8, 10, 12]), TtlImpl::HexNotOc),
        (DipPkgSpec::std14("7408", &[3, 6, 8, 11]), TtlImpl::Quad2And),
        (DipPkgSpec::std14("7410", &[6, 8, 12]), TtlImpl::Triple3 { and: true, inv: true }),
        (DipPkgSpec::std14("7411", &[6, 8, 12]), TtlImpl::Triple3 { and: true, inv: false }),
        (DipPkgSpec { unused: &[3, 11], ..DipPkgSpec::std14("7413", &[6, 8]) }, TtlImpl::Dual4 { inv: true }),
        (DipPkgSpec::std14("7414", &[2, 4, 6, 8, 10, 12]), TtlImpl::HexNot),
        (DipPkgSpec { unused: &[3, 11], ..DipPkgSpec::std14("7418", &[6, 8]) }, TtlImpl::Dual4 { inv: true }),
        (DipPkgSpec::std14("7419", &[2, 4, 6, 8, 10, 12]), TtlImpl::HexNot),
        (DipPkgSpec { unused: &[3, 11], ..DipPkgSpec::std14("7420", &[6, 8]) }, TtlImpl::Dual4 { inv: true }),
        (DipPkgSpec { unused: &[3, 11], ..DipPkgSpec::std14("7421", &[6, 8]) }, TtlImpl::Dual4 { inv: false }),
        (DipPkgSpec::std14("7424", &[3, 6, 8, 11]), TtlImpl::Quad2Nand),
        (DipPkgSpec::std14("7427", &[6, 8, 12]), TtlImpl::Triple3 { and: false, inv: true }),
        (DipPkgSpec { unused: &[9, 10, 13], ..DipPkgSpec::std14("7430", &[8]) }, TtlImpl::Single8Nand),
        (DipPkgSpec::std14("7432", &[3, 6, 8, 11]), TtlImpl::Quad2Or),
        (DipPkgSpec::std14("7434", &[2, 4, 6, 8, 10, 12]), TtlImpl::HexBuf),
        (DipPkgSpec::std14("7436", &[3, 6, 8, 11]), TtlImpl::Quad2NorOut3),
        (DipPkgSpec::std14("7438", &[3, 6, 8, 11]), TtlImpl::Quad2NandOc),
        (DipPkgSpec::std16("7442", &[1, 2, 3, 4, 5, 6, 7, 9, 10, 11]), TtlImpl::Dec42 { mode: 0 }),
        (DipPkgSpec::std16("7443", &[1, 2, 3, 4, 5, 6, 7, 9, 10, 11]), TtlImpl::Dec42 { mode: 1 }),
        (DipPkgSpec::std16("7444", &[1, 2, 3, 4, 5, 6, 7, 9, 10, 11]), TtlImpl::Dec42 { mode: 2 }),
        (DipPkgSpec { inouts: &[4], ..DipPkgSpec::std16("7447", &[9, 10, 11, 12, 13, 14, 15]) }, TtlImpl::Bcd7Seg47),
        (DipPkgSpec { unused: &[11, 12], ..DipPkgSpec::std14("7451", &[6, 8]) }, TtlImpl::Aoi7451),
        (DipPkgSpec { unused: &[6, 11, 12], ..DipPkgSpec::std14("7454", &[8]) }, TtlImpl::Aoi7454),
        (DipPkgSpec::std14("7458", &[6, 8]), TtlImpl::Ao7458),
        (DipPkgSpec { height: 70, ..DipPkgSpec::std14("7464", &[8]) }, TtlImpl::Aoi7464),
        (DipPkgSpec::std14("7474", &[5, 6, 8, 9]), TtlImpl::DualDff74),
        (DipPkgSpec { vcc_pin: 5, gnd_pin: 13, ..DipPkgSpec::std16("7476", &[10, 11, 14, 15]) }, TtlImpl::DualJk76),
        (DipPkgSpec::std16("7485", &[5, 6, 7]), TtlImpl::Comp85),
        (DipPkgSpec::std14("7486", &[3, 6, 8, 11]), TtlImpl::Quad2Xor),
        (DipPkgSpec { unused: &[4, 11], ..DipPkgSpec::std14("7487", &[3, 6, 9, 12]) }, TtlImpl::TrueComp87),
        (DipPkgSpec { unused: &[4, 6, 7, 13], vcc_pin: 5, gnd_pin: 10, ..DipPkgSpec::std14("7493", &[8, 9, 11, 12]) }, TtlImpl::Ctr93),
        (DipPkgSpec::std14("74107", &[2, 3, 5, 6]), TtlImpl::DualJk107),
        (DipPkgSpec { unused: &[6, 7, 14, 15], ..DipPkgSpec::std16("74123", &[4, 5, 12, 13]) }, TtlImpl::DualMono123),
        (DipPkgSpec::std14("74125", &[3, 6, 8, 11]), TtlImpl::QuadTri125),
        (DipPkgSpec::std14("74132", &[3, 6, 8, 11]), TtlImpl::Quad2Nand),
        (DipPkgSpec::std16("74138", &[7, 9, 10, 11, 12, 13, 14, 15]), TtlImpl::Dec138),
        (DipPkgSpec::std16("74139", &[4, 5, 6, 7, 9, 10, 11, 12]), TtlImpl::Dec139),
        (DipPkgSpec::std16("74148", &[6, 7, 9, 14, 15]), TtlImpl::Pri148),
        (DipPkgSpec::std16("74151", &[5, 6]), TtlImpl::Mux151),
        (DipPkgSpec { height: 80, ..DipPkgSpec::std16("74153", &[7, 9]) }, TtlImpl::Mux153),
        (DipPkgSpec::std16("74157", &[4, 7, 9, 12]), TtlImpl::Mux157 { inv: false }),
        (DipPkgSpec::std16("74158", &[4, 7, 9, 12]), TtlImpl::Mux157 { inv: true }),
        (DipPkgSpec::std16("74161", &[11, 12, 13, 14, 15]), TtlImpl::Ctr16x { async_clr: true }),
        (DipPkgSpec::std16("74163", &[11, 12, 13, 14, 15]), TtlImpl::Ctr16x { async_clr: false }),
        (DipPkgSpec::std14("74164", &[3, 4, 5, 6, 10, 11, 12, 13]), TtlImpl::Sr164),
        (DipPkgSpec::std16("74165", &[7, 9]), TtlImpl::Sr165),
        (DipPkgSpec::std16("74166", &[13]), TtlImpl::Sr166),
        (DipPkgSpec::std16("74173", &[3, 4, 5, 6]), TtlImpl::Reg173),
        (DipPkgSpec::std16("74175", &[2, 3, 6, 7, 10, 11, 14, 15]), TtlImpl::QuadDff175),
        (DipPkgSpec { pins: 24, vcc_pin: 24, gnd_pin: 12, height: 60, id: "74181", outputs: &[9, 10, 11, 13, 14, 15, 16, 17], unused: &[], inouts: &[] }, TtlImpl::Alu181),
        (DipPkgSpec::std16("74182", &[7, 9, 10, 11, 12]), TtlImpl::Cla182),
        (DipPkgSpec::std16("74190", &[2, 3, 6, 7, 12, 13]), TtlImpl::Ctr190),
        (DipPkgSpec::std16("74192", &[2, 3, 6, 7, 12, 13]), TtlImpl::UpDown19x { max_val: 9 }),
        (DipPkgSpec::std16("74193", &[2, 3, 6, 7, 12, 13]), TtlImpl::UpDown19x { max_val: 15 }),
        (DipPkgSpec::std16("74194", &[12, 13, 14, 15]), TtlImpl::Sr194),
        (DipPkgSpec::std20("74240", &[3, 5, 7, 9, 12, 14, 16, 18]), TtlImpl::OctalBuf { ch1_inv: true, ch2_inv: true, en1_inv: true, en2_inv: true }),
        (DipPkgSpec::std20("74241", &[3, 5, 7, 9, 12, 14, 16, 18]), TtlImpl::OctalBuf { ch1_inv: false, ch2_inv: false, en1_inv: true, en2_inv: false }),
        (DipPkgSpec::std20("74244", &[3, 5, 7, 9, 12, 14, 16, 18]), TtlImpl::OctalBuf { ch1_inv: false, ch2_inv: false, en1_inv: true, en2_inv: true }),
        (DipPkgSpec { inouts: &[2, 3, 4, 5, 6, 7, 8, 9, 11, 12, 13, 14, 15, 16, 17, 18], ..DipPkgSpec::std20("74245", &[]) }, TtlImpl::Xcvr245 { inv: false }),
        (DipPkgSpec::std16("74257", &[4, 7, 9, 12]), TtlImpl::Mux257),
        (DipPkgSpec::std16("74259", &[4, 5, 6, 7, 9, 10, 11, 12]), TtlImpl::Latch259),
        (DipPkgSpec::std14("74266", &[3, 4, 10, 11]), TtlImpl::Quad2XnorOc4),
        (DipPkgSpec { height: 80, ..DipPkgSpec::std20("74273", &[2, 5, 6, 9, 12, 15, 16, 19]) }, TtlImpl::OctalFlop { has_we: false }),
        (DipPkgSpec::std16("74283", &[1, 4, 9, 10, 13]), TtlImpl::Add283),
        (DipPkgSpec { inouts: &[4, 5, 6, 7, 13, 14, 15, 16], ..DipPkgSpec::std20("74299", &[8, 17]) }, TtlImpl::Sr299),
        (DipPkgSpec::std20("74374", &[2, 5, 6, 9, 12, 15, 16, 19]), TtlImpl::OctalFlop374),
        (DipPkgSpec::std16("74365", &[3, 5, 7, 9, 11, 13]), TtlImpl::HexBuf365),
        (DipPkgSpec { height: 80, ..DipPkgSpec::std20("74377", &[2, 5, 6, 9, 12, 15, 16, 19]) }, TtlImpl::OctalFlop { has_we: true }),
        (DipPkgSpec::std20("74381", &[8, 9, 11, 12, 13, 14]), TtlImpl::Alu381),
        (DipPkgSpec::std14("74393", &[3, 4, 5, 6, 8, 9, 10, 11]), TtlImpl::DualCtr393),
        (DipPkgSpec::std16("74390", &[3, 5, 6, 7, 9, 10, 11, 13]), TtlImpl::DualCtr390),
        (DipPkgSpec::std20("74541", &[11, 12, 13, 14, 15, 16, 17, 18]), TtlImpl::OctalBuf541),
        (DipPkgSpec::std16("74594", &[1, 2, 3, 4, 5, 6, 7, 9, 15]), TtlImpl::Sr594),
        (DipPkgSpec::std16("74595", &[1, 2, 3, 4, 5, 6, 7, 9, 15]), TtlImpl::Sr595),
        (DipPkgSpec { inouts: &[2, 3, 4, 5, 6, 7, 8, 9, 11, 12, 13, 14, 15, 16, 17, 18], ..DipPkgSpec::std20("74640", &[]) }, TtlImpl::Xcvr245 { inv: true }),
        (DipPkgSpec::std16("74670", &[6, 7, 9, 10]), TtlImpl::RegFile670),
        (DipPkgSpec::std20("74688", &[19]), TtlImpl::Comp688),
        (DipPkgSpec::std16("744017", &[1, 2, 3, 4, 5, 6, 7, 9, 10, 11, 12]), TtlImpl::Decade4017),
        (DipPkgSpec { unused: &[9, 10], ..DipPkgSpec::std16("744060", &[1, 2, 3, 4, 5, 6, 7, 13, 14, 15]) }, TtlImpl::Ctr4060),
        (DipPkgSpec::std16("744094", &[4, 5, 6, 7, 9, 10, 11, 12, 13, 14]), TtlImpl::Sr4094),
        (DipPkgSpec::std14("744075", &[6, 9, 10]), TtlImpl::Triple3Or4075),
        (DipPkgSpec::std14("747266", &[3, 6, 8, 11]), TtlImpl::Quad2Xnor3),
    ];

    for (pkg, kind) in chips {
        reg.register(Arc::new(TtlFactory {
            pkg: pkg.clone(),
            kind: *kind,
        }));
    }
}
