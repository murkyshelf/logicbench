use logisim_data::hex_file::{
    parse_circ_rom_contents, parse_hex_bytes_with_format, parse_hex_text,
    save_circ_rom_contents, save_hex_bytes, save_hex_text, HexFileFormat,
};
use logisim_data::value::{f32_to_fp16, f32_to_minifloat143, fp16_to_f32, minifloat143_to_f32};
use logisim_data::{
    AttributeDef, AttributeKind, AttributeSet, AttributeValue, BitWidth, Bounds, Color, Direction,
    Location, MemContents, PlaTable, RadixOption, TestVector, TestVectorCell, Value,
};

#[test]
fn value_four_state_logic_and_combine() {
    assert_eq!(Value::FALSE.and(Value::UNKNOWN), Value::FALSE);
    assert_eq!(Value::FALSE.and(Value::ERROR), Value::FALSE);
    assert_eq!(Value::TRUE.and(Value::UNKNOWN), Value::ERROR);
    assert_eq!(Value::TRUE.or(Value::UNKNOWN), Value::TRUE);
    assert_eq!(Value::TRUE.or(Value::ERROR), Value::TRUE);
    assert_eq!(Value::FALSE.or(Value::UNKNOWN), Value::ERROR);
    assert_eq!(Value::TRUE.xor(Value::UNKNOWN), Value::ERROR);
    assert_eq!(Value::UNKNOWN.not(), Value::ERROR);

    assert_eq!(Value::UNKNOWN.combine(Value::TRUE), Value::TRUE);
    assert_eq!(Value::TRUE.combine(Value::FALSE), Value::ERROR);
    assert_eq!(Value::NIL.combine(Value::FALSE), Value::FALSE);

    let a = Value::from_bits(&[Value::TRUE, Value::UNKNOWN, Value::FALSE, Value::UNKNOWN]);
    let b = Value::from_bits(&[Value::UNKNOWN, Value::FALSE, Value::FALSE, Value::TRUE]);
    let c = a.combine(b);
    assert_eq!(c.to_display_string(), "1001");

    let conflict = Value::create_known_u8(4, 0b1010).combine(Value::create_known_u8(4, 0b1100));
    assert_eq!(conflict.to_display_string(), "1EE0");
}

#[test]
fn value_width_64_and_tristate_controls() {
    let all_ones = Value::repeat(Value::TRUE, 64);
    assert!(all_ones.is_fully_defined());
    assert_eq!(all_ones.to_hex_string(), "ffffffffffffffff");
    assert_eq!(all_ones.to_decimal_string(true), "-1");
    assert_eq!(all_ones.to_decimal_string(false), "18446744073709551615");

    let data = Value::create_known_u8(4, 0b1010);
    assert!(Value::FALSE.controls(data).is_unknown());
    assert_eq!(Value::TRUE.controls(data), data);
    assert!(Value::ERROR.controls(data).is_error_value());

    let mask_ctrl = Value::create_known_u8(4, 0b1100);
    assert_eq!(mask_ctrl.controls(data).to_display_string(), "10UU");
}

#[test]
fn value_log_string_and_minifloat_fp16() {
    let bw8 = BitWidth::create(8);
    assert_eq!(
        Value::from_log_string(bw8, "0xA_x").unwrap().to_display_string(),
        "1010 UUUU"
    );
    assert_eq!(
        Value::from_log_string(bw8, "-1").unwrap().to_u64(),
        Some(0xFF)
    );
    assert!(Value::from_log_string(bw8, "0x100").is_err());

    // MiniFloat 1.4.3 edge cases
    assert_eq!(f32_to_minifloat143(0.0), 0x00);
    assert_eq!(f32_to_minifloat143(-0.0), 0x80);
    assert_eq!(f32_to_minifloat143(240.0), 0x77);
    assert_eq!(minifloat143_to_f32(0x77), 240.0);
    assert_eq!(f32_to_minifloat143(256.0), 0x78); // +Inf
    assert!(minifloat143_to_f32(0x78).is_infinite());
    assert!(minifloat143_to_f32(0x79).is_nan());
    assert_eq!(minifloat143_to_f32(f32_to_minifloat143(1.5)), 1.5);

    // FP16 round-trip
    for val in [0.0f32, -0.0, 1.0, -3.5, 65504.0, 0.000061035156] {
        let h = f32_to_fp16(val);
        assert_eq!(fp16_to_f32(h), val);
    }
    assert!(fp16_to_f32(f32_to_fp16(f32::NAN)).is_nan());
    assert!(fp16_to_f32(f32_to_fp16(f32::INFINITY)).is_infinite());
}

