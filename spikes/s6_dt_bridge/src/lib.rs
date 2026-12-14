//! Hand-written FFI to `dtbridge.dll`. The public header is `c/dtbridge.h`.
//! Bindgen is not used: the stable surface is a dozen C functions, and the
//! MinGW DLL is loaded at runtime so the MSVC Rust toolchain does not need
//! an import library.

use std::ffi::{CStr, CString};
use std::os::windows::ffi::OsStrExt;
use std::path::Path;
use std::ptr;

const LOAD_WITH_ALTERED_SEARCH_PATH: u32 = 0x0000_0008;
const SEM_FAILCRITICALERRORS: u32 = 0x0001;
const SEM_NOGPFAULTERRORBOX: u32 = 0x0002;
const SEM_NOOPENFILEERRORBOX: u32 = 0x8000;

unsafe extern "system" {
    fn LoadLibraryExW(name: *const u16, file: *mut std::ffi::c_void, flags: u32) -> *mut std::ffi::c_void;
    fn GetProcAddress(module: *mut std::ffi::c_void, name: *const u8) -> *mut std::ffi::c_void;
    fn FreeLibrary(module: *mut std::ffi::c_void) -> i32;
    fn SetErrorMode(mode: u32) -> u32;
}

type InitFn = unsafe extern "C" fn(*const i8, *const i8, *const i8) -> i32;
type LoadFn = unsafe extern "C" fn(*const i8) -> i32;
type ApplyFn = unsafe extern "C" fn(i32, *const i8) -> i32;
type SetParamFn = unsafe extern "C" fn(i32, *const i8, *const i8, f64) -> i32;
type GetParamFn = unsafe extern "C" fn(i32, *const i8, *const i8, *mut f64) -> i32;
type SetEnabledFn = unsafe extern "C" fn(i32, *const i8, i32) -> i32;
type RenderFn = unsafe extern "C" fn(i32, i32, i32, *mut f32, usize, *mut i32, *mut i32) -> i32;
type RenderFilterFn =
    unsafe extern "C" fn(i32, i32, i32, *const i8, *mut f32, usize, *mut i32, *mut i32) -> i32;
type HistoryFn = unsafe extern "C" fn(i32, *mut i8, usize) -> i32;
type ShutdownFn = unsafe extern "C" fn();
type LastErrFn = unsafe extern "C" fn() -> *const i8;

pub struct Bridge {
    module: *mut std::ffi::c_void,
    init: InitFn,
    load: LoadFn,
    apply_xmp: ApplyFn,
    set_param: SetParamFn,
    get_param: GetParamFn,
    set_enabled: SetEnabledFn,
    render: RenderFn,
    render_filter: RenderFilterFn,
    history: HistoryFn,
    shutdown: ShutdownFn,
    last_error: LastErrFn,
    inited: bool,
}

#[derive(Debug)]
pub struct DtError(pub String);

impl std::fmt::Display for DtError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}
impl std::error::Error for DtError {}

pub type Result<T> = std::result::Result<T, DtError>;

fn err(msg: impl Into<String>) -> DtError {
    DtError(msg.into())
}

fn wide(path: &str) -> Vec<u16> {
    std::ffi::OsStr::new(path).encode_wide().chain(std::iter::once(0)).collect()
}

fn cstr(s: &str) -> Result<CString> {
    CString::new(s).map_err(|_| err(format!("path contains a nul: {s}")))
}

unsafe fn symbol<T>(module: *mut std::ffi::c_void, name: &str) -> Result<T> {
    let c = CString::new(name).map_err(|_| err("bad symbol"))?;
    let p = unsafe { GetProcAddress(module, c.as_ptr() as *const u8) };
    if p.is_null() {
        return Err(err(format!("missing export {name}")));
    }
    Ok(unsafe { std::mem::transmute_copy::<*mut std::ffi::c_void, T>(&p) })
}

/// Prepend directories so LoadLibrary can see libdarktable.dll and the UCRT64
/// runtime (glib, gtk, libgomp, ...). Does not open a window.
pub fn prepend_dll_path(dirs: &[&str]) {
    let old = std::env::var_os("PATH").unwrap_or_default();
    let mut path = std::ffi::OsString::new();
    for d in dirs {
        if path.len() > 0 {
            path.push(";");
        }
        path.push(d);
    }
    if !old.is_empty() {
        path.push(";");
        path.push(old);
    }
    unsafe { std::env::set_var("PATH", path) };
}

impl Bridge {
    pub fn open(dll: &Path) -> Result<Self> {
        let abs = if dll.is_absolute() {
            dll.display().to_string()
        } else {
            std::env::current_dir()
                .map_err(|e| err(e.to_string()))?
                .join(dll)
                .display()
                .to_string()
        };
        unsafe {
            SetErrorMode(SEM_FAILCRITICALERRORS | SEM_NOGPFAULTERRORBOX | SEM_NOOPENFILEERRORBOX);
        }
        let w = wide(&abs);
        let module = unsafe { LoadLibraryExW(w.as_ptr(), ptr::null_mut(), LOAD_WITH_ALTERED_SEARCH_PATH) };
        if module.is_null() {
            return Err(err(format!("LoadLibraryExW failed for {abs}")));
        }
        unsafe {
            let init = symbol(module, "dtb_init")?;
            let load = symbol(module, "dtb_load")?;
            let apply_xmp = symbol(module, "dtb_apply_xmp")?;
            let set_param = symbol(module, "dtb_set_param")?;
            let get_param = symbol(module, "dtb_get_param")?;
            let set_enabled = symbol(module, "dtb_set_enabled")?;
            let render = symbol(module, "dtb_render")?;
            let render_filter = symbol(module, "dtb_render_filter")?;
            let history = symbol(module, "dtb_history")?;
            let shutdown = symbol(module, "dtb_shutdown")?;
            let last_error = symbol(module, "dtb_last_error")?;
            Ok(Self {
                module,
                init,
                load,
                apply_xmp,
                set_param,
                get_param,
                set_enabled,
                render,
                render_filter,
                history,
                shutdown,
                last_error,
                inited: false,
            })
        }
    }

