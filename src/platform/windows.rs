use crate::store::AppIconChoice;
use std::ffi::c_void;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::ptr;
use tray_icon::{Icon, TrayIcon, TrayIconBuilder};
use windows_sys::Win32::Foundation::{
    CloseHandle, ERROR_ALREADY_EXISTS, ERROR_SUCCESS, GetLastError, HANDLE, STILL_ACTIVE,
};
use windows_sys::Win32::System::Console::{ATTACH_PARENT_PROCESS, AttachConsole};
use windows_sys::Win32::System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_DWORD, RegGetValueW};
use windows_sys::Win32::System::SystemInformation::GetTickCount;
use windows_sys::Win32::System::Threading::{
    CreateMutexW, GetExitCodeProcess, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO};

const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const LIGHT_TASKBAR_ICON_RGB: [u8; 3] = [32, 32, 32];
const DARK_TASKBAR_ICON_RGB: [u8; 3] = [245, 245, 245];

pub const SUPPORTS_TRAY_COUNTDOWN_TEXT: bool = false;
pub const SUPPORTS_LIVE_APP_ICON_SWITCH: bool = false;

fn to_wide_null(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

pub struct SingleInstanceGuard {
    handle: HANDLE,
}

impl Drop for SingleInstanceGuard {
    fn drop(&mut self) {
        if !self.handle.is_null() {
            // SAFETY: `self.handle` was returned by `CreateMutexW` and is owned exclusively here.
            unsafe {
                CloseHandle(self.handle);
            }
        }
    }
}

pub fn acquire_single_instance() -> Option<SingleInstanceGuard> {
    let mutex_name = to_wide_null("Local\\DarioTiGangSingleInstance");
    // SAFETY: `mutex_name` is a valid NUL-terminated UTF-16 string; null security attributes use defaults.
    let handle = unsafe { CreateMutexW(ptr::null(), 0, mutex_name.as_ptr()) };
    if handle.is_null() {
        return Some(SingleInstanceGuard {
            handle: ptr::null_mut(),
        });
    }
    let last_err = unsafe { GetLastError() };
    if last_err == ERROR_ALREADY_EXISTS {
        unsafe {
            CloseHandle(handle);
        }
        return None;
    }
    Some(SingleInstanceGuard { handle })
}

pub fn attach_parent_console_if_needed() {
    let has_cli_export = std::env::args().skip(1).any(|arg| arg == "--export-gif");
    let has_trace = std::env::var_os("DARIO_TIGANG_TRACE").is_some();
    if has_cli_export || has_trace {
        // SAFETY: Attaching to parent console is safe when invoked from a terminal; fails harmlessly otherwise.
        unsafe {
            let _ = AttachConsole(ATTACH_PARENT_PROCESS);
        }
    }
}

pub fn system_idle_secs() -> Option<u64> {
    let mut info = LASTINPUTINFO {
        cbSize: std::mem::size_of::<LASTINPUTINFO>() as u32,
        dwTime: 0,
    };
    // SAFETY: `info.cbSize` is initialized to the exact struct size as required by Win32.
    let ok = unsafe { GetLastInputInfo(&mut info) };
    if ok == 0 {
        return None;
    }
    let now_ms = unsafe { GetTickCount() };
    Some((now_ms.wrapping_sub(info.dwTime) / 1000) as u64)
}

pub fn is_pid_alive(pid: u32) -> bool {
    if pid == 0 {
        return false;
    }
    // SAFETY: Opening a process handle with limited query rights has no side effects.
    let handle = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
    if handle.is_null() {
        return false;
    }
    let mut exit_code: u32 = 0;
    let ok = unsafe { GetExitCodeProcess(handle, &mut exit_code) };
    unsafe {
        CloseHandle(handle);
    }
    ok != 0 && exit_code == STILL_ACTIVE as u32
}

pub fn home_dir() -> Option<PathBuf> {
    if let Some(home) = std::env::var_os("HOME").filter(|v| !v.is_empty()) {
        return Some(PathBuf::from(home));
    }
    if let Some(profile) = std::env::var_os("USERPROFILE").filter(|v| !v.is_empty()) {
        return Some(PathBuf::from(profile));
    }
    if let (Some(drive), Some(path)) = (
        std::env::var_os("HOMEDRIVE").filter(|v| !v.is_empty()),
        std::env::var_os("HOMEPATH").filter(|v| !v.is_empty()),
    ) {
        let mut combined = drive;
        combined.push(path);
        return Some(PathBuf::from(combined));
    }
    None
}

pub fn app_data_dir() -> PathBuf {
    if let Some(appdata) = std::env::var_os("APPDATA").filter(|v| !v.is_empty()) {
        return PathBuf::from(appdata).join("DarioTiGang");
    }
    if let Some(local) = std::env::var_os("LOCALAPPDATA").filter(|v| !v.is_empty()) {
        return PathBuf::from(local).join("DarioTiGang");
    }
    if let Some(home) = home_dir() {
        return home.join(".dario-tigang");
    }
    std::env::temp_dir().join("DarioTiGang")
}

pub fn desktop_dir() -> PathBuf {
    if let Some(profile) = std::env::var_os("USERPROFILE").filter(|v| !v.is_empty()) {
        return PathBuf::from(profile).join("Desktop");
    }
    home_dir()
        .unwrap_or_else(std::env::temp_dir)
        .join("Desktop")
}

pub fn reveal_in_file_manager(path: &Path) {
    let _ = Command::new("explorer.exe").arg(path).spawn();
}

fn system_uses_light_theme() -> Option<bool> {
    let subkey = to_wide_null("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize");
    let value_name = to_wide_null("SystemUsesLightTheme");
    let mut data: u32 = 0;
    let mut data_size: u32 = std::mem::size_of::<u32>() as u32;

    // SAFETY: All pointers are valid, buffers sized for DWORD, and strings NUL-terminated UTF-16.
    let status = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            subkey.as_ptr(),
            value_name.as_ptr(),
            RRF_RT_REG_DWORD,
            ptr::null_mut(),
            &mut data as *mut u32 as *mut c_void,
            &mut data_size,
        )
    };
    if status == ERROR_SUCCESS {
        Some(data == 1)
    } else {
        None
    }
}

