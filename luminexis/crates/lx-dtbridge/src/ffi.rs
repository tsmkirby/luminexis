//! Dynamic load of `dtbridge.dll`. The MinGW DLL is not linked into the
//! MSVC Rust crate; `LoadLibraryExW` brings it in at runtime.

use std::ffi::{c_char, c_void, CStr, CString};
use std::os::windows::ffi::OsStrExt;
use std::path::Path;
use std::ptr;

const LOAD_WITH_ALTERED_SEARCH_PATH: u32 = 0x0000_0008;
const LOAD_LIBRARY_SEARCH_SYSTEM32: u32 = 0x0000_0800;
const LOAD_LIBRARY_SEARCH_USER_DIRS: u32 = 0x0000_0400;
const SEM_FAILCRITICALERRORS: u32 = 0x0001;
const SEM_NOGPFAULTERRORBOX: u32 = 0x0002;
const SEM_NOOPENFILEERRORBOX: u32 = 0x8000;

unsafe extern "system" {
    fn LoadLibraryExW(name: *const u16, file: *mut c_void, flags: u32) -> *mut c_void;
    fn GetProcAddress(module: *mut c_void, name: *const u8) -> *mut c_void;
    fn FreeLibrary(module: *mut c_void) -> i32;
    fn SetErrorMode(mode: u32) -> u32;
    fn SetDllDirectoryW(path: *const u16) -> i32;
    fn SetDefaultDllDirectories(flags: u32) -> i32;
    fn AddDllDirectory(path: *const u16) -> *mut c_void;
}

type InitFn = unsafe extern "C" fn(*const c_char, *const c_char, *const c_char) -> i32;
type LoadFn = unsafe extern "C" fn(*const c_char) -> i32;
type ApplyFn = unsafe extern "C" fn(i32, *const c_char) -> i32;
type SetParamFn = unsafe extern "C" fn(i32, *const c_char, *const c_char, f64) -> i32;
type GetParamFn = unsafe extern "C" fn(i32, *const c_char, *const c_char, *mut f64) -> i32;
type SetEnabledFn = unsafe extern "C" fn(i32, *const c_char, i32) -> i32;
type RenderFn = unsafe extern "C" fn(i32, i32, i32, *mut f32, usize, *mut i32, *mut i32) -> i32;
type RenderFilterFn =
    unsafe extern "C" fn(i32, i32, i32, *const c_char, *mut f32, usize, *mut i32, *mut i32) -> i32;
type RenderExportFn =
    unsafe extern "C" fn(i32, i32, i32, i32, f64, *mut f32, usize, *mut i32, *mut i32) -> i32;
type AddModuleFn = unsafe extern "C" fn(i32, *const c_char) -> i32;
type PreviewOpenFn = unsafe extern "C" fn(i32, i32, i32) -> i32;
type PreviewRenderFn = unsafe extern "C" fn(i32, *mut f32, usize, *mut i32, *mut i32, i64) -> i32;
type PreviewCloseFn = unsafe extern "C" fn(i32) -> i32;
type PreviewStatsFn = unsafe extern "C" fn(i32, *mut i64, *mut i64, *mut i64, *mut i64) -> i32;
type PreviewSourceSizeFn = unsafe extern "C" fn(i32, *mut i32, *mut i32) -> i32;
type TraceFn = unsafe extern "C" fn(i32);
type HistoryFn = unsafe extern "C" fn(i32, *mut c_char, usize) -> i32;
type ShutdownFn = unsafe extern "C" fn();
type LastErrFn = unsafe extern "C" fn() -> *const c_char;

/// Matches `dtb_roi` in `dtbridge.h`.
#[repr(C)]
pub(crate) struct CRoi {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
    pub scale: f32,
}

pub(crate) type ProcessCb = unsafe extern "C" fn(
    *const f32,
    *mut f32,
    *const CRoi,
    *const CRoi,
    f32,
    i32,
    *const c_void,
    usize,
    *mut f32,
    *mut c_void,
) -> i32;
type SwapFn = unsafe extern "C" fn(*const c_char, ProcessCb, *mut c_void) -> i32;
type UnswapFn = unsafe extern "C" fn(*const c_char) -> i32;

pub(crate) enum FfiError {
    Msg(String),
    TooSmall { floats: usize, w: i32, h: i32 },
}

impl std::fmt::Display for FfiError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            FfiError::Msg(m) => f.write_str(m),
            FfiError::TooSmall { floats, w, h } => {
                write!(f, "render buffer too small for {w}x{h} ({floats} floats)")
            }
        }
    }
}

