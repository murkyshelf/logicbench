/// Maps a component library ID and component name to the closest bundled icon key.
pub fn component_icon_key(library_id: &str, name: &str) -> &'static str {
    match name {
        "Pin" => "pin",
        "Clock" => "clock",
        "Splitter" => "splitter",
        "Tunnel" => "tunnel",
        "AND Gate" => "gate_and",
        "OR Gate" => "gate_or",
        "NOT Gate" | "Buffer" => "gate_not",
        "XOR Gate" | "Odd Parity" | "Even Parity" => "gate_xor",
        "NAND Gate" => "gate_nand",
        "NOR Gate" => "gate_nor",
        "XNOR Gate" => "gate_xnor",
        "Multiplexer" | "Demultiplexer" | "Decoder" | "Priority Encoder" | "Bit Selector" => "mux",
        "Register" | "Counter" | "Shift Register" | "RAM" | "ROM" => "reg",
        "Analog Ground" | "Resistor" | "Capacitor" | "Inductor" | "Potentiometer"
        | "Voltage Source" | "Current Source" | "Behavioral Source" | "Controlled Source" => "wire",
        "Diode" | "BJT Transistor" | "MOSFET" | "Op-Amp" | "Voltage Switch"
        | "ADC Bridge" | "DAC Bridge" => "chip",
        "Voltage Probe" => "chrono",
        "SPICE Directive" => "text",
        _ => match library_id {
            "Gates" => "gate_and",
            "Wiring" => "wire",
            "Analog" => "chrono",
            "Plexers" => "mux",
            "Memory" | "TTL" | "Soc" => "reg",
            _ => "mux",
        },
    }
}
