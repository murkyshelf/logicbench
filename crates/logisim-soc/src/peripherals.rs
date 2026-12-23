use logisim_core::{
    impl_component_state, ComponentFactory, ComponentSpecialKind, InstanceState, PaintContext,
    Port, ShapeCmd, SocBusAccessWidth, SocBusDispatcher, SocBusError, SocBusTransaction,
};
use logisim_data::{
    AttributeDef, AttributeKind, AttributeSet, AttributeValue, BitWidth, Bounds, Color, Direction,
    FontSpec, FontStyle, Location, StandardAttrs, Value,
};
use std::collections::{BTreeMap, HashMap};

// ---------------------------------------------------------------------------
// SocBus
// ---------------------------------------------------------------------------

#[derive(Debug)]
pub struct SocBusFactory;

impl ComponentFactory for SocBusFactory {
    fn library_id(&self) -> &'static str {
        "Soc"
    }
    fn name(&self) -> &'static str {
        "SocBus"
    }
    fn display_name(&self) -> String {
        "SoC Bus".to_string()
    }
    fn special_kind(&self) -> ComponentSpecialKind {
        ComponentSpecialKind::SocBus
    }
    fn default_attributes(&self) -> AttributeSet {
        AttributeSet::new(vec![
            AttributeDef::new(
                StandardAttrs::LABEL,
                "Label",
                AttributeKind::String,
                AttributeValue::String("SocBus".to_string()),
            ),
            AttributeDef::new(
                "SocBusId",
                "Bus ID",
                AttributeKind::String,
                AttributeValue::String("SocBus".to_string()),
            ),
            AttributeDef::new(
                "NrOfTraces",
                "Traces Visible",
                AttributeKind::IntRange { min: 1, max: 32 },
                AttributeValue::Int(8),
            ),
        ])
    }
    fn offset_bounds(&self, _attrs: &AttributeSet) -> Bounds {
        Bounds::new(0, 0, 200, 120)
    }
    fn ports(&self, _attrs: &AttributeSet) -> Vec<Port> {
        vec![]
    }
    fn propagate(&self, _state: &mut InstanceState<'_>) {}
    fn paint(&self, ctx: &PaintContext<'_>, cmds: &mut Vec<ShapeCmd>) {
        let b = self.offset_bounds(ctx.attrs);
        let x = ctx.location.x as f32 + b.x as f32;
        let y = ctx.location.y as f32 + b.y as f32;
        cmds.push(ShapeCmd::Rect {
            x,
            y,
            w: b.width as f32,
            h: b.height as f32,
            fill: Some(Color::rgb(235, 240, 248)),
            stroke: Some((ctx.stroke_color, 2.0)),
            radius: 4.0,
        });
        let label = ctx.attrs.get_str(StandardAttrs::LABEL, "SocBus").to_string();
        cmds.push(ShapeCmd::Text {
            x: x + b.width as f32 / 2.0,
            y: y + 18.0,
            text: label,
            font: FontSpec::new("SansSerif", FontStyle::Bold, 14),
            color: ctx.stroke_color,
            h_align: 0,
            v_align: 0,
        });
    }
}

// ---------------------------------------------------------------------------
// SocMemory
// ---------------------------------------------------------------------------

#[derive(Clone, Debug)]
pub struct SocMemoryState {
    pub data: HashMap<u32, u8>,
}

impl Default for SocMemoryState {
    fn default() -> Self {
        Self {
            data: HashMap::new(),
        }
    }
}

impl_component_state!(SocMemoryState);

impl SocMemoryState {
    pub fn read_byte(&self, offset: u32) -> u8 {
        self.data.get(&offset).copied().unwrap_or(0)
    }

    pub fn write_byte(&mut self, offset: u32, val: u8) {
        self.data.insert(offset, val);
    }

    pub fn read_word(&self, offset: u32) -> u32 {
        u32::from_le_bytes([
            self.read_byte(offset),
            self.read_byte(offset + 1),
            self.read_byte(offset + 2),
            self.read_byte(offset + 3),
        ])
    }

    pub fn write_word(&mut self, offset: u32, val: u32) {
        let b = val.to_le_bytes();
        for (i, &byte) in b.iter().enumerate() {
            self.write_byte(offset + i as u32, byte);
        }
    }
}

#[derive(Debug)]
pub struct SocMemoryFactory;

impl SocMemoryFactory {
    fn range(attrs: &AttributeSet) -> (u32, u32) {
        let start = attrs.get_u64("StartAddress", 0) as u32;
        let bits = attrs.get_width("MemSize", BitWidth::create(16)).width().clamp(10, 26);
        let size = 1u32 << bits;
        (start, size)
    }
}

