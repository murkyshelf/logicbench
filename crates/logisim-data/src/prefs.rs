use crate::Color;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum GateShape {
    Shaped,      // ANSI
    Rectangular, // IEC
}

impl GateShape {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Shaped => "shaped",
            Self::Rectangular => "rectangular",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum CircuitAppearanceKind {
    Classic,
    Evolution, // "logisim_evolution"
    Fpga,      // "evolution" (Holy Cross)
    Custom,
}

impl CircuitAppearanceKind {
    pub fn xml_name(self) -> &'static str {
        match self {
            Self::Classic => "classic",
            Self::Evolution => "logisim_evolution",
            Self::Fpga => "evolution",
            Self::Custom => "custom",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s.trim() {
            "classic" => Some(Self::Classic),
            "logisim_evolution" => Some(Self::Evolution),
            "evolution" => Some(Self::Fpga),
            "custom" => Some(Self::Custom),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ProbeAppearance {
    Classic,
    NewPins,
}

impl ProbeAppearance {
    pub fn xml_name(self) -> &'static str {
        match self {
            Self::Classic => "classic",
            Self::NewPins => "NewPins",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s.trim() {
            "classic" => Some(Self::Classic),
            "NewPins" => Some(Self::NewPins),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum SimQueueKind {
    Priority,
    ListOfQueues,
    TreeOfQueues,
    Linked,
    Splay,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum HdlLanguage {
    Vhdl,
    Verilog,
    None,
}

impl HdlLanguage {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Vhdl => "VHDL",
            Self::Verilog => "Verilog",
            Self::None => "None",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ThemeColors {
    pub false_color: Color,
    pub true_color: Color,
    pub unknown_color: Color,
    pub error_color: Color,
    pub nil_color: Color,
    pub stroke_color: Color,
    pub bus_color: Color,
    pub width_error_color: Color,
    pub width_error_bg_color: Color,
    pub clock_freq_color: Color,
    pub canvas_bg: Color,
    pub grid_dot: Color,
}

impl ThemeColors {
    pub fn light() -> Self {
        Self {
            false_color: Color::rgb(0, 100, 0),
            true_color: Color::rgb(0, 210, 0),
            unknown_color: Color::rgb(40, 40, 255),
            error_color: Color::rgb(192, 0, 0),
            nil_color: Color::rgb(128, 128, 128),
            stroke_color: Color::rgb(0, 0, 0),
            bus_color: Color::rgb(0, 0, 0),
            width_error_color: Color::rgb(255, 123, 0),
            width_error_bg_color: Color::rgb(255, 230, 210),
            clock_freq_color: Color::rgb(255, 0, 180),
            canvas_bg: Color::rgb(255, 255, 255),
            grid_dot: Color::rgb(119, 119, 119),
        }
    }

    pub fn dark() -> Self {
        Self {
            false_color: Color::rgb(51, 153, 51),
            true_color: Color::rgb(0, 232, 88),
            unknown_color: Color::rgb(77, 158, 255),
            error_color: Color::rgb(244, 91, 91),
            nil_color: Color::rgb(187, 187, 187),
            stroke_color: Color::rgb(235, 238, 243),
            bus_color: Color::rgb(235, 238, 243),
            width_error_color: Color::rgb(240, 168, 52),
            width_error_bg_color: Color::rgb(46, 36, 26),
            clock_freq_color: Color::rgb(244, 114, 208),
            canvas_bg: Color::rgb(16, 19, 22),
            grid_dot: Color::rgb(61, 69, 77),
        }
    }
}

/// View and pane settings for the desktop workbench.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct WorkspacePreferences {
    pub sidebar_width: f32,
    pub inspector_width: f32,
    pub sidebar_split: f32,
    pub show_grid: bool,
    pub show_rulers: bool,
    pub show_crosshair: bool,
    pub sidebar_visible: bool,
}

impl Default for WorkspacePreferences {
    fn default() -> Self {
        Self {
            sidebar_width: 244.,
            inspector_width: 268.,
            sidebar_split: 0.52,
            show_grid: true,
            show_rulers: false,
            show_crosshair: false,
            sidebar_visible: true,
        }
    }
}

/// Application preferences matching `AppPreferences.java` (`~/.config/logisim-evolution-rs/prefs.json`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AppPreferences {
    pub gate_shape: GateShape,
    pub default_appearance: CircuitAppearanceKind,
    pub probe_appearance: ProbeAppearance,
    pub sim_queue: SimQueueKind,
    pub memory_startup_unknown: bool,
    pub remove_unused_libraries: bool,
    pub move_keep_connect: bool,
    pub show_tick_rate: bool,
    pub show_halo: bool,
    pub dark_theme: bool,
    pub locale: String,
    pub autosave_enabled: bool,
    pub autosave_interval_secs: u64,
    pub hdl_type: HdlLanguage,
    pub vhdl_keywords_upper: bool,
    pub fpga_workspace: String,
    pub selected_board: String,
    pub suppress_gated_clock_warnings: bool,
    pub suppress_open_pin_warnings: bool,
    pub yosys_executable: String,
    pub quartus_tool_path: String,
    pub ise_tool_path: String,
    pub vivado_tool_path: String,
    pub openfpga_tool_path: String,
    #[serde(default)]
    pub workspace: WorkspacePreferences,
    pub window_width: u32,
    pub window_height: u32,
    pub window_x: Option<i32>,
    pub window_y: Option<i32>,
    pub recent_files: Vec<String>,
    pub colors: ThemeColors,
}

impl Default for AppPreferences {
    fn default() -> Self {
        Self {
            gate_shape: GateShape::Shaped,
            default_appearance: CircuitAppearanceKind::Evolution,
            probe_appearance: ProbeAppearance::NewPins,
            sim_queue: SimQueueKind::Priority,
            memory_startup_unknown: false,
            remove_unused_libraries: true,
            move_keep_connect: true,
            show_tick_rate: true,
            show_halo: true,
            dark_theme: true,
            locale: "en".to_string(),
            autosave_enabled: true,
            autosave_interval_secs: 60,
            hdl_type: HdlLanguage::Verilog,
            vhdl_keywords_upper: true,
            fpga_workspace: String::new(),
            selected_board: "BASYS3".to_string(),
            suppress_gated_clock_warnings: false,
            suppress_open_pin_warnings: false,
            yosys_executable: "yosys".to_string(),
            quartus_tool_path: String::new(),
            ise_tool_path: String::new(),
            vivado_tool_path: String::new(),
            openfpga_tool_path: String::new(),
            workspace: WorkspacePreferences::default(),
            window_width: 1440,
            window_height: 900,
            window_x: None,
            window_y: None,
            recent_files: Vec::new(),
            colors: ThemeColors::dark(),
        }
    }
}

impl AppPreferences {
    pub fn config_path() -> Option<PathBuf> {
        dirs::config_dir().map(|d| d.join("logisim-evolution-rs").join("prefs.json"))
    }

    pub fn load_or_default() -> Self {
        let Some(path) = Self::config_path() else {
            return Self::default();
        };
        std::fs::read_to_string(path)
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default()
    }

    pub fn save(&self) -> std::io::Result<()> {
        let Some(path) = Self::config_path() else {
            return Ok(());
        };
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let json = serde_json::to_string_pretty(self)
            .map_err(|e| std::io::Error::new(std::io::ErrorKind::Other, e))?;
        std::fs::write(path, json)
    }

    pub fn clear(&mut self) {
        *self = Self::default();
        let _ = self.save();
    }

    pub fn record_recent_file(&mut self, path: impl Into<String>) {
        let p = path.into();
        self.recent_files.retain(|x| x != &p);
        self.recent_files.insert(0, p);
        self.recent_files.truncate(10);
    }

    pub fn set_dark_theme(&mut self, dark: bool) {
        self.dark_theme = dark;
        self.colors = if dark {
            ThemeColors::dark()
        } else {
            ThemeColors::light()
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preferences_written_before_workspace_settings_keep_existing_values() {
        let mut original = AppPreferences::default();
        assert_eq!(original.hdl_type, HdlLanguage::Verilog);
        original.hdl_type = HdlLanguage::Vhdl;
        original.window_width = 1050;
        original.set_dark_theme(false);
        let mut legacy = serde_json::to_value(&original).unwrap();
        legacy.as_object_mut().unwrap().remove("workspace");
        let restored: AppPreferences = serde_json::from_value(legacy).unwrap();
        assert_eq!(restored, original);
    }

    #[test]
    fn dark_is_default_and_light_can_be_selected() {
        let mut prefs = AppPreferences::default();
        assert!(prefs.dark_theme);
        assert_eq!(prefs.colors, ThemeColors::dark());
        prefs.set_dark_theme(false);
        let saved = serde_json::to_string(&prefs).unwrap();
        let restored: AppPreferences = serde_json::from_str(&saved).unwrap();
        assert!(!restored.dark_theme);
        assert_eq!(restored.colors, ThemeColors::light());
    }
}
