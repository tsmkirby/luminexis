//! Local crash reports. Nothing is uploaded.

use std::{
    collections::VecDeque,
    fs,
    io::Write,
    panic,
    path::{Path, PathBuf},
    sync::{Mutex, OnceLock},
    time::{SystemTime, UNIX_EPOCH},
};

const LOG_CAP: usize = 200;
const KEEP_REPORTS: usize = 20;

static LOG: Mutex<VecDeque<String>> = Mutex::new(VecDeque::new());
static GPU: Mutex<String> = Mutex::new(String::new());
static INSTALLED: OnceLock<()> = OnceLock::new();

pub fn install() {
    INSTALLED.get_or_init(|| {
        tee_stderr();
        let previous = panic::take_hook();
        panic::set_hook(Box::new(move |info| {
            let payload = panic_payload(info);
            let location = info
                .location()
                .map(|loc| format!("{}:{}:{}", loc.file(), loc.line(), loc.column()))
                .unwrap_or_else(|| "unknown location".into());
            let _ = write_report("panic", &format!("{payload} at {location}"));
            previous(info);
        }));
        install_os_handler();
        log("crash handler installed");
    });
}

pub fn log(line: &str) {
    let stamped = format!("{} {line}", timestamp());
    if let Ok(mut log) = LOG.lock() {
        if log.len() == LOG_CAP {
            log.pop_front();
        }
        log.push_back(stamped);
    }
}

pub fn note_gpu(adapter: &str) {
    if let Ok(mut gpu) = GPU.lock() {
        *gpu = adapter.to_owned();
    }
    log(&format!("gpu adapter: {adapter}"));
}

pub fn crashes_dir() -> PathBuf {
    if let Some(dir) = std::env::var_os("LX_CRASH_DIR") {
        return PathBuf::from(dir);
    }
    if let Some(data) = std::env::var_os("LX_DATA") {
        return PathBuf::from(data).join("crashes");
    }
    if let Some(root) = crate::portable_root() {
        return root.join("data").join("crashes");
    }
    std::env::var_os("LOCALAPPDATA")
        .map(|root| PathBuf::from(root).join("LUMINEXIS").join("crashes"))
        .unwrap_or_else(|| crate::data_dir().join("crashes"))
}

pub fn pending_reports() -> Vec<PathBuf> {
    let dir = crashes_dir();
    let mut reports: Vec<_> = fs::read_dir(&dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.extension().and_then(|ext| ext.to_str()) == Some("txt"))
        .collect();
    reports.sort();
    reports
}

pub fn startup_notice() -> Option<String> {
    let reports = pending_reports();
    let newest = reports.last()?;
    let seen = crashes_dir().join("notice-seen");
    if fs::read_to_string(&seen).ok().as_deref() == newest.file_name().and_then(|n| n.to_str()) {
        return None;
    }
    Some(format!(
        "LUMINEXIS closed unexpectedly. A crash report is in {}.",
        crashes_dir().display()
    ))
}

pub fn dismiss_notice() {
    if let Some(newest) = pending_reports().last() {
        if let Some(name) = newest.file_name().and_then(|n| n.to_str()) {
            let _ = fs::create_dir_all(crashes_dir());
            let _ = fs::write(crashes_dir().join("notice-seen"), name);
        }
    }
}

pub fn open_crashes_folder() -> std::io::Result<()> {
    let dir = crashes_dir();
    fs::create_dir_all(&dir)?;
    open_folder(&dir)
}

pub fn write_report(kind: &str, detail: &str) -> std::io::Result<PathBuf> {
    let dir = crashes_dir();
    fs::create_dir_all(&dir)?;
    prune_reports(&dir);
    let path = dir.join(format!("crash-{}-{kind}.txt", timestamp_compact()));
    let mut file = fs::File::create(&path)?;
    writeln!(file, "LUMINEXIS crash report")?;
    writeln!(file, "kind: {kind}")?;
    writeln!(file, "detail: {detail}")?;
    writeln!(file, "version: {}", env!("CARGO_PKG_VERSION"))?;
    writeln!(file, "os: {}", os_line())?;
    writeln!(
        file,
        "gpu: {}",
        GPU.lock().ok().map(|g| g.clone()).filter(|g| !g.is_empty()).unwrap_or_else(|| "unknown".into())
    )?;
    writeln!(file, "backtrace:")?;
    writeln!(file, "{}", std::backtrace::Backtrace::force_capture())?;
    writeln!(file, "last {LOG_CAP} log lines:")?;
    if let Ok(log) = LOG.lock() {
        for line in log.iter() {
            writeln!(file, "{line}")?;
        }
    }
    file.sync_all()?;
    Ok(path)
}

fn prune_reports(dir: &Path) {
    let mut reports: Vec<_> = fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.extension().and_then(|ext| ext.to_str()) == Some("txt"))
        .collect();
    reports.sort();
    while reports.len() >= KEEP_REPORTS {
        let oldest = reports.remove(0);
        let _ = fs::remove_file(oldest);
    }
}