pub(crate) struct Bridge {
    module: *mut c_void,
    init: InitFn,
    load: LoadFn,
    apply_xmp: ApplyFn,
    set_param: SetParamFn,
    get_param: GetParamFn,
    set_enabled: SetEnabledFn,
    render_filter: RenderFilterFn,
    render_export: Option<RenderExportFn>,
    history: HistoryFn,
    add_module: AddModuleFn,
    preview_open: PreviewOpenFn,
    preview_render: PreviewRenderFn,
    preview_close: PreviewCloseFn,
    preview_stats: PreviewStatsFn,
    preview_source_size: Option<PreviewSourceSizeFn>,
    trace_pipe: TraceFn,
    swap_process: SwapFn,
    swap_xtrans: Option<SwapFn>,
    unswap_process: UnswapFn,
    shutdown: ShutdownFn,
    last_error: LastErrFn,
    inited: bool,
}

fn wide_path(path: &Path) -> Vec<u16> {
    path.as_os_str().encode_wide().chain(std::iter::once(0)).collect()
}

fn cstr(s: &str) -> Result<CString, FfiError> {
    CString::new(s).map_err(|_| FfiError::Msg(format!("string contains a nul: {s}")))
}

/// Suppress the Windows missing-DLL dialog, then make `bin` the only
/// non-system directory later `LoadLibrary` calls will search.
pub(crate) fn prepare_dll_search(bin: &Path) -> Result<(), FfiError> {
    unsafe {
        SetErrorMode(SEM_FAILCRITICALERRORS | SEM_NOGPFAULTERRORBOX | SEM_NOOPENFILEERRORBOX);
    }
    let wide = wide_path(bin);
    unsafe {
        if SetDllDirectoryW(wide.as_ptr()) == 0 {
            return Err(FfiError::Msg(format!(
                "SetDllDirectoryW failed for {}",
                bin.display()
            )));
        }
        if SetDefaultDllDirectories(LOAD_LIBRARY_SEARCH_SYSTEM32 | LOAD_LIBRARY_SEARCH_USER_DIRS) == 0
        {
            return Err(FfiError::Msg("SetDefaultDllDirectories failed".into()));
        }
        if AddDllDirectory(wide.as_ptr()).is_null() {
            return Err(FfiError::Msg(format!(
                "AddDllDirectory failed for {}",
                bin.display()
            )));
        }
    }
    let old = std::env::var_os("PATH").unwrap_or_default();
    let mut path = std::ffi::OsString::from(bin.as_os_str());
    path.push(";");
    path.push(&old);
    unsafe { std::env::set_var("PATH", &path) };
    Ok(())
}

unsafe fn symbol<T>(module: *mut c_void, name: &str) -> Result<T, FfiError> {
    let c = CString::new(name).map_err(|_| FfiError::Msg("bad symbol".into()))?;
    let p = unsafe { GetProcAddress(module, c.as_ptr() as *const u8) };
    if p.is_null() {
        return Err(FfiError::Msg(format!("missing export {name}")));
    }
    Ok(unsafe { std::mem::transmute_copy(&p) })
}

fn parse_too_small(detail: &str) -> Option<FfiError> {
    let bytes_s = detail.split("need ").nth(1)?.split(" bytes").next()?.trim();
    let bytes: usize = bytes_s.parse().ok()?;
    let dims = detail.split(" for ").nth(1)?.trim();
    let (w, h) = dims.split_once('x')?;
    let w: i32 = w.trim().parse().ok()?;
    let h: i32 = h.trim().parse().ok()?;
    if !bytes.is_multiple_of(4) {
        return None;
    }
    Some(FfiError::TooSmall {
        floats: bytes / 4,
        w,
        h,
    })
}

impl Bridge {
    pub(crate) fn open(dll: &Path) -> Result<Self, FfiError> {
        unsafe {
            SetErrorMode(SEM_FAILCRITICALERRORS | SEM_NOGPFAULTERRORBOX | SEM_NOOPENFILEERRORBOX);
        }
        let wide = wide_path(dll);
        let module = unsafe { LoadLibraryExW(wide.as_ptr(), ptr::null_mut(), LOAD_WITH_ALTERED_SEARCH_PATH) };
        if module.is_null() {
            return Err(FfiError::Msg(format!(
                "LoadLibraryExW failed for {}",
                dll.display()
            )));
        }
        unsafe {
            let init = symbol(module, "dtb_init")?;
            let load = symbol(module, "dtb_load")?;
            let apply_xmp = symbol(module, "dtb_apply_xmp")?;
            let set_param = symbol(module, "dtb_set_param")?;
            let get_param = symbol(module, "dtb_get_param")?;
            let set_enabled = symbol(module, "dtb_set_enabled")?;
            let render = symbol::<RenderFn>(module, "dtb_render")?;
            let render_filter = symbol(module, "dtb_render_filter")?;
            let render_export = symbol(module, "dtb_render_export").ok();
            let history = symbol(module, "dtb_history")?;
            let add_module = symbol(module, "dtb_add_module")?;
            let preview_open = symbol(module, "dtb_preview_open")?;
            let preview_render = symbol(module, "dtb_preview_render")?;
            let preview_close = symbol(module, "dtb_preview_close")?;
            let preview_stats = symbol(module, "dtb_preview_stats")?;
            let preview_source_size = symbol(module, "dtb_preview_source_size").ok();
            let trace_pipe = symbol(module, "dtb_trace_pipe")?;
            let swap_process = symbol(module, "dtb_swap_process")?;
            let swap_xtrans = symbol(module, "dtb_swap_xtrans").ok();
            let unswap_process = symbol(module, "dtb_unswap_process")?;
            let shutdown = symbol(module, "dtb_shutdown")?;
            let last_error = symbol(module, "dtb_last_error")?;
            let _ = render;
            Ok(Self {
                module,
                init,
                load,
                apply_xmp,
                set_param,
                get_param,
                set_enabled,
                render_filter,
                render_export,
                history,
                add_module,
                preview_open,
                preview_render,
                preview_close,
                preview_stats,
                preview_source_size,
                trace_pipe,
                swap_process,
                swap_xtrans,
                unswap_process,
                shutdown,
                last_error,
                inited: false,
            })
        }
    }