impl ComponentFactory for SocMemoryFactory {
    fn library_id(&self) -> &'static str {
        "Soc"
    }
    fn name(&self) -> &'static str {
        "Socmem"
    }
    fn display_name(&self) -> String {
        "SoC Memory".to_string()
    }
    fn special_kind(&self) -> ComponentSpecialKind {
        ComponentSpecialKind::SocSlave
    }
    fn default_attributes(&self) -> AttributeSet {
        AttributeSet::new(vec![
            AttributeDef::new(
                "StartAddress",
                "Start Address",
                AttributeKind::HexU32,
                AttributeValue::HexU32(0),
            ),
            AttributeDef::new(
                "MemSize",
                "Size (2^n bytes)",
                AttributeKind::BitWidth { min: 10, max: 26 },
                AttributeValue::BitWidth(BitWidth::create(16)),
            ),
            AttributeDef::new(
                "SocBusSelection",
                "SoC Bus",
                AttributeKind::String,
                AttributeValue::String("SocBus".to_string()),
            ),
            AttributeDef::new(
                StandardAttrs::LABEL,
                "Label",
                AttributeKind::String,
                AttributeValue::String(String::new()),
            ),
        ])
    }
    fn offset_bounds(&self, _attrs: &AttributeSet) -> Bounds {
        Bounds::new(0, 0, 140, 80)
    }
    fn ports(&self, _attrs: &AttributeSet) -> Vec<Port> {
        vec![]
    }
    fn propagate(&self, state: &mut InstanceState<'_>) {
        state.get_or_init_data(SocMemoryState::default);
    }

    fn can_handle_soc_bus_transaction(
        &self,
        _state: Option<&dyn logisim_core::ComponentState>,
        attrs: &AttributeSet,
        trans: &SocBusTransaction,
    ) -> bool {
        let (start, size) = Self::range(attrs);
        let end = start.saturating_add(size - 1);
        trans.address >= start && trans.address <= end
    }

    fn handle_soc_bus_transaction(
        &self,
        state: &mut dyn logisim_core::ComponentState,
        attrs: &AttributeSet,
        trans: &mut SocBusTransaction,
    ) -> bool {
        let Some(mem) = state.as_any_mut().downcast_mut::<SocMemoryState>() else {
            return false;
        };
        let (start, _) = Self::range(attrs);
        let off = trans.address - start;
        match trans.access {
            SocBusAccessWidth::Byte => {
                if trans.is_write {
                    mem.write_byte(off, trans.write_data as u8);
                }
                if trans.is_read {
                    trans.read_data = mem.read_byte(off) as u32;
                }
            }
            SocBusAccessWidth::HalfWord => {
                if (off & 1) != 0 {
                    trans.error = SocBusError::MisalignedAddress;
                    return true;
                }
                if trans.is_write {
                    let b = (trans.write_data as u16).to_le_bytes();
                    mem.write_byte(off, b[0]);
                    mem.write_byte(off + 1, b[1]);
                }
                if trans.is_read {
                    trans.read_data =
                        u16::from_le_bytes([mem.read_byte(off), mem.read_byte(off + 1)]) as u32;
                }
            }
            SocBusAccessWidth::Word => {
                if (off & 3) != 0 {
                    trans.error = SocBusError::MisalignedAddress;
                    return true;
                }
                if trans.is_write {
                    mem.write_word(off, trans.write_data);
                }
                if trans.is_read {
                    trans.read_data = mem.read_word(off);
                }
            }
        }
        true
    }

    fn paint(&self, ctx: &PaintContext<'_>, cmds: &mut Vec<ShapeCmd>) {
        let (start, size) = Self::range(ctx.attrs);
        let b = self.offset_bounds(ctx.attrs);
        let x = ctx.location.x as f32 + b.x as f32;
        let y = ctx.location.y as f32 + b.y as f32;
        cmds.push(ShapeCmd::Rect {
            x,
            y,
            w: b.width as f32,
            h: b.height as f32,
            fill: Some(Color::rgb(245, 248, 240)),
            stroke: Some((ctx.stroke_color, 2.0)),
            radius: 3.0,
        });
        cmds.push(ShapeCmd::Text {
            x: x + b.width as f32 / 2.0,
            y: y + 24.0,
            text: "SoC Memory".to_string(),
            font: FontSpec::new("SansSerif", FontStyle::Bold, 13),
            color: ctx.stroke_color,
            h_align: 0,
            v_align: 0,
        });
        cmds.push(ShapeCmd::Text {
            x: x + b.width as f32 / 2.0,
            y: y + 48.0,
            text: format!("0x{start:08x} ({}K)", size / 1024),
            font: FontSpec::new("Monospaced", FontStyle::Plain, 11),
            color: ctx.stroke_color,
            h_align: 0,
            v_align: 0,
        });
    }
}

// ---------------------------------------------------------------------------
// SocPio (24-byte MMIO: DATA, DIR, IRQ_MASK, EDGE_CAPT, OUT_SET, OUT_CLEAR)
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, Default)]
pub struct SocPioState {
    pub data_out: u32,
    pub data_in: u32,
    pub dir: u32,
    pub irq_mask: u32,
    pub edge_capture: u32,
    pub last_in: u32,
    pub last_clk: Value,
}

impl_component_state!(SocPioState);

#[derive(Debug)]
pub struct SocPioFactory;

