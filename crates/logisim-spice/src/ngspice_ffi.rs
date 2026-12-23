use crate::error::SpiceError;
use libloading::{Library, Symbol};
use std::ffi::{CStr, CString, c_char, c_int, c_short, c_void};
use std::path::Path;
use std::sync::{Mutex, OnceLock};
use thevenin_types::{Complex, SimPlot, SimResult, SimVector};

#[repr(C)]
struct NgComplex {
    cx_real: f64,
    cx_imag: f64,
}

#[repr(C)]
struct VectorInfo {
    v_name: *mut c_char,
    v_type: c_int,
    v_flags: c_short,
    v_realdata: *mut f64,
    v_compdata: *mut NgComplex,
    v_length: c_int,
}

type SendCharFn = unsafe extern "C" fn(*mut c_char, c_int, *mut c_void) -> c_int;
type SendStatFn = unsafe extern "C" fn(*mut c_char, c_int, *mut c_void) -> c_int;
type ControlledExitFn = unsafe extern "C" fn(c_int, bool, bool, c_int, *mut c_void) -> c_int;
type SendDataFn = unsafe extern "C" fn(*mut c_void, c_int, c_int, *mut c_void) -> c_int;
type SendInitDataFn = unsafe extern "C" fn(*mut c_void, c_int, *mut c_void) -> c_int;
type BgThreadRunningFn = unsafe extern "C" fn(bool, c_int, *mut c_void) -> c_int;

type NgSpiceInitFn = unsafe extern "C" fn(
    Option<SendCharFn>,
    Option<SendStatFn>,
    Option<ControlledExitFn>,
    Option<SendDataFn>,
    Option<SendInitDataFn>,
    Option<BgThreadRunningFn>,
    *mut c_void,
) -> c_int;
type NgSpiceCommandFn = unsafe extern "C" fn(*mut c_char) -> c_int;
type NgSpiceCircFn = unsafe extern "C" fn(*mut *mut c_char) -> c_int;
type NgSpiceCurPlotFn = unsafe extern "C" fn() -> *mut c_char;
type NgSpiceAllPlotsFn = unsafe extern "C" fn() -> *mut *mut c_char;
type NgSpiceAllVecsFn = unsafe extern "C" fn(*mut c_char) -> *mut *mut c_char;
type NgGetVecInfoFn = unsafe extern "C" fn(*mut c_char) -> *mut VectorInfo;

struct CallbackLogs {
    lines: Vec<String>,
    exited: Option<i32>,
}

struct NgspiceRuntime {
    _lib: Library,
    init_fn: NgSpiceInitFn,
    command_fn: NgSpiceCommandFn,
    circ_fn: NgSpiceCircFn,
    cur_plot_fn: NgSpiceCurPlotFn,
    all_plots_fn: NgSpiceAllPlotsFn,
    all_vecs_fn: NgSpiceAllVecsFn,
    get_vec_info_fn: NgGetVecInfoFn,
    logs_ptr: *mut CallbackLogs,
    initialized: bool,
}

unsafe impl Send for NgspiceRuntime {}

unsafe extern "C" fn cb_send_char(
    msg: *mut c_char,
    _ident: c_int,
    user_data: *mut c_void,
) -> c_int {
    if msg.is_null() || user_data.is_null() {
        return 0;
    }
    let logs = unsafe { &mut *(user_data as *mut CallbackLogs) };
    let text = unsafe { CStr::from_ptr(msg) }.to_string_lossy().into_owned();
    let trimmed = text.trim();
    if !trimmed.is_empty() {
        logs.lines.push(trimmed.to_string());
    }
    0
}

unsafe extern "C" fn cb_send_stat(
    _msg: *mut c_char,
    _ident: c_int,
    _user_data: *mut c_void,
) -> c_int {
    0
}

unsafe extern "C" fn cb_controlled_exit(
    status: c_int,
    _immediate: bool,
    _quit: bool,
    _ident: c_int,
    user_data: *mut c_void,
) -> c_int {
    if !user_data.is_null() {
        let logs = unsafe { &mut *(user_data as *mut CallbackLogs) };
        logs.exited = Some(status);
    }
    0
}

static NGSPICE_LOCK: OnceLock<Mutex<Option<NgspiceRuntime>>> = OnceLock::new();

#[cfg(target_os = "linux")]
fn ensure_c_numeric_locale() {
    unsafe extern "C" {
        fn setlocale(category: c_int, locale: *const c_char) -> *mut c_char;
    }
    const LC_NUMERIC_LINUX: c_int = 1;
    unsafe {
        setlocale(LC_NUMERIC_LINUX, b"C\0".as_ptr().cast());
    }
}

#[cfg(not(target_os = "linux"))]
fn ensure_c_numeric_locale() {}