    fn detail(&self) -> String {
        unsafe {
            let p = (self.last_error)();
            if p.is_null() {
                String::new()
            } else {
                CStr::from_ptr(p).to_string_lossy().into_owned()
            }
        }
    }

    fn fail(&self, what: &str, rc: i32) -> FfiError {
        let detail = self.detail();
        if rc == -2 {
            if let Some(err) = parse_too_small(&detail) {
                return err;
            }
        }
        FfiError::Msg(format!("{what} failed ({rc}): {detail}"))
    }

    pub(crate) fn init(&mut self, datadir: &str, configdir: &str, cachedir: &str) -> Result<(), FfiError> {
        let d = cstr(datadir)?;
        let c = cstr(configdir)?;
        let k = cstr(cachedir)?;
        let rc = unsafe { (self.init)(d.as_ptr(), c.as_ptr(), k.as_ptr()) };
        if rc != 0 {
            return Err(self.fail("dtb_init", rc));
        }
        self.inited = true;
        Ok(())
    }

    pub(crate) fn load_image(&self, path: &str) -> Result<i32, FfiError> {
        let p = cstr(path)?;
        let id = unsafe { (self.load)(p.as_ptr()) };
        if id <= 0 {
            return Err(self.fail("dtb_load", id));
        }
        Ok(id)
    }

    pub(crate) fn apply_xmp(&self, id: i32, path: &str) -> Result<(), FfiError> {
        let p = cstr(path)?;
        let rc = unsafe { (self.apply_xmp)(id, p.as_ptr()) };
        if rc != 0 {
            return Err(self.fail("dtb_apply_xmp", rc));
        }
        Ok(())
    }

    pub(crate) fn set_param(&self, id: i32, module: &str, field: &str, value: f64) -> Result<(), FfiError> {
        let m = cstr(module)?;
        let f = cstr(field)?;
        let rc = unsafe { (self.set_param)(id, m.as_ptr(), f.as_ptr(), value) };
        if rc != 0 {
            return Err(self.fail("dtb_set_param", rc));
        }
        Ok(())
    }

    pub(crate) fn get_param(&self, id: i32, module: &str, field: &str) -> Result<f64, FfiError> {
        let m = cstr(module)?;
        let f = cstr(field)?;
        let mut out = 0.0;
        let rc = unsafe { (self.get_param)(id, m.as_ptr(), f.as_ptr(), &mut out) };
        if rc != 0 {
            return Err(self.fail("dtb_get_param", rc));
        }
        Ok(out)
    }

    pub(crate) fn set_enabled(&self, id: i32, module: &str, enabled: bool) -> Result<(), FfiError> {
        let m = cstr(module)?;
        let rc = unsafe { (self.set_enabled)(id, m.as_ptr(), if enabled { 1 } else { 0 }) };
        if rc != 0 {
            return Err(self.fail("dtb_set_enabled", rc));
        }
        Ok(())
    }

    pub(crate) fn add_module(&self, id: i32, module: &str) -> Result<(), FfiError> {
        let m = cstr(module)?;
        let rc = unsafe { (self.add_module)(id, m.as_ptr()) };
        if rc != 0 {
            return Err(self.fail("dtb_add_module", rc));
        }
        Ok(())
    }