impl SocPioFactory {
    fn nr_bits(attrs: &AttributeSet) -> u8 {
        attrs.get_int("NrOfIOs", 8).clamp(1, 32) as u8
    }
}

impl ComponentFactory for SocPioFactory {
    fn library_id(&self) -> &'static str {
        "Soc"
    }
    fn name(&self) -> &'static str {
        "SocPio"
    }
    fn display_name(&self) -> String {
        "SoC Parallel IO".to_string()
    }
    fn special_kind(&self) -> ComponentSpecialKind {
        ComponentSpecialKind::SocSlave
    }
    fn default_attributes(&self) -> AttributeSet {
        AttributeSet::new(vec![
            AttributeDef::new(
                "StartAddress",
                "Start Address",
                AttributeKind::HexU32,
                AttributeValue::HexU32(0x1000_0000),
            ),
            AttributeDef::new(
                "NrOfIOs",
                "Number of I/Os",
                AttributeKind::IntRange { min: 1, max: 32 },
                AttributeValue::Int(8),
            ),
            AttributeDef::new(
                "Direction",
                "Direction",
                AttributeKind::Option(vec![
                    "bidir".to_string(),
                    "inputonly".to_string(),
                    "outputonly".to_string(),
                    "inout".to_string(),
                ]),
                AttributeValue::Option("bidir".to_string()),
            ),
            AttributeDef::new(
                "SocBusSelection",
                "SoC Bus",
                AttributeKind::String,
                AttributeValue::String("SocBus".to_string()),
            ),
            AttributeDef::new(
                StandardAttrs::LABEL,
                "Label",
                AttributeKind::String,
                AttributeValue::String(String::new()),
            ),
        ])
    }
    fn offset_bounds(&self, _attrs: &AttributeSet) -> Bounds {
        Bounds::new(0, 0, 120, 80)
    }
    fn ports(&self, attrs: &AttributeSet) -> Vec<Port> {
        let w = Self::nr_bits(attrs);
        let dir = attrs.get_str("Direction", "bidir");
        let mut ports = vec![
            Port::input(0, 20, 1).with_tooltip("Reset"),
            Port::input(0, 40, 1).with_tooltip("Clock"),
            Port::output(120, 20, 1).with_tooltip("IRQ"),
        ];
        match dir {
            "inputonly" => ports.push(Port::input(0, 60, w).with_tooltip("PIO In")),
            "outputonly" => ports.push(Port::output(120, 60, w).with_tooltip("PIO Out")),
            "inout" => {
                ports.push(Port::input(0, 60, w).with_tooltip("PIO In"));
                ports.push(Port::output(120, 60, w).with_tooltip("PIO Out"));
            }
            _ => ports.push(Port::inout(120, 60, w).with_tooltip("PIO Bidir")),
        }
        ports
    }
    fn propagate(&self, state: &mut InstanceState<'_>) {
        let rst = state.get_port_value(0);
        let clk = state.get_port_value(1);
        let dir_mode = state.attrs.get_str("Direction", "bidir").to_string();
        let w = Self::nr_bits(state.attrs);
        let mask = Value::mask_for(w) as u32;
        let in_val = state.get_port_value(3).to_u64().unwrap_or(0) as u32 & mask;

        let pio = state.get_or_init_data(SocPioState::default);
        if rst == Value::TRUE {
            pio.data_out = 0;
            pio.dir = 0;
            pio.irq_mask = 0;
            pio.edge_capture = 0;
        }
        if pio.last_clk == Value::FALSE && clk == Value::TRUE {
            let changed = (in_val ^ pio.last_in) & mask;
            pio.edge_capture |= changed;
            pio.last_in = in_val;
        }
        pio.data_in = in_val;
        pio.last_clk = clk;

        let irq = if (pio.edge_capture & pio.irq_mask) != 0 {
            Value::TRUE
        } else {
            Value::FALSE
        };
        let out_val = pio.data_out & mask;
        let dir_bits = pio.dir;
        state.set_port(2, irq, 1);
        match dir_mode.as_str() {
            "outputonly" => state.set_port(3, Value::create_known_u8(w, out_val as u64), 1),
            "inout" => state.set_port(4, Value::create_known_u8(w, out_val as u64), 1),
            "bidir" => {
                let mut bits = Vec::with_capacity(w as usize);
                for b in 0..w as usize {
                    if ((dir_bits >> b) & 1) != 0 {
                        bits.push(if ((out_val >> b) & 1) != 0 {
                            Value::TRUE
                        } else {
                            Value::FALSE
                        });
                    } else {
                        bits.push(Value::UNKNOWN);
                    }
                }
                state.set_port(3, Value::from_bits(&bits), 1);
            }
            _ => {}
        }
    }

    fn can_handle_soc_bus_transaction(
        &self,
        _state: Option<&dyn logisim_core::ComponentState>,
        attrs: &AttributeSet,
        trans: &SocBusTransaction,
    ) -> bool {
        let start = attrs.get_u64("StartAddress", 0x1000_0000) as u32;
        trans.address >= start && trans.address < start + 24
    }

    fn handle_soc_bus_transaction(
        &self,
        state: &mut dyn logisim_core::ComponentState,
        attrs: &AttributeSet,
        trans: &mut SocBusTransaction,
    ) -> bool {
        let Some(pio) = state.as_any_mut().downcast_mut::<SocPioState>() else {
            return false;
        };
        let start = attrs.get_u64("StartAddress", 0x1000_0000) as u32;
        if trans.access != SocBusAccessWidth::Word || (trans.address & 3) != 0 {
            trans.error = SocBusError::AccessTypeNotSupported;
            return true;
        }
        let idx = (trans.address - start) / 4;
        if trans.is_read {
            trans.read_data = match idx {
                0 => pio.data_in,
                1 => pio.dir,
                2 => pio.irq_mask,
                3 => pio.edge_capture,
                4 | 5 => pio.data_out,
                _ => 0,
            };
        }
        if trans.is_write {
            match idx {
                0 => pio.data_out = trans.write_data,
                1 => pio.dir = trans.write_data,
                2 => pio.irq_mask = trans.write_data,
                3 => pio.edge_capture &= !trans.write_data,
                4 => pio.data_out |= trans.write_data,
                5 => pio.data_out &= !trans.write_data,
                _ => {}
            }
        }
        true
    }

    fn paint(&self, ctx: &PaintContext<'_>, cmds: &mut Vec<ShapeCmd>) {
        let b = self.offset_bounds(ctx.attrs);
        let x = ctx.location.x as f32 + b.x as f32;
        let y = ctx.location.y as f32 + b.y as f32;
        cmds.push(ShapeCmd::Rect {
            x,
            y,
            w: b.width as f32,
            h: b.height as f32,
            fill: Some(Color::rgb(245, 240, 248)),
            stroke: Some((ctx.stroke_color, 2.0)),
            radius: 3.0,
        });
        cmds.push(ShapeCmd::Text {
            x: x + b.width as f32 / 2.0,
            y: y + 36.0,
            text: "SoC PIO".to_string(),
            font: FontSpec::new("SansSerif", FontStyle::Bold, 13),
            color: ctx.stroke_color,
            h_align: 0,
            v_align: 0,
        });
    }
}