#[test]
fn geometry_rotations_and_bounds() {
    let p = Location::new(10, 20);
    assert_eq!(p.rotate(Direction::East, Direction::North, 0, 0), Location::new(20, -10));
    assert_eq!(p.rotate(Direction::East, Direction::West, 0, 0), Location::new(-10, -20));
    assert_eq!(p.rotate(Direction::East, Direction::South, 0, 0), Location::new(-20, 10));

    let b = Bounds::new(-40, -20, 40, 40);
    assert_eq!(b.rotate(Direction::East, Direction::North, 0, 0), Bounds::new(-20, 0, 40, 40));
    assert!(b.contains(Location::new(-40, -20)));
    assert!(!b.contains(Location::new(0, 20)));
}

#[test]
fn hex_file_formats_round_trip() {
    let mut mem = MemContents::new(6, 16, false);
    mem.set(0, 0x1234);
    mem.set(1, 0xabcd);
    mem.set(2, 0x00ff);
    mem.set(3, 0x00ff);
    mem.set(4, 0x00ff);
    mem.set(5, 0x00ff);
    mem.set(10, 0xbeef);

    let raw_circ = save_circ_rom_contents(&mem);
    assert!(raw_circ.contains("4*ff"));
    let loaded_circ = parse_circ_rom_contents(&raw_circ).unwrap();
    for a in 0..64 {
        assert_eq!(loaded_circ.get(a), mem.get(a));
    }

    for fmt in [
        HexFileFormat::RawV2,
        HexFileFormat::WordsPlainV3,
        HexFileFormat::WordsAddressedV3,
        HexFileFormat::BytesPlainV3 { big_endian: true },
        HexFileFormat::BytesPlainV3 { big_endian: false },
        HexFileFormat::BytesAddressedV3 { big_endian: true },
        HexFileFormat::BytesAddressedV3 { big_endian: false },
    ] {
        let s = save_hex_text(&mem, fmt);
        let mut parsed = MemContents::new(6, 16, false);
        let res = parse_hex_text(&s, &mut parsed).unwrap();
        assert_eq!(res.format, fmt);
        for a in 0..64 {
            assert_eq!(parsed.get(a), mem.get(a), "mismatch at addr {a} for {fmt:?}");
        }
    }

    for fmt in [
        HexFileFormat::Binary { big_endian: true },
        HexFileFormat::AsciiEscaped { big_endian: false },
    ] {
        let bytes = save_hex_bytes(&mem, fmt);
        let mut parsed = MemContents::new(6, 16, false);
        parse_hex_bytes_with_format(&bytes, fmt, &mut parsed).unwrap();
        for a in 0..64 {
            assert_eq!(parsed.get(a), mem.get(a));
        }
    }
}

#[test]
fn pla_test_vector_and_attributes() {
    let pla = PlaTable::parse(3, 2, "# comment\n1x0 10\n0 | 1 | 1 || 0 | 1\n").unwrap();
    assert_eq!(pla.value_for(0b110), 0b10);
    assert_eq!(pla.value_for(0b100), 0b10);
    assert_eq!(pla.value_for(0b011), 0b01);
    assert_eq!(pla.value_for(0b000), 0b00);

    let tv = TestVector::parse(
        "# test vector\n<set> <seq> a[4] b[4] sum[4]\n1 1 0x3 0x4 0x7\n1 2 0xF 0x1 <DC>\n",
    )
    .unwrap();
    assert_eq!(tv.rows.len(), 2);
    assert_eq!(tv.rows[1].values[2], TestVectorCell::DontCare);

    let mut attrs = AttributeSet::new(vec![
        AttributeDef::new(
            "color",
            "Color",
            AttributeKind::Color,
            AttributeValue::Color(Color::RED),
        ),
        AttributeDef::new(
            "radix",
            "Radix",
            AttributeKind::Radix,
            AttributeValue::Radix(RadixOption::Bin),
        ),
    ]);
    attrs.set_by_str("color", "#00ff0080").unwrap();
    assert_eq!(attrs.get_color("color", Color::BLACK), Color::rgba(0, 255, 0, 128));
    attrs.set_by_str("radix", "16").unwrap();
    assert_eq!(attrs.get_radix("radix", RadixOption::Bin), RadixOption::Hex);
}