pub fn resolve_system_tray_color() -> (Option<[u8; 3]>, bool) {
    let rgb = match system_uses_light_theme() {
        Some(true) => LIGHT_TASKBAR_ICON_RGB,
        Some(false) | None => DARK_TASKBAR_ICON_RGB,
    };
    (Some(rgb), false)
}

pub fn configure_event_loop(_event_loop: &mut tao::event_loop::EventLoop<()>) {
    // No window is created on Windows, so the process remains tray-only.
}

pub fn apply_app_icon(_choice: AppIconChoice, _update_bundle_file: bool) {
    // Windows EXE icon is embedded at compile time via build.rs / winresource.
}

pub fn schedule_self_uninstall(data_dir: &Path) {
    let _ = std::fs::remove_dir_all(data_dir);
    if let Ok(exe) = std::env::current_exe() {
        // Windows locks running executables, so spawn a detached hidden cmd.exe helper
        // that waits briefly for this process to exit and then removes the executable.
        // Passing the path via environment variable avoids shell escaping edge cases and
        // preserves Unicode filenames while keeping the command line strictly ASCII.
        let _ = Command::new("cmd.exe")
            .creation_flags(CREATE_NO_WINDOW)
            .env("DARIO_UNINSTALL_TARGET", &exe)
            .raw_arg(r#"/C "ping 127.0.0.1 -n 3 >NUL & del /F /Q "%DARIO_UNINSTALL_TARGET%"""#)
            .spawn();
    }
}

pub fn shortcut_hint() -> &'static str {
    "Alt+Shift+T"
}

pub fn set_tray_icon(tray: &TrayIcon, icon: Icon, _as_template: bool) {
    let _ = tray.set_icon(Some(icon));
}

pub fn apply_builder_icon(
    builder: TrayIconBuilder,
    icon: Icon,
    _as_template: bool,
) -> TrayIconBuilder {
    builder.with_icon(icon)
}