// ---------------------------------------------------------------------------
// SocDma (24-byte MMIO + 3-bus burst controller)
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, Default)]
pub struct SocDmaState {
    pub src_addr: u32,
    pub dst_addr: u32,
    pub length: u32,
    pub control: u32,
    pub status: u32,
    pub bytes_done: u32,
    pub last_clk: Value,
    pub pending_burst: bool,
}

impl_component_state!(SocDmaState);

#[derive(Debug)]
pub struct SocDmaFactory;

impl ComponentFactory for SocDmaFactory {
    fn library_id(&self) -> &'static str {
        "Soc"
    }
    fn name(&self) -> &'static str {
        "SocDma"
    }
    fn display_name(&self) -> String {
        "SoC DMA".to_string()
    }
    fn special_kind(&self) -> ComponentSpecialKind {
        ComponentSpecialKind::SocMaster
    }
    fn default_attributes(&self) -> AttributeSet {
        AttributeSet::new(vec![
            AttributeDef::new(
                "StartAddress",
                "Start Address",
                AttributeKind::HexU32,
                AttributeValue::HexU32(0x2000_0000),
            ),
            AttributeDef::new(
                "BurstSize",
                "Burst Words/Tick",
                AttributeKind::IntRange { min: 1, max: 256 },
                AttributeValue::Int(16),
            ),
            AttributeDef::new(
                "SocBusSelection",
                "Control Bus",
                AttributeKind::String,
                AttributeValue::String("SocBus".to_string()),
            ),
            AttributeDef::new(
                "DmaSrcBus",
                "Source Bus",
                AttributeKind::String,
                AttributeValue::String("SocBus".to_string()),
            ),
            AttributeDef::new(
                "DmaDstBus",
                "Destination Bus",
                AttributeKind::String,
                AttributeValue::String("SocBus".to_string()),
            ),
            AttributeDef::new(
                StandardAttrs::LABEL,
                "Label",
                AttributeKind::String,
                AttributeValue::String(String::new()),
            ),
        ])
    }
    fn offset_bounds(&self, _attrs: &AttributeSet) -> Bounds {
        Bounds::new(0, 0, 120, 70)
    }
    fn ports(&self, _attrs: &AttributeSet) -> Vec<Port> {
        vec![
            Port::input(0, 20, 1).with_tooltip("Reset"),
            Port::input(0, 40, 1).with_tooltip("Clock"),
            Port::output(120, 30, 1).with_tooltip("IRQ"),
        ]
    }
    fn propagate(&self, state: &mut InstanceState<'_>) {
        let rst = state.get_port_value(0);
        let clk = state.get_port_value(1);
        let dma = state.get_or_init_data(SocDmaState::default);
        if rst == Value::TRUE {
            dma.status = 0;
            dma.bytes_done = 0;
            dma.control = 0;
            dma.pending_burst = false;
        } else if dma.last_clk == Value::FALSE && clk == Value::TRUE && (dma.status & 1) != 0 {
            dma.pending_burst = true;
        }
        dma.last_clk = clk;
        let irq = if (dma.status & 2) != 0 && (dma.control & 2) != 0 {
            Value::TRUE
        } else {
            Value::FALSE
        };
        state.set_port(2, irq, 1);
    }

    fn soc_bus_dispatch_hook(
        &self,
        state: &mut InstanceState<'_>,
        bus: &mut dyn SocBusDispatcher,
    ) {
        let burst = state.attrs.get_int("BurstSize", 16).clamp(1, 256) as u32;
        let src_bus = state.attrs.get_str("DmaSrcBus", "SocBus").to_string();
        let dst_bus = state.attrs.get_str("DmaDstBus", "SocBus").to_string();
        let Some(dma) = state.data_mut::<SocDmaState>() else {
            return;
        };
        if !dma.pending_burst {
            return;
        }
        dma.pending_burst = false;
        let src_fixed = (dma.control & (1 << 3)) != 0;
        let dst_fixed = (dma.control & (1 << 2)) != 0;

        for _ in 0..burst {
            if dma.bytes_done >= dma.length {
                dma.status = (dma.status & !1) | 2;
                break;
            }
            let s_addr = if src_fixed {
                dma.src_addr
            } else {
                dma.src_addr.wrapping_add(dma.bytes_done)
            };
            let d_addr = if dst_fixed {
                dma.dst_addr
            } else {
                dma.dst_addr.wrapping_add(dma.bytes_done)
            };
            let mut rtr = SocBusTransaction::read(s_addr, SocBusAccessWidth::Word, "SocDma");
            bus.dispatch_transaction(&src_bus, &mut rtr);
            if rtr.has_error() {
                dma.status &= !1;
                break;
            }
            let mut wtr =
                SocBusTransaction::write(d_addr, rtr.read_data, SocBusAccessWidth::Word, "SocDma");
            bus.dispatch_transaction(&dst_bus, &mut wtr);
            if wtr.has_error() {
                dma.status &= !1;
                break;
            }
            dma.bytes_done += 4;
            if dma.bytes_done >= dma.length {
                dma.status = (dma.status & !1) | 2;
                break;
            }
        }
    }

    fn can_handle_soc_bus_transaction(
        &self,
        _state: Option<&dyn logisim_core::ComponentState>,
        attrs: &AttributeSet,
        trans: &SocBusTransaction,
    ) -> bool {
        let start = attrs.get_u64("StartAddress", 0x2000_0000) as u32;
        trans.address >= start && trans.address < start + 0x18
    }

    fn handle_soc_bus_transaction(
        &self,
        state: &mut dyn logisim_core::ComponentState,
        attrs: &AttributeSet,
        trans: &mut SocBusTransaction,
    ) -> bool {
        let Some(dma) = state.as_any_mut().downcast_mut::<SocDmaState>() else {
            return false;
        };
        let start = attrs.get_u64("StartAddress", 0x2000_0000) as u32;
        if trans.access != SocBusAccessWidth::Word || (trans.address & 3) != 0 {
            trans.error = SocBusError::AccessTypeNotSupported;
            return true;
        }
        let off = trans.address - start;
        if trans.is_read {
            trans.read_data = match off {
                0x00 => dma.src_addr,
                0x04 => dma.dst_addr,
                0x08 => dma.length,
                0x0C => dma.control,
                0x10 => dma.status,
                0x14 => dma.bytes_done,
                _ => 0,
            };
        }
        if trans.is_write {
            match off {
                0x00 => dma.src_addr = trans.write_data & !3,
                0x04 => dma.dst_addr = trans.write_data & !3,
                0x08 => dma.length = trans.write_data & !3,
                0x0C => {
                    dma.control = trans.write_data;
                    if (dma.control & 1) != 0 && (dma.status & 1) == 0 && dma.length > 0 {
                        dma.bytes_done = 0;
                        dma.status = (dma.status & !2) | 1;
                    }
                }
                0x10 => dma.status &= !(trans.write_data & 2),
                0x14 => trans.error = SocBusError::ReadOnlyAccess,
                _ => {}
            }
        }
        true
    }

    fn paint(&self, ctx: &PaintContext<'_>, cmds: &mut Vec<ShapeCmd>) {
        let b = self.offset_bounds(ctx.attrs);
        let x = ctx.location.x as f32 + b.x as f32;
        let y = ctx.location.y as f32 + b.y as f32;
        cmds.push(ShapeCmd::Rect {
            x,
            y,
            w: b.width as f32,
            h: b.height as f32,
            fill: Some(Color::rgb(248, 245, 235)),
            stroke: Some((ctx.stroke_color, 2.0)),
            radius: 3.0,
        });
        cmds.push(ShapeCmd::Text {
            x: x + b.width as f32 / 2.0,
            y: y + 35.0,
            text: "SoC DMA".to_string(),
            font: FontSpec::new("SansSerif", FontStyle::Bold, 13),
            color: ctx.stroke_color,
            h_align: 0,
            v_align: 0,
        });
    }
}

