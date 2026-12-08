#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "macos")]
pub use macos::*;

#[cfg(target_os = "windows")]
mod windows;
#[cfg(target_os = "windows")]
pub use windows::*;

#[cfg(not(any(target_os = "macos", target_os = "windows")))]
mod fallback {
    use crate::store::AppIconChoice;
    use std::path::{Path, PathBuf};
    use tray_icon::{Icon, TrayIcon, TrayIconBuilder};

    pub const SUPPORTS_TRAY_COUNTDOWN_TEXT: bool = false;
    pub const SUPPORTS_LIVE_APP_ICON_SWITCH: bool = false;

    pub struct SingleInstanceGuard;

    pub fn acquire_single_instance() -> Option<SingleInstanceGuard> {
        Some(SingleInstanceGuard)
    }

    pub fn attach_parent_console_if_needed() {}

    pub fn system_idle_secs() -> Option<u64> {
        None
    }

    pub fn is_pid_alive(pid: u32) -> bool {
        if pid == 0 || pid > i32::MAX as u32 {
            return false;
        }
        #[cfg(unix)]
        {
            unsafe extern "C" {
                fn kill(pid: i32, sig: i32) -> i32;
            }
            let rc = unsafe { kill(pid as i32, 0) };
            if rc == 0 {
                return true;
            }
            std::io::Error::last_os_error().raw_os_error() == Some(1)
        }
        #[cfg(not(unix))]
        {
            true
        }
    }

    pub fn home_dir() -> Option<PathBuf> {
        std::env::var_os("HOME")
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
    }

    pub fn app_data_dir() -> PathBuf {
        home_dir()
            .map(|h| h.join(".local/share/DarioTiGang"))
            .unwrap_or_else(|| std::env::temp_dir().join("DarioTiGang"))
    }

    pub fn desktop_dir() -> PathBuf {
        home_dir()
            .unwrap_or_else(std::env::temp_dir)
            .join("Desktop")
    }

    pub fn reveal_in_file_manager(_path: &Path) {}

    pub fn resolve_system_tray_color() -> (Option<[u8; 3]>, bool) {
        (Some([245, 245, 245]), false)
    }

    pub fn configure_event_loop(_event_loop: &mut tao::event_loop::EventLoop<()>) {}

    pub fn apply_app_icon(_choice: AppIconChoice, _update_bundle_file: bool) {}

    pub fn schedule_self_uninstall(data_dir: &Path) {
        let _ = std::fs::remove_dir_all(data_dir);
        if let Ok(exe) = std::env::current_exe() {
            let _ = std::fs::remove_file(exe);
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
}

#[cfg(not(any(target_os = "macos", target_os = "windows")))]
pub use fallback::*;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn current_process_pid_is_alive_and_zero_is_dead() {
        assert!(!is_pid_alive(0));
        assert!(is_pid_alive(std::process::id()));
    }

    #[test]
    fn app_data_dir_and_desktop_dir_are_non_empty() {
        let data = app_data_dir();
        assert!(!data.as_os_str().is_empty());
        let desktop = desktop_dir();
        assert!(!desktop.as_os_str().is_empty());
        assert!(!shortcut_hint().is_empty());
    }
}
