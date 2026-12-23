use logisim_core::component::{ComponentFactory, PaintContext, Port, ShapeCmd};
use logisim_core::state::InstanceState;
use logisim_core::FactoryRegistry;
use logisim_data::{
    AttributeDef, AttributeKind, AttributeSet, AttributeValue, BitWidth, Bounds, Color, FontSpec,
    Value,
};
use std::sync::Arc;

#[derive(Debug, Default)]
pub struct BinToBcdFactory;

impl BinToBcdFactory {
    fn nr_bcd_digits(bits: u8) -> usize {
        let max = if bits >= 64 { u64::MAX } else { (1u64 << bits) - 1 };
        let s = max.to_string();
        s.len().max(1)
    }
}

impl ComponentFactory for BinToBcdFactory {
    fn library_id(&self) -> &'static str {
        "BFH-Praktika"
    }

    fn name(&self) -> &'static str {
        "Binary_to_BCD_converter"
    }

    fn default_attributes(&self) -> AttributeSet {
        AttributeSet::new(vec![AttributeDef::new(
            "binvalue",
            "Binary Input Bit Width",
            AttributeKind::BitWidth { min: 4, max: 16 },
            AttributeValue::BitWidth(BitWidth::create(8)),
        )])
    }

    fn offset_bounds(&self, attrs: &AttributeSet) -> Bounds {
        let bits = attrs.get_width("binvalue", BitWidth::create(8)).width();
        let digits = Self::nr_bcd_digits(bits) as i32;
        Bounds::new(-10, -20, (digits + 1).max(2) * 20 + 20, 60)
    }

    fn ports(&self, attrs: &AttributeSet) -> Vec<Port> {
        let bw = attrs.get_width("binvalue", BitWidth::create(8));
        let digits = Self::nr_bcd_digits(bw.width());
        let mut ps = Vec::with_capacity(digits + 1);
        ps.push(Port::input(0, 40, bw)); // BINin = 0
        for i in 0..digits {
            let rev_i = digits - 1 - i;
            ps.push(Port::output(20 + (rev_i as i32) * 20, 0, 4));
        }
        ps
    }

    fn propagate(&self, state: &mut InstanceState<'_>) {
        let bw = state.attrs.get_width("binvalue", BitWidth::create(8)).width();
        let digits = Self::nr_bcd_digits(bw);
        let in_v = state.get_port_value(0);
        if !in_v.is_fully_defined() {
            let fill = if in_v.is_error_value() {
                Value::create_error_u8(4)
            } else {
                Value::create_unknown_u8(4)
            };
            for i in 0..digits {
                state.set_port(1 + i, fill, 1);
            }
            return;
        }
        let mut val = in_v.to_u64().unwrap_or(0);
        for i in 0..digits {
            let d = val % 10;
            val /= 10;
            state.set_port(1 + i, Value::create_known_u8(4, d), 1);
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
            fill: Some(Color::WHITE),
            stroke: Some((ctx.stroke_color, 2.0)),
            radius: 0.0,
        });
        cmds.push(ShapeCmd::Text {
            x: x + bds.width as f32 * 0.5,
            y: y + bds.height as f32 * 0.5,
            text: "Bin2BCD".to_string(),
            font: FontSpec::default(),
            color: ctx.stroke_color,
            h_align: 0,
            v_align: 0,
        });
    }
}

#[derive(Debug, Default)]
pub struct BcdToSevenSegmentFactory;

// Standard 7-segment patterns [gfedcba] bitmask for BCD digits 0..=9 (plus blank 10..=15)
const SEVEN_SEG_TABLE: [u8; 16] = [
    0b011_1111, // 0
    0b000_0110, // 1
    0b101_1011, // 2
    0b100_1111, // 3
    0b110_0110, // 4
    0b110_1101, // 5
    0b111_1101, // 6
    0b000_0111, // 7
    0b111_1111, // 8
    0b110_1111, // 9
    0, 0, 0, 0, 0, 0,
];

impl ComponentFactory for BcdToSevenSegmentFactory {
    fn library_id(&self) -> &'static str {
        "BFH-Praktika"
    }

    fn name(&self) -> &'static str {
        "BCD_to_7_Segment_decoder"
    }

    fn default_attributes(&self) -> AttributeSet {
        AttributeSet::new(Vec::new())
    }

    fn offset_bounds(&self, _attrs: &AttributeSet) -> Bounds {
        Bounds::new(-10, 0, 50, 80)
    }

    fn ports(&self, _attrs: &AttributeSet) -> Vec<Port> {
        vec![
            Port::output(20, 0, 1),  // A = 0
            Port::output(30, 0, 1),  // B = 1
            Port::output(20, 60, 1), // C = 2
            Port::output(10, 60, 1), // D = 3
            Port::output(0, 60, 1),  // E = 4
            Port::output(10, 0, 1),  // F = 5
            Port::output(0, 0, 1),   // G = 6
            Port::input(10, 80, 4),  // BCD_IN = 7
        ]
    }

    fn propagate(&self, state: &mut InstanceState<'_>) {
        let in_v = state.get_port_value(7);
        let mask = if let Some(v) = in_v.to_u64() {
            SEVEN_SEG_TABLE[(v as usize).min(15)]
        } else {
            0
        };
        for seg in 0..7usize {
            let bit = if !in_v.is_fully_defined() {
                Value::FALSE
            } else if ((mask >> seg) & 1) != 0 {
                Value::TRUE
            } else {
                Value::FALSE
            };
            state.set_port(seg, bit, 1);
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
            fill: Some(Color::WHITE),
            stroke: Some((ctx.stroke_color, 2.0)),
            radius: 0.0,
        });
        cmds.push(ShapeCmd::Text {
            x: x + bds.width as f32 * 0.5,
            y: y + bds.height as f32 * 0.5,
            text: "BCD→7".to_string(),
            font: FontSpec::default(),
            color: ctx.stroke_color,
            h_align: 0,
            v_align: 0,
        });
    }
}

pub fn register_bfh_library(reg: &mut FactoryRegistry) {
    reg.register(Arc::new(BinToBcdFactory));
    reg.register(Arc::new(BcdToSevenSegmentFactory));
}