// ---------------------------------------------------------------------------
// SocVga (5 resolutions, framebuffer sniffer)
// ---------------------------------------------------------------------------

#[derive(Clone, Debug)]
pub struct SocVgaState {
    pub width: u32,
    pub height: u32,
    pub mode_mask: u32,
    pub pixels_rgba: Vec<u8>,
}

impl Default for SocVgaState {
    fn default() -> Self {
        Self::with_mode(2)
    }
}

impl SocVgaState {
    pub fn with_mode(mode_mask: u32) -> Self {
        let (width, height) = match mode_mask {
            1 => (160, 120),
            2 => (320, 240),
            4 => (640, 480),
            8 => (800, 600),
            16 => (1024, 768),
            _ => (320, 240),
        };
        Self {
            width,
            height,
            mode_mask,
            pixels_rgba: vec![0; (width * height * 4) as usize],
        }
    }
}

impl_component_state!(SocVgaState);

#[derive(Debug)]
pub struct SocVgaFactory;

impl ComponentFactory for SocVgaFactory {
    fn library_id(&self) -> &'static str {
        "Soc"
    }
    fn name(&self) -> &'static str {
        "SocVga"
    }
    fn display_name(&self) -> String {
        "SoC VGA".to_string()
    }
    fn special_kind(&self) -> ComponentSpecialKind {
        ComponentSpecialKind::SocSlave
    }
    fn default_attributes(&self) -> AttributeSet {
        AttributeSet::new(vec![
            AttributeDef::new(
                "StartAddress",
                "Control Start Address",
                AttributeKind::HexU32,
                AttributeValue::HexU32(0x3000_0000),
            ),
            AttributeDef::new(
                "VgaBufferAddress",
                "Framebuffer Start Address",
                AttributeKind::HexU32,
                AttributeValue::HexU32(0x0001_0000),
            ),
            AttributeDef::new(
                "SocBusSelection",
                "SoC Bus",
                AttributeKind::String,
                AttributeValue::String("SocBus".to_string()),
            ),
            AttributeDef::new(
                StandardAttrs::LABEL,
                "Label",
                AttributeKind::String,
                AttributeValue::String(String::new()),
            ),
        ])
    }
    fn offset_bounds(&self, _attrs: &AttributeSet) -> Bounds {
        Bounds::new(0, 0, 170, 130)
    }
    fn ports(&self, _attrs: &AttributeSet) -> Vec<Port> {
        vec![]
    }
    fn propagate(&self, state: &mut InstanceState<'_>) {
        state.get_or_init_data(SocVgaState::default);
    }

    fn can_handle_soc_bus_transaction(
        &self,
        _state: Option<&dyn logisim_core::ComponentState>,
        attrs: &AttributeSet,
        trans: &SocBusTransaction,
    ) -> bool {
        let start = attrs.get_u64("StartAddress", 0x3000_0000) as u32;
        trans.address >= start && trans.address < start + 4
    }

    fn handle_soc_bus_transaction(
        &self,
        state: &mut dyn logisim_core::ComponentState,
        _attrs: &AttributeSet,
        trans: &mut SocBusTransaction,
    ) -> bool {
        let Some(vga) = state.as_any_mut().downcast_mut::<SocVgaState>() else {
            return false;
        };
        if trans.access != SocBusAccessWidth::Word {
            trans.error = SocBusError::AccessTypeNotSupported;
            return true;
        }
        if trans.is_read {
            trans.read_data = 1 | 2 | 4 | 8 | 16;
        }
        if trans.is_write {
            *vga = SocVgaState::with_mode(trans.write_data);
        }
        true
    }

    fn sniff_soc_bus_transaction(
        &self,
        state: &mut dyn logisim_core::ComponentState,
        attrs: &AttributeSet,
        trans: &SocBusTransaction,
    ) {
        if !trans.is_write {
            return;
        }
        let Some(vga) = state.as_any_mut().downcast_mut::<SocVgaState>() else {
            return;
        };
        let fb_base = attrs.get_u64("VgaBufferAddress", 0x0001_0000) as u32;
        let fb_bytes = vga.width * vga.height * 4;
        if trans.address < fb_base || trans.address >= fb_base.saturating_add(fb_bytes) {
            return;
        }
        let off = (trans.address - fb_base) as usize;
        let pix_idx = (off / 4) * 4;
        if pix_idx + 3 >= vga.pixels_rgba.len() {
            return;
        }
        if trans.access == SocBusAccessWidth::Word {
            let rgb = trans.write_data;
            vga.pixels_rgba[pix_idx] = ((rgb >> 16) & 0xff) as u8;
            vga.pixels_rgba[pix_idx + 1] = ((rgb >> 8) & 0xff) as u8;
            vga.pixels_rgba[pix_idx + 2] = (rgb & 0xff) as u8;
            vga.pixels_rgba[pix_idx + 3] = 255;
        }
    }

    fn paint(&self, ctx: &PaintContext<'_>, cmds: &mut Vec<ShapeCmd>) {
        let b = self.offset_bounds(ctx.attrs);
        let x = ctx.location.x as f32 + b.x as f32;
        let y = ctx.location.y as f32 + b.y as f32;
        cmds.push(ShapeCmd::Rect {
            x,
            y,
            w: b.width as f32,
            h: b.height as f32,
            fill: Some(Color::BLACK),
            stroke: Some((ctx.stroke_color, 2.0)),
            radius: 3.0,
        });
        if let Some(st) = ctx.state.and_then(|s| s.as_any().downcast_ref::<SocVgaState>()) {
            cmds.push(ShapeCmd::RgbaImage {
                x: x + 5.0,
                y: y + 5.0,
                w: b.width as f32 - 10.0,
                h: b.height as f32 - 10.0,
                img_w: st.width,
                img_h: st.height,
                pixels: st.pixels_rgba.clone(),
            });
        }
    }
}

