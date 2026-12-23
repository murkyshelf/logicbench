use logisim_data::{Color, Direction, FontSpec, Location};
use logisim_draw::shapes::StrokeFill;
use logisim_draw::svg::{parse_appear_node, write_appear_element};
use logisim_draw::{
    AppearanceAnchor, AppearancePort, CanvasObject, CircuitAppearance, DynamicKind,
    DynamicLabelPos, DynamicPath, DynamicPathSegment, HAlign, PaintType, VAlign,
};
use xmlwriter::XmlWriter;

#[test]
fn svg_appear_round_trip() {
    let appear = CircuitAppearance {
        objects: vec![
            CanvasObject::Rectangle {
                x: 10,
                y: 20,
                width: 100,
                height: 60,
                style: StrokeFill {
                    paint_type: PaintType::StrokeFill,
                    stroke_width: 2,
                    stroke_color: Color::BLACK,
                    fill_color: Color::rgb(240, 240, 240),
                },
            },
            CanvasObject::Curve {
                x0: 10,
                y0: 20,
                cx: 60,
                cy: 5,
                x1: 110,
                y1: 20,
                style: StrokeFill::default(),
            },
            CanvasObject::Text {
                x: 60,
                y: 50,
                text: "ALU".to_string(),
                font: FontSpec::default_label_font(),
                halign: HAlign::Center,
                valign: VAlign::Middle,
                color: Color::BLUE,
            },
            CanvasObject::Dynamic {
                kind: DynamicKind::SevenSegment,
                x: 20,
                y: 30,
                width: 20,
                height: 30,
                stroke_width: 1,
                label_pos: DynamicLabelPos::Bottom,
                label_color: Color::RED,
                path: DynamicPath {
                    segments: vec![DynamicPathSegment {
                        factory_name: "7-Segment Display".to_string(),
                        location: Location::new(140, 80),
                    }],
                },
            },
        ],
        ports: vec![
            AppearancePort {
                location: Location::new(10, 40),
                is_input: true,
                pin_location: Location::new(50, 60),
            },
            AppearancePort {
                location: Location::new(110, 40),
                is_input: false,
                pin_location: Location::new(200, 60),
            },
        ],
        anchor: AppearanceAnchor {
            location: Location::new(110, 40),
            facing: Direction::East,
        },
        is_custom: true,
    };

    let mut w = XmlWriter::new(xmlwriter::Options::default());
    write_appear_element(&mut w, &appear);
    let xml = w.end_document();

    let doc = roxmltree::Document::parse(&xml).unwrap();
    let parsed = parse_appear_node(doc.root_element()).unwrap();
    assert_eq!(parsed.objects.len(), appear.objects.len());
    assert_eq!(parsed.ports, appear.ports);
    assert_eq!(parsed.anchor, appear.anchor);
    assert_eq!(
        parsed.objects[3],
        appear.objects[3]
    );
}