    pub(crate) fn render_filter(
        &self,
        id: i32,
        max_w: i32,
        max_h: i32,
        filter: Option<&str>,
        buf: &mut [f32],
    ) -> Result<(i32, i32), FfiError> {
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
            return Err(self.fail("dtb_render", rc));
        }
        Ok((w, h))
    }

    pub(crate) fn render_export(
        &self,
        id: i32,
        bounds: (i32, i32),
        upscale: bool,
        scale: f64,
        buf: &mut [f32],
    ) -> Result<(i32, i32), FfiError> {
        let render = self.render_export.ok_or_else(|| {
            FfiError::Msg("The darktable runtime needs an updated dtbridge.dll for export".into())
        })?;
        let (mut w, mut h) = (0, 0);
        let rc = unsafe {
            render(
                id,
                bounds.0,
                bounds.1,
                i32::from(upscale),
                scale,
                buf.as_mut_ptr(),
                std::mem::size_of_val(buf),
                &mut w,
                &mut h,
            )
        };
        if rc != 0 {
            return Err(self.fail("dtb_render_export", rc));
        }
        Ok((w, h))
    }

    pub(crate) fn preview_open(&self, id: i32, w: i32, h: i32) -> Result<(), FfiError> {
        let rc = unsafe { (self.preview_open)(id, w, h) };
        if rc != 0 {
            return Err(self.fail("dtb_preview_open", rc));
        }
        Ok(())
    }

    pub(crate) fn preview_render(&self, id: i32, buf: &mut [f32], revision: i64) -> Result<(i32, i32), FfiError> {
        let mut w = 0i32;
        let mut h = 0i32;
        let rc = unsafe {
            (self.preview_render)(
                id,
                buf.as_mut_ptr(),
                buf.len() * std::mem::size_of::<f32>(),
                &mut w,
                &mut h,
                revision,
            )
        };
        if rc != 0 {
            return Err(self.fail("dtb_preview_render", rc));
        }
        Ok((w, h))
    }

    pub(crate) fn preview_close(&self, id: i32) -> Result<(), FfiError> {
        let rc = unsafe { (self.preview_close)(id) };
        if rc != 0 {
            return Err(self.fail("dtb_preview_close", rc));
        }
        Ok(())
    }

    pub(crate) fn preview_source_floats(&self, id: i32) -> Option<usize> {
        let query = self.preview_source_size?;
        let (mut w, mut h) = (0, 0);
        let rc = unsafe { query(id, &mut w, &mut h) };
        if rc != 0 || w <= 0 || h <= 0 { return None; }
        (w as usize).checked_mul(h as usize)?.checked_mul(4)
    }

    pub(crate) fn preview_stats(&self, id: i32) -> Result<(i64, i64, i64, i64), FfiError> {
        let (mut hits, mut tests, mut runs, mut rev) = (0i64, 0i64, 0i64, 0i64);
        let rc = unsafe { (self.preview_stats)(id, &mut hits, &mut tests, &mut runs, &mut rev) };
        if rc != 0 {
            return Err(self.fail("dtb_preview_stats", rc));
        }
        Ok((hits, tests, runs, rev))
    }

    pub(crate) fn trace_pipe(&self, on: bool) {
        unsafe { (self.trace_pipe)(if on { 1 } else { 0 }) }
    }

    pub(crate) fn swap_process(&self, op: &str, cb: ProcessCb, user: *mut c_void) -> Result<bool, FfiError> {
        let swap = if op == "demosaic" {
            let Some(swap) = self.swap_xtrans else { return Ok(false); };
            swap
        } else {
            self.swap_process
        };
        let op = cstr(op)?;
        let rc = unsafe { swap(op.as_ptr(), cb, user) };
        if rc != 0 {
            return Err(self.fail("dtb_swap_process", rc));
        }
        Ok(true)
    }

    pub(crate) fn unswap_process(&self, op: &str) -> Result<(), FfiError> {
        let op = cstr(op)?;
        let rc = unsafe { (self.unswap_process)(op.as_ptr()) };
        if rc != 0 {
            return Err(self.fail("dtb_unswap_process", rc));
        }
        Ok(())
    }

    pub(crate) fn history(&self, id: i32) -> Result<String, FfiError> {
        let mut buf = vec![0u8; 65536];
        let rc = unsafe { (self.history)(id, buf.as_mut_ptr() as *mut c_char, buf.len()) };
        if rc != 0 {
            return Err(self.fail("dtb_history", rc));
        }
        let n = buf.iter().position(|b| *b == 0).unwrap_or(buf.len());
        Ok(String::from_utf8_lossy(&buf[..n]).into_owned())
    }

    pub(crate) fn shutdown(&mut self) {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_a_short_render_buffer() {
        let err = parse_too_small("buffer too small: need 16 bytes for 2x2").unwrap();
        match err {
            FfiError::TooSmall { floats, w, h } => {
                assert_eq!(floats, 4);
                assert_eq!((w, h), (2, 2));
            }
            FfiError::Msg(m) => panic!("unexpected message {m}"),
        }
    }
}
