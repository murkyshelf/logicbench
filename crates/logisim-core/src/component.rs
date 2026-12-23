use crate::soc_bus::SocBusDispatcher;
use crate::state::InstanceState;
use logisim_data::{AttributeSet, BitWidth, Bounds, Color, FontSpec, GateShape, Location, MemContents, Value};
use serde::{Deserialize, Serialize};
use std::any::Any;
use std::fmt;

/// Unique identifier of a component instance within a `Circuit`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct ComponentId(pub u64);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum PortKind {
    Input,
    Output,
    InOut,
}

impl PortKind {
    #[inline]
    pub const fn is_input(self) -> bool {
        matches!(self, Self::Input | Self::InOut)
    }

    #[inline]
    pub const fn is_output(self) -> bool {
        matches!(self, Self::Output | Self::InOut)
    }

    #[inline]
    pub const fn is_bidirectional(self) -> bool {
        matches!(self, Self::InOut)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Port {
    pub location: Location,
    pub kind: PortKind,
    pub width: BitWidth,
    pub exclusive: bool,
    pub tooltip: String,
    pub pull_value: Option<Value>,
}

impl Port {
    pub fn new(location: Location, kind: PortKind, width: BitWidth) -> Self {
        Self {
            location,
            kind,
            width,
            exclusive: false,
            tooltip: String::new(),
            pull_value: None,
        }
    }

    pub fn input(x: i32, y: i32, width: impl Into<BitWidthArg>) -> Self {
        Self::new(Location::new(x, y), PortKind::Input, width.into().0)
    }

    pub fn output(x: i32, y: i32, width: impl Into<BitWidthArg>) -> Self {
        Self::new(Location::new(x, y), PortKind::Output, width.into().0)
    }

    pub fn inout(x: i32, y: i32, width: impl Into<BitWidthArg>) -> Self {
        Self::new(Location::new(x, y), PortKind::InOut, width.into().0)
    }

    pub fn with_tooltip(mut self, tip: impl Into<String>) -> Self {
        self.tooltip = tip.into();
        self
    }

    pub fn with_pull(mut self, pull: Option<Value>) -> Self {
        self.pull_value = pull;
        self
    }
}

pub struct BitWidthArg(pub BitWidth);

impl From<BitWidth> for BitWidthArg {
    fn from(w: BitWidth) -> Self {
        Self(w)
    }
}

impl From<u8> for BitWidthArg {
    fn from(w: u8) -> Self {
        Self(BitWidth::create(w))
    }
}

/// Classification used by netlist, simulation, TTY, and XML subsystems without downcasting.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ComponentSpecialKind {
    Normal,
    Text,
    Image,
    Pin,
    Probe,
    Tunnel,
    PullResistor,
    Clock,
    Splitter,
    Subcircuit,
    Ram,
    DualRam,
    Rom,
    Tty,
    Keyboard,
    SocBus,
    SocMaster,
    SocSlave,
    VhdlEntity,
    BlifCircuit,
    Tcl,
}

/// Trait implemented by stateful component runtime states stored inside `CircuitState`.
pub trait ComponentState: Any + Send + Sync + fmt::Debug {
    fn clone_box(&self) -> Box<dyn ComponentState>;
    fn as_any(&self) -> &dyn Any;
    fn as_any_mut(&mut self) -> &mut dyn Any;
}

impl Clone for Box<dyn ComponentState> {
    fn clone(&self) -> Self {
        self.clone_box()
    }
}

/// Macro for trivial `ComponentState` boilerplate.
#[macro_export]
macro_rules! impl_component_state {
    ($ty:ty) => {
        impl $crate::ComponentState for $ty {
            fn clone_box(&self) -> Box<dyn $crate::ComponentState> {
                Box::new(self.clone())
            }
            fn as_any(&self) -> &dyn ::std::any::Any {
                self
            }
            fn as_any_mut(&mut self) -> &mut dyn ::std::any::Any {
                self
            }
        }
    };
}

/// Lightweight 2D rendering command emitted by components (GUI-framework agnostic).
#[derive(Clone, Debug, PartialEq)]
pub enum ShapeCmd {
    Line {
        x0: f32,
        y0: f32,
        x1: f32,
        y1: f32,
        width: f32,
        color: Color,
    },
    Rect {
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        fill: Option<Color>,
        stroke: Option<(Color, f32)>,
        radius: f32,
    },
    Oval {
        cx: f32,
        cy: f32,
        rx: f32,
        ry: f32,
        fill: Option<Color>,
        stroke: Option<(Color, f32)>,
    },
    Arc {
        cx: f32,
        cy: f32,
        rx: f32,
        ry: f32,
        start_deg: f32,
        extent_deg: f32,
        stroke: Color,
        width: f32,
    },
    QuadCurve {
        x0: f32,
        y0: f32,
        cx: f32,
        cy: f32,
        x1: f32,
        y1: f32,
        stroke: Color,
        width: f32,
    },
    Poly {
        points: Vec<(f32, f32)>,
        closed: bool,
        fill: Option<Color>,
        stroke: Option<(Color, f32)>,
    },
    Text {
        x: f32,
        y: f32,
        text: String,
        font: FontSpec,
        color: Color,
        h_align: i8, // -1 left, 0 center, 1 right
        v_align: i8, // -1 top, 0 center, 1 bottom
    },
    RgbaImage {
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        img_w: u32,
        img_h: u32,
        pixels: Vec<u8>,
    },
}

pub struct PaintContext<'a> {
    pub attrs: &'a AttributeSet,
    pub location: Location,
    pub state: Option<&'a dyn ComponentState>,
    pub port_values: &'a [Value],
    pub gate_shape: GateShape,
    pub stroke_color: Color,
    pub false_color: Color,
    pub true_color: Color,
    pub unknown_color: Color,
    pub error_color: Color,
    pub multi_color: Color,
    pub show_ghost: bool,
}