fn panic_payload(info: &panic::PanicHookInfo<'_>) -> String {
    if let Some(text) = info.payload().downcast_ref::<&str>() {
        (*text).to_owned()
    } else if let Some(text) = info.payload().downcast_ref::<String>() {
        text.clone()
    } else {
        "panic".into()
    }
}

fn timestamp() -> String {
    chrono::Local::now().format("%Y-%m-%d %H:%M:%S").to_string()
}

fn timestamp_compact() -> String {
    let millis = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    format!("{millis}")
}

fn os_line() -> String {
    #[cfg(windows)]
    {
        windows_os_line()
    }
    #[cfg(not(windows))]
    {
        format!("{} {}", std::env::consts::OS, std::env::consts::ARCH)
    }
}

#[cfg(windows)]
fn windows_os_line() -> String {
    #[repr(C)]
    struct OsVersionInfoW {
        size: u32,
        major: u32,
        minor: u32,
        build: u32,
        platform: u32,
        csd: [u16; 128],
    }
    #[link(name = "ntdll")]
    unsafe extern "system" {
        fn RtlGetVersion(info: *mut OsVersionInfoW) -> i32;
    }
    let mut info = OsVersionInfoW {
        size: std::mem::size_of::<OsVersionInfoW>() as u32,
        major: 0,
        minor: 0,
        build: 0,
        platform: 0,
        csd: [0; 128],
    };
    // SAFETY: RtlGetVersion writes a single version structure.
    let status = unsafe { RtlGetVersion(&mut info) };
    if status >= 0 {
        format!(
            "windows {}.{}.{} {}",
            info.major,
            info.minor,
            info.build,
            std::env::consts::ARCH
        )
    } else {
        format!("windows {}", std::env::consts::ARCH)
    }
}

fn open_folder(dir: &Path) -> std::io::Result<()> {
    #[cfg(windows)]
    {
        std::process::Command::new("explorer.exe").arg(dir).spawn()?;
        Ok(())
    }
    #[cfg(target_os = "macos")]
    {
        std::process::Command::new("open").arg(dir).spawn()?;
        Ok(())
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    {
        std::process::Command::new("xdg-open").arg(dir).spawn()?;
        Ok(())
    }
}

fn install_os_handler() {
    #[cfg(windows)]
    windows_handler::install();
}

fn tee_stderr() {
    #[cfg(windows)]
    windows_handler::tee_stderr();
}

#[cfg(windows)]
mod windows_handler {
    use super::{log, write_report};
    use std::{
        fs::File,
        io::{BufRead, BufReader, Write},
        os::windows::io::{FromRawHandle, RawHandle},
        thread,
    };
    use windows_sys::Win32::Foundation::{HANDLE, INVALID_HANDLE_VALUE};
    use windows_sys::Win32::System::Console::{GetStdHandle, SetStdHandle, STD_ERROR_HANDLE};
    use windows_sys::Win32::System::Diagnostics::Debug::{
        EXCEPTION_POINTERS, SetUnhandledExceptionFilter,
    };
    use windows_sys::Win32::System::Pipes::CreatePipe;

    const EXCEPTION_CONTINUE_SEARCH: i32 = 0;

    pub fn install() {
        // SAFETY: the filter only writes a crash report, then continues the default handler.
        unsafe {
            SetUnhandledExceptionFilter(Some(unhandled));
        }
    }

    unsafe extern "system" fn unhandled(info: *const EXCEPTION_POINTERS) -> i32 {
        let code = if info.is_null() {
            0
        } else {
            unsafe { (*info).ExceptionRecord.as_ref() }
                .map(|record| record.ExceptionCode)
                .unwrap_or(0)
        };
        let _ = write_report("windows-exception", &format!("code 0x{code:08X}"));
        EXCEPTION_CONTINUE_SEARCH
    }

    pub fn tee_stderr() {
        unsafe {
            let original = GetStdHandle(STD_ERROR_HANDLE);
            if original.is_null() || original == INVALID_HANDLE_VALUE {
                return;
            }
            let mut read: HANDLE = std::ptr::null_mut();
            let mut write: HANDLE = std::ptr::null_mut();
            if CreatePipe(&mut read, &mut write, std::ptr::null(), 0) == 0 {
                return;
            }
            if SetStdHandle(STD_ERROR_HANDLE, write) == 0 {
                return;
            }
            let read_file = File::from_raw_handle(read as RawHandle);
            let mut original_file = File::from_raw_handle(original as RawHandle);
            thread::Builder::new()
                .name("lx-crash-stderr".into())
                .spawn(move || {
                    let reader = BufReader::new(read_file);
                    for line in reader.lines().map_while(Result::ok) {
                        log(&line);
                        let _ = writeln!(original_file, "{line}");
                    }
                })
                .ok();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ring_keeps_the_last_two_hundred_lines() {
        for i in 0..250 {
            log(&format!("line {i}"));
        }
        let log = LOG.lock().unwrap();
        assert!(log.len() <= LOG_CAP);
        assert!(log.back().unwrap().contains("line 249"));
        assert!(!log.iter().any(|line| line.ends_with(" line 0")));
    }
}