// ---------------------------------------------------------------------------
// JtagUart (8-byte MMIO + Keyboard/TTY 10-port interface)
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, Default)]
pub struct JtagUartState {
    pub read_fifo: Vec<u8>,
    pub write_fifo: Vec<u8>,
    pub read_irq_en: bool,
    pub write_irq_en: bool,
    pub ac_flag: bool,
    pub last_clk: Value,
}

impl_component_state!(JtagUartState);

#[derive(Debug)]
pub struct JtagUartFactory;

impl ComponentFactory for JtagUartFactory {
    fn library_id(&self) -> &'static str {
        "Soc"
    }
    fn name(&self) -> &'static str {
        "SocJtagUart"
    }
    fn display_name(&self) -> String {
        "JTAG UART".to_string()
    }
    fn special_kind(&self) -> ComponentSpecialKind {
        ComponentSpecialKind::SocSlave
    }
    fn default_attributes(&self) -> AttributeSet {
        AttributeSet::new(vec![
            AttributeDef::new(
                "StartAddress",
                "Start Address",
                AttributeKind::HexU32,
                AttributeValue::HexU32(0x4000_0000),
            ),
            AttributeDef::new(
                "SocBusSelection",
                "SoC Bus",
                AttributeKind::String,
                AttributeValue::String("SocBus".to_string()),
            ),
            AttributeDef::new(
                StandardAttrs::LABEL,
                "Label",
                AttributeKind::String,
                AttributeValue::String(String::new()),
            ),
        ])
    }
    fn offset_bounds(&self, _attrs: &AttributeSet) -> Bounds {
        Bounds::new(0, 0, 140, 120)
    }
    fn ports(&self, _attrs: &AttributeSet) -> Vec<Port> {
        vec![
            Port::input(0, 10, 1).with_tooltip("Clock"),
            Port::input(0, 20, 1).with_tooltip("Reset"),
            Port::output(140, 10, 1).with_tooltip("IRQ"),
            Port::output(140, 30, 1).with_tooltip("Keyboard ReadEnable"),
            Port::output(140, 40, 1).with_tooltip("Keyboard Clear"),
            Port::input(0, 50, 1).with_tooltip("Keyboard Available"),
            Port::input(0, 60, 7).with_tooltip("Keyboard Data"),
            Port::output(140, 80, 7).with_tooltip("TTY Data"),
            Port::output(140, 90, 1).with_tooltip("TTY Write"),
            Port::output(140, 100, 1).with_tooltip("TTY Clear"),
        ]
    }
    fn propagate(&self, state: &mut InstanceState<'_>) {
        let clk = state.get_port_value(0);
        let rst = state.get_port_value(1);
        let kbd_avail = state.get_port_value(5) == Value::TRUE;
        let kbd_data = state.get_port_value(6).to_u64().unwrap_or(0) as u8;

        let uart = state.get_or_init_data(JtagUartState::default);
        let mut tty_write = Value::FALSE;
        let mut tty_byte = 0u8;
        let mut kbd_re = Value::FALSE;
        let mut clear_pins = Value::FALSE;

        if rst == Value::TRUE {
            uart.read_fifo.clear();
            uart.write_fifo.clear();
            uart.read_irq_en = false;
            uart.write_irq_en = false;
            uart.ac_flag = false;
            clear_pins = Value::TRUE;
        } else if uart.last_clk == Value::FALSE && clk == Value::TRUE {
            if kbd_avail && uart.read_fifo.len() < 64 {
                uart.read_fifo.push(kbd_data & 0x7f);
                kbd_re = Value::TRUE;
            }
            if !uart.write_fifo.is_empty() {
                tty_byte = uart.write_fifo.remove(0);
                tty_write = Value::TRUE;
            }
        }
        uart.last_clk = clk;

        let read_irq = uart.read_irq_en && !uart.read_fifo.is_empty();
        let write_irq = uart.write_irq_en && uart.write_fifo.len() < 64;
        state.set_port(2, if read_irq || write_irq { Value::TRUE } else { Value::FALSE }, 1);
        state.set_port(3, kbd_re, 1);
        state.set_port(4, clear_pins, 1);
        state.set_port(7, Value::create_known_u8(7, (tty_byte & 0x7f) as u64), 1);
        state.set_port(8, tty_write, 1);
        state.set_port(9, clear_pins, 1);
    }

    fn can_handle_soc_bus_transaction(
        &self,
        _state: Option<&dyn logisim_core::ComponentState>,
        attrs: &AttributeSet,
        trans: &SocBusTransaction,
    ) -> bool {
        let start = attrs.get_u64("StartAddress", 0x4000_0000) as u32;
        trans.address >= start && trans.address < start + 8
    }

    fn handle_soc_bus_transaction(
        &self,
        state: &mut dyn logisim_core::ComponentState,
        attrs: &AttributeSet,
        trans: &mut SocBusTransaction,
    ) -> bool {
        let Some(uart) = state.as_any_mut().downcast_mut::<JtagUartState>() else {
            return false;
        };
        let start = attrs.get_u64("StartAddress", 0x4000_0000) as u32;
        if trans.access != SocBusAccessWidth::Word || (trans.address & 3) != 0 {
            trans.error = SocBusError::AccessTypeNotSupported;
            return true;
        }
        let off = trans.address - start;
        if off == 0 {
            if trans.is_write && uart.write_fifo.len() < 64 {
                uart.write_fifo.push((trans.write_data & 0xff) as u8);
            }
            if trans.is_read {
                if !uart.read_fifo.is_empty() {
                    let b = uart.read_fifo.remove(0);
                    let rem = (uart.read_fifo.len() as u32) & 0xffff;
                    trans.read_data = (b as u32) | (1 << 15) | (rem << 16);
                } else {
                    trans.read_data = 0;
                }
            }
        } else {
            if trans.is_write {
                uart.read_irq_en = (trans.write_data & 1) != 0;
                uart.write_irq_en = (trans.write_data & 2) != 0;
                if (trans.write_data & (1 << 10)) != 0 {
                    uart.ac_flag = false;
                }
            }
            if trans.is_read {
                let mut v = 0u32;
                if uart.read_irq_en {
                    v |= 1;
                }
                if uart.write_irq_en {
                    v |= 2;
                }
                if uart.read_irq_en && !uart.read_fifo.is_empty() {
                    v |= 1 << 8;
                }
                if uart.write_irq_en && uart.write_fifo.len() < 64 {
                    v |= 1 << 9;
                }
                if uart.ac_flag {
                    v |= 1 << 10;
                }
                let space = (64usize.saturating_sub(uart.write_fifo.len())) as u32;
                v |= (space & 0xffff) << 16;
                trans.read_data = v;
            }
        }
        true
    }

    fn paint(&self, ctx: &PaintContext<'_>, cmds: &mut Vec<ShapeCmd>) {
        let b = self.offset_bounds(ctx.attrs);
        let x = ctx.location.x as f32 + b.x as f32;
        let y = ctx.location.y as f32 + b.y as f32;
        cmds.push(ShapeCmd::Rect {
            x,
            y,
            w: b.width as f32,
            h: b.height as f32,
            fill: Some(Color::rgb(240, 248, 245)),
            stroke: Some((ctx.stroke_color, 2.0)),
            radius: 3.0,
        });
        cmds.push(ShapeCmd::Text {
            x: x + b.width as f32 / 2.0,
            y: y + 55.0,
            text: "JTAG UART".to_string(),
            font: FontSpec::new("SansSerif", FontStyle::Bold, 13),
            color: ctx.stroke_color,
            h_align: 0,
            v_align: 0,
        });
    }
}