/// Factory defining the behavior, ports, geometry, and rendering of a Logisim component type.
pub trait ComponentFactory: Send + Sync + fmt::Debug {
    fn library_id(&self) -> &'static str;
    fn name(&self) -> &'static str;
    fn display_name(&self) -> String {
        self.name().to_string()
    }
    fn special_kind(&self) -> ComponentSpecialKind {
        ComponentSpecialKind::Normal
    }
    fn default_attributes(&self) -> AttributeSet;
    fn offset_bounds(&self, attrs: &AttributeSet) -> Bounds;
    fn ports(&self, attrs: &AttributeSet) -> Vec<Port>;

    fn should_snap(&self) -> bool {
        true
    }

    fn pull_value(&self, _attrs: &AttributeSet) -> Option<Value> {
        None
    }

    fn subcircuit_name(&self, _attrs: &AttributeSet) -> Option<String> {
        None
    }

    fn configure(&self, _attrs: &mut AttributeSet, _changed_attr: Option<&str>) {}

    fn propagate(&self, state: &mut InstanceState<'_>);

    fn tick(&self, _state: &mut InstanceState<'_>, _half_cycles: u64) {}

    /// Handles mouse press (`pressed=true`) or release (`pressed=false`) in local coords `(lx, ly)`.
    /// Returns `true` if simulation should re-propagate/dirty.
    fn poke(&self, _state: &mut InstanceState<'_>, _local: Location, _pressed: bool) -> bool {
        false
    }

    /// Handles keyboard input on focused pokeable components (Keyboard, TTY).
    fn key_typed(&self, _state: &mut InstanceState<'_>, _ch: char) -> bool {
        false
    }

    /// Handles SoC bus transaction if this component acts as a slave/sniffer.
    fn handle_soc_bus_transaction(
        &self,
        _state: &mut dyn ComponentState,
        _attrs: &AttributeSet,
        _trans: &mut crate::soc_bus::SocBusTransaction,
    ) -> bool {
        false
    }

    fn can_handle_soc_bus_transaction(
        &self,
        _state: Option<&dyn ComponentState>,
        _attrs: &AttributeSet,
        _trans: &crate::soc_bus::SocBusTransaction,
    ) -> bool {
        false
    }

    fn sniff_soc_bus_transaction(
        &self,
        _state: &mut dyn ComponentState,
        _attrs: &AttributeSet,
        _trans: &crate::soc_bus::SocBusTransaction,
    ) {
    }

    fn soc_bus_dispatch_hook(
        &self,
        _state: &mut InstanceState<'_>,
        _bus: &mut dyn SocBusDispatcher,
    ) {
    }

    fn paint(&self, ctx: &PaintContext<'_>, cmds: &mut Vec<ShapeCmd>);

    fn is_loggable(&self, _attrs: &AttributeSet) -> bool {
        false
    }

    fn log_value(&self, _state: &mut InstanceState<'_>, _option: Option<&str>) -> Value {
        Value::NIL
    }

    fn mem_contents<'a>(
        &self,
        _attrs: &'a AttributeSet,
        _state: Option<&'a dyn ComponentState>,
    ) -> Option<&'a MemContents> {
        None
    }

    fn mem_contents_mut<'a>(
        &self,
        _attrs: &'a mut AttributeSet,
        _state: Option<&'a mut dyn ComponentState>,
    ) -> Option<&'a mut MemContents> {
        None
    }
}