fn load_ngspice_library() -> Result<Library, SpiceError> {
    let candidates: Vec<String> = if let Ok(p) = std::env::var("NGSPICE_LIBRARY_PATH") {
        vec![p]
    } else {
        #[cfg(target_os = "linux")]
        {
            vec![
                "libngspice.so".into(),
                "libngspice.so.0".into(),
                "/usr/lib/x86_64-linux-gnu/libngspice.so".into(),
                "/usr/lib/libngspice.so".into(),
            ]
        }
        #[cfg(target_os = "macos")]
        {
            vec![
                "libngspice.dylib".into(),
                "/opt/homebrew/lib/libngspice.dylib".into(),
                "/usr/local/lib/libngspice.dylib".into(),
            ]
        }
        #[cfg(target_os = "windows")]
        {
            vec!["ngspice.dll".into()]
        }
    };

    for cand in &candidates {
        if let Ok(lib) = unsafe { Library::new(cand) } {
            return Ok(lib);
        }
    }
    Err(SpiceError::Ngspice(format!(
        "Could not locate shared ngspice library (tried: {})",
        candidates.join(", ")
    )))
}

fn with_ngspice_runtime<R>(
    f: impl FnOnce(&mut NgspiceRuntime) -> Result<R, SpiceError>,
) -> Result<R, SpiceError> {
    let mutex = NGSPICE_LOCK.get_or_init(|| Mutex::new(None));
    let mut guard = mutex
        .lock()
        .map_err(|_| SpiceError::Ngspice("ngspice runtime mutex poisoned".into()))?;

    if guard.is_none() {
        let lib = load_ngspice_library()?;
        unsafe {
            let init_fn: Symbol<NgSpiceInitFn> = lib
                .get(b"ngSpice_Init\0")
                .map_err(|e| SpiceError::Ngspice(e.to_string()))?;
            let command_fn: Symbol<NgSpiceCommandFn> = lib
                .get(b"ngSpice_Command\0")
                .map_err(|e| SpiceError::Ngspice(e.to_string()))?;
            let circ_fn: Symbol<NgSpiceCircFn> = lib
                .get(b"ngSpice_Circ\0")
                .map_err(|e| SpiceError::Ngspice(e.to_string()))?;
            let cur_plot_fn: Symbol<NgSpiceCurPlotFn> = lib
                .get(b"ngSpice_CurPlot\0")
                .map_err(|e| SpiceError::Ngspice(e.to_string()))?;
            let all_plots_fn: Symbol<NgSpiceAllPlotsFn> = lib
                .get(b"ngSpice_AllPlots\0")
                .map_err(|e| SpiceError::Ngspice(e.to_string()))?;
            let all_vecs_fn: Symbol<NgSpiceAllVecsFn> = lib
                .get(b"ngSpice_AllVecs\0")
                .map_err(|e| SpiceError::Ngspice(e.to_string()))?;
            let get_vec_info_fn: Symbol<NgGetVecInfoFn> = lib
                .get(b"ngGet_Vec_Info\0")
                .map_err(|e| SpiceError::Ngspice(e.to_string()))?;

            let logs_ptr = Box::into_raw(Box::new(CallbackLogs {
                lines: Vec::new(),
                exited: None,
            }));

            *guard = Some(NgspiceRuntime {
                init_fn: *init_fn,
                command_fn: *command_fn,
                circ_fn: *circ_fn,
                cur_plot_fn: *cur_plot_fn,
                all_plots_fn: *all_plots_fn,
                all_vecs_fn: *all_vecs_fn,
                get_vec_info_fn: *get_vec_info_fn,
                _lib: lib,
                logs_ptr,
                initialized: false,
            });
        }
    }

    let rt = guard.as_mut().expect("runtime initialized");
    ensure_c_numeric_locale();
    if !rt.initialized {
        let rc = unsafe {
            (rt.init_fn)(
                Some(cb_send_char),
                Some(cb_send_stat),
                Some(cb_controlled_exit),
                None,
                None,
                None,
                rt.logs_ptr.cast(),
            )
        };
        if rc != 0 {
            return Err(SpiceError::Ngspice(format!("ngSpice_Init returned {rc}")));
        }
        rt.initialized = true;
    }

    f(rt)
}

/// Returns `true` if a system `libngspice` shared library can be loaded and initialized.
pub fn is_ngspice_available() -> bool {
    with_ngspice_runtime(|_| Ok(())).is_ok()
}