/// Shared symbol/label table parser helper used by both assemblers.
pub fn parse_asm_number(tok: &str) -> Result<i64, String> {
    let s = tok.trim();
    if let Some(neg) = s.strip_prefix('-') {
        return Ok(-parse_asm_number(neg)?);
    }
    if let Some(h) = s.strip_prefix("0x").or_else(|| s.strip_prefix("0X")) {
        return i64::from_str_radix(h, 16).map_err(|_| format!("invalid hex '{tok}'"));
    }
    if let Some(b) = s.strip_prefix("0b").or_else(|| s.strip_prefix("0B")) {
        return i64::from_str_radix(b, 2).map_err(|_| format!("invalid binary '{tok}'"));
    }
    s.parse::<i64>().map_err(|_| format!("invalid number '{tok}'"))
}

pub fn split_asm_tokens(line: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut in_quotes = false;
    let mut chars = line.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '"' {
            in_quotes = !in_quotes;
            cur.push(c);
        } else if !in_quotes && (c == ';' || c == '#') {
            break;
        } else if !in_quotes && (c.is_whitespace() || c == ',' || c == '(' || c == ')') {
            if !cur.is_empty() {
                out.push(std::mem::take(&mut cur));
            }
            if c == '(' || c == ')' {
                out.push(c.to_string());
            }
        } else {
            cur.push(c);
        }
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

pub fn collect_symbols_from_program(
    lines: &[&str],
) -> (BTreeMap<String, u32>, Vec<(u32, String)>) {
    let _ = (lines, Direction::East, Location::ORIGIN);
    (BTreeMap::new(), Vec::new())
}