    fn explain(&self, what: &str, rc: i32) -> DtError {
        let detail = unsafe {
            let p = (self.last_error)();
            if p.is_null() {
                String::new()
            } else {
                CStr::from_ptr(p).to_string_lossy().into_owned()
            }
        };
        err(format!("{what} failed ({rc}): {detail}"))
    }

    pub fn init(&mut self, datadir: &str, configdir: &str, cachedir: &str) -> Result<()> {
        let d = cstr(datadir)?;
        let c = cstr(configdir)?;
        let k = cstr(cachedir)?;
        let rc = unsafe { (self.init)(d.as_ptr(), c.as_ptr(), k.as_ptr()) };
        if rc != 0 {
            return Err(self.explain("dtb_init", rc));
        }
        self.inited = true;
        Ok(())
    }

    pub fn load_image(&self, path: &str) -> Result<i32> {
        let p = cstr(path)?;
        let id = unsafe { (self.load)(p.as_ptr()) };
        if id <= 0 {
            return Err(self.explain("dtb_load", id));
        }
        Ok(id)
    }

    pub fn apply_xmp(&self, id: i32, path: &str) -> Result<()> {
        let p = cstr(path)?;
        let rc = unsafe { (self.apply_xmp)(id, p.as_ptr()) };
        if rc != 0 {
            return Err(self.explain("dtb_apply_xmp", rc));
        }
        Ok(())
    }

    pub fn set_param(&self, id: i32, module: &str, field: &str, value: f64) -> Result<()> {
        let m = cstr(module)?;
        let f = cstr(field)?;
        let rc = unsafe { (self.set_param)(id, m.as_ptr(), f.as_ptr(), value) };
        if rc != 0 {
            return Err(self.explain("dtb_set_param", rc));
        }
        Ok(())
    }

    pub fn get_param(&self, id: i32, module: &str, field: &str) -> Result<f64> {
        let m = cstr(module)?;
        let f = cstr(field)?;
        let mut out = 0.0;
        let rc = unsafe { (self.get_param)(id, m.as_ptr(), f.as_ptr(), &mut out) };
        if rc != 0 {
            return Err(self.explain("dtb_get_param", rc));
        }
        Ok(out)
    }

    pub fn set_enabled(&self, id: i32, module: &str, enabled: bool) -> Result<()> {
        let m = cstr(module)?;
        let rc = unsafe { (self.set_enabled)(id, m.as_ptr(), if enabled { 1 } else { 0 }) };
        if rc != 0 {
            return Err(self.explain("dtb_set_enabled", rc));
        }
        Ok(())
    }

    pub fn render(&self, id: i32, max_w: i32, max_h: i32, buf: &mut [f32]) -> Result<(i32, i32)> {
        let mut w = 0i32;
        let mut h = 0i32;
        let rc = unsafe {
            (self.render)(
                id,
                max_w,
                max_h,
                buf.as_mut_ptr(),
                buf.len() * std::mem::size_of::<f32>(),
                &mut w,
                &mut h,
            )
        };
        if rc != 0 {
            return Err(self.explain("dtb_render", rc));
        }
        Ok((w, h))
    }

    pub fn render_filter(
        &self,
        id: i32,
        max_w: i32,
        max_h: i32,
        filter: Option<&str>,
        buf: &mut [f32],
    ) -> Result<(i32, i32)> {
        let filter_c = match filter {
            Some(s) => Some(cstr(s)?),
            None => None,
        };
        let fp = filter_c.as_ref().map(|c| c.as_ptr()).unwrap_or(ptr::null());
        let mut w = 0i32;
        let mut h = 0i32;
        let rc = unsafe {
            (self.render_filter)(
                id,
                max_w,
                max_h,
                fp,
                buf.as_mut_ptr(),
                buf.len() * std::mem::size_of::<f32>(),
                &mut w,
                &mut h,
            )
        };
        if rc != 0 {
            return Err(self.explain("dtb_render", rc));
        }
        Ok((w, h))
    }

    pub fn history(&self, id: i32) -> Result<String> {
        let mut buf = vec![0i8; 8192];
        let rc = unsafe { (self.history)(id, buf.as_mut_ptr(), buf.len()) };
        if rc != 0 {
            return Err(self.explain("dtb_history", rc));
        }
        let n = buf.iter().position(|b| *b == 0).unwrap_or(buf.len());
        let bytes: Vec<u8> = buf[..n].iter().map(|c| *c as u8).collect();
        Ok(String::from_utf8_lossy(&bytes).into_owned())
    }

    pub fn shutdown(&mut self) {
        if self.inited {
            unsafe { (self.shutdown)() };
            self.inited = false;
        }
    }
}

impl Drop for Bridge {
    fn drop(&mut self) {
        self.shutdown();
        if !self.module.is_null() {
            unsafe { FreeLibrary(self.module) };
            self.module = ptr::null_mut();
        }
    }
}