/// Executes a SPICE netlist through system `libngspice` (`sharedspice.h` FFI via `libloading`),
/// enabling LTspice dialect compatibility (`set ngbehavior=ltpsa`), and extracts every non-const
/// analysis plot into a [`SimResult`].
pub fn run_ngspice_shared(
    deck: &str,
    work_dir: Option<&Path>,
) -> Result<(SimResult, Vec<String>), SpiceError> {
    with_ngspice_runtime(|rt| {
        let logs = unsafe { &mut *rt.logs_ptr };
        logs.lines.clear();
        logs.exited = None;

        // Clean prior circuit/plots inside shared ngspice state
        let _ = exec_cmd(rt, "remcirc");
        let _ = exec_cmd(rt, "destroy all");
        let _ = exec_cmd(rt, "set ngbehavior=ltpsa");
        if let Some(dir) = work_dir {
            if let Some(s) = dir.to_str() {
                let escaped = s.replace('"', "\\\"");
                let _ = exec_cmd(rt, &format!("cd \"{escaped}\""));
            }
        }

        // Convert deck to null-terminated C strings ending with `.end` + NULL
        let mut c_lines: Vec<CString> = Vec::new();
        let mut has_end = false;
        for raw in deck.lines() {
            let line = raw.trim_end_matches('\r');
            if line.trim().eq_ignore_ascii_case(".end") {
                has_end = true;
            }
            if let Ok(cs) = CString::new(line) {
                c_lines.push(cs);
            }
        }
        if !has_end {
            c_lines.push(CString::new(".end").expect("valid"));
        }
        let mut ptrs: Vec<*mut c_char> = c_lines.iter().map(|s| s.as_ptr() as *mut c_char).collect();
        ptrs.push(std::ptr::null_mut());

        let circ_rc = unsafe { (rt.circ_fn)(ptrs.as_mut_ptr()) };
        if circ_rc != 0 {
            let captured = logs.lines.clone();
            return Err(SpiceError::Ngspice(format!(
                "ngSpice_Circ failed ({circ_rc}): {}",
                captured.join(" | ")
            )));
        }

        let run_rc = exec_cmd(rt, "run");
        if run_rc != 0 {
            let captured = logs.lines.clone();
            return Err(SpiceError::Ngspice(format!(
                "ngspice `run` failed ({run_rc}): {}",
                captured.join(" | ")
            )));
        }

        // Collect all plots except ngspice's constant `const` plot
        let mut plot_names = read_c_string_array(unsafe { (rt.all_plots_fn)() });
        if plot_names.is_empty() {
            let cur = unsafe { (rt.cur_plot_fn)() };
            if !cur.is_null() {
                plot_names.push(unsafe { CStr::from_ptr(cur) }.to_string_lossy().into_owned());
            }
        }
        // `ngSpice_AllPlots` returns newest-first; reverse to chronological order
        plot_names.reverse();

        let mut plots = Vec::new();
        for pname in plot_names {
            if pname == "const" {
                continue;
            }
            let Ok(cpname) = CString::new(pname.as_str()) else {
                continue;
            };
            let vec_names = read_c_string_array(unsafe { (rt.all_vecs_fn)(cpname.as_ptr() as *mut c_char) });
            let mut vecs = Vec::new();
            for vname in vec_names {
                let full_name = format!("{pname}.{vname}");
                let Ok(cname) = CString::new(full_name.as_str()) else {
                    continue;
                };
                let info_ptr = unsafe { (rt.get_vec_info_fn)(cname.as_ptr() as *mut c_char) };
                if info_ptr.is_null() {
                    continue;
                }
                let info = unsafe { &*info_ptr };
                let len = (info.v_length.max(0)) as usize;
                let lower = vname.to_ascii_lowercase();
                // ngspice names node voltages as bare node names ("out") instead of "v(out)";
                // normalize voltage nodes (`SV_VOLTAGE = 3`) so reports match `thevenin` uniformly.
                let axis = matches!(lower.as_str(),
                    "time" | "frequency" | "freq" | "v-sweep" | "i-sweep" | "temp-sweep");
                let canonical_name = if !axis && (info.v_type == 3
                    || (!lower.starts_with("v(")
                        && !lower.contains('#')))
                    && !lower.starts_with("i(")
                {
                    format!("v({vname})")
                } else {
                    vname
                };
                let is_complex = !info.v_compdata.is_null();
                if is_complex {
                    let slice = unsafe { std::slice::from_raw_parts(info.v_compdata, len) };
                    let data = slice
                        .iter()
                        .map(|c| Complex::new(c.cx_real, c.cx_imag))
                        .collect();
                    vecs.push(SimVector::complex(canonical_name, data));
                } else if !info.v_realdata.is_null() {
                    let slice = unsafe { std::slice::from_raw_parts(info.v_realdata, len) };
                    vecs.push(SimVector::real(canonical_name, slice.to_vec()));
                }
            }
            // ngSpice_AllVecs does not guarantee scale-first ordering.
            if let Some(index) = vecs.iter().position(|v| matches!(v.name.to_ascii_lowercase().as_str(),
                "time" | "frequency" | "freq" | "v-sweep" | "i-sweep" | "temp-sweep")) {
                vecs[..=index].rotate_right(1);
            }
            if !vecs.is_empty() {
                plots.push(SimPlot { name: pname, vecs });
            }
        }

        if plots.is_empty() {
            return Err(SpiceError::Ngspice(format!(
                "ngspice produced no result plots. Log: {}",
                logs.lines.join(" | ")
            )));
        }

        Ok((SimResult { plots }, logs.lines.clone()))
    })
}

fn exec_cmd(rt: &NgspiceRuntime, cmd: &str) -> c_int {
    let Ok(cs) = CString::new(cmd) else {
        return -1;
    };
    unsafe { (rt.command_fn)(cs.as_ptr() as *mut c_char) }
}

fn read_c_string_array(mut ptr: *mut *mut c_char) -> Vec<String> {
    let mut out = Vec::new();
    if ptr.is_null() {
        return out;
    }
    unsafe {
        while !(*ptr).is_null() {
            out.push(CStr::from_ptr(*ptr).to_string_lossy().into_owned());
            ptr = ptr.add(1);
        }
    }
    out
}
