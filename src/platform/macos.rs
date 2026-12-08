use crate::store::AppIconChoice;
use std::path::{Path, PathBuf};
use std::process::Command;
use tao::platform::macos::{ActivationPolicy, EventLoopExtMacOS};
use tray_icon::{Icon, TrayIcon, TrayIconBuilder};

const APP_ICON_DARIO: &[u8] = include_bytes!("../../macos/AppIcon-dario.png");
const APP_ICON_ALTMAN: &[u8] = include_bytes!("../../macos/AppIcon-altman.png");

pub const SUPPORTS_TRAY_COUNTDOWN_TEXT: bool = true;
pub const SUPPORTS_LIVE_APP_ICON_SWITCH: bool = true;

pub struct SingleInstanceGuard;

pub fn acquire_single_instance() -> Option<SingleInstanceGuard> {
    // macOS LaunchServices manages single `.app` instances natively.
    Some(SingleInstanceGuard)
}

pub fn attach_parent_console_if_needed() {}

pub fn system_idle_secs() -> Option<u64> {
    use std::ffi::{CStr, c_char, c_void};
    use std::ptr;

    #[link(name = "IOKit", kind = "framework")]
    unsafe extern "C" {
        fn IOServiceMatching(name: *const c_char) -> *mut c_void;
        fn IOServiceGetMatchingServices(
            main_port: u32,
            matching: *mut c_void,
            existing: *mut u32,
        ) -> i32;
        fn IOIteratorNext(iterator: u32) -> u32;
        fn IOObjectRelease(object: u32) -> i32;
        fn IORegistryEntryCreateCFProperties(
            entry: u32,
            properties: *mut *mut c_void,
            allocator: *const c_void,
            options: u32,
        ) -> i32;
    }

    #[link(name = "CoreFoundation", kind = "framework")]
    unsafe extern "C" {
        static kCFAllocatorDefault: *const c_void;
        fn CFStringCreateWithCString(
            alloc: *const c_void,
            c_str: *const c_char,
            encoding: u32,
        ) -> *const c_void;
        fn CFDictionaryGetValueIfPresent(
            the_dict: *const c_void,
            key: *const c_void,
            value: *mut *const c_void,
        ) -> u8;
        fn CFGetTypeID(cf: *const c_void) -> usize;
        fn CFNumberGetTypeID() -> usize;
        fn CFDataGetTypeID() -> usize;
        fn CFNumberGetValue(number: *const c_void, the_type: isize, value_ptr: *mut c_void) -> u8;
        fn CFDataGetBytes(the_data: *const c_void, range: CFRange, buffer: *mut u8);
        fn CFRelease(cf: *const c_void);
    }

    #[repr(C)]
    struct CFRange {
        location: isize,
        length: isize,
    }

    const K_CF_STRING_ENCODING_UTF8: u32 = 0x0800_0100;
    const K_CF_NUMBER_SINT64_TYPE: isize = 4;

    unsafe {
        let matching = IOServiceMatching(c"IOHIDSystem".as_ptr());
        if matching.is_null() {
            return None;
        }
        let mut iter: u32 = 0;
        if IOServiceGetMatchingServices(0, matching, &mut iter) != 0 {
            return None;
        }
        let entry = IOIteratorNext(iter);
        IOObjectRelease(iter);
        if entry == 0 {
            return None;
        }
        let mut props: *mut c_void = ptr::null_mut();
        let kr = IORegistryEntryCreateCFProperties(entry, &mut props, kCFAllocatorDefault, 0);
        IOObjectRelease(entry);
        if kr != 0 || props.is_null() {
            return None;
        }

        let key = CFStringCreateWithCString(
            kCFAllocatorDefault,
            CStr::from_bytes_with_nul_unchecked(b"HIDIdleTime\0").as_ptr(),
            K_CF_STRING_ENCODING_UTF8,
        );
        let mut val: *const c_void = ptr::null();
        let found = CFDictionaryGetValueIfPresent(props, key, &mut val);
        CFRelease(key);

        let mut ns: u64 = 0;
        if found != 0 && !val.is_null() {
            let tid = CFGetTypeID(val);
            if tid == CFNumberGetTypeID() {
                let mut v: i64 = 0;
                if CFNumberGetValue(
                    val,
                    K_CF_NUMBER_SINT64_TYPE,
                    &mut v as *mut i64 as *mut c_void,
                ) != 0
                {
                    ns = v.max(0) as u64;
                }
            } else if tid == CFDataGetTypeID() {
                let mut buf = [0u8; 8];
                CFDataGetBytes(
                    val,
                    CFRange {
                        location: 0,
                        length: 8,
                    },
                    buf.as_mut_ptr(),
                );
                ns = u64::from_ne_bytes(buf);
            }
        }
        CFRelease(props);
        Some(ns / 1_000_000_000)
    }
}

pub fn is_pid_alive(pid: u32) -> bool {
    if pid == 0 || pid > i32::MAX as u32 {
        return false;
    }
    unsafe extern "C" {
        fn kill(pid: i32, sig: i32) -> i32;
    }
    // SAFETY: kill(pid, 0) sends no signal; it only checks whether the process exists.
    let rc = unsafe { kill(pid as i32, 0) };
    if rc == 0 {
        return true;
    }
    // EPERM (1) indicates the process exists under another user.
    std::io::Error::last_os_error().raw_os_error() == Some(1)
}

pub fn home_dir() -> Option<PathBuf> {
    std::env::var_os("HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
}

pub fn app_data_dir() -> PathBuf {
    if let Some(home) = home_dir() {
        home.join("Library/Application Support").join("DarioTiGang")
    } else {
        std::env::temp_dir().join("DarioTiGang")
    }
}

pub fn desktop_dir() -> PathBuf {
    home_dir()
        .unwrap_or_else(std::env::temp_dir)
        .join("Desktop")
}

pub fn reveal_in_file_manager(path: &Path) {
    let _ = Command::new("open").arg(path).spawn();
}

pub fn resolve_system_tray_color() -> (Option<[u8; 3]>, bool) {
    // Native AppKit template image automatically adapts to light/dark menu bars.
    (None, true)
}

pub fn configure_event_loop(event_loop: &mut tao::event_loop::EventLoop<()>) {
    event_loop.set_activation_policy(ActivationPolicy::Accessory);
}

pub fn apply_app_icon(choice: AppIconChoice, update_bundle_file: bool) {
    use objc2::AnyThread;
    use objc2_app_kit::{NSApplication, NSImage, NSWorkspace, NSWorkspaceIconCreationOptions};
    use objc2_foundation::{MainThreadMarker, NSData, NSString};

    let bytes: &'static [u8] = match choice {
        AppIconChoice::Dario => APP_ICON_DARIO,
        AppIconChoice::Altman => APP_ICON_ALTMAN,
    };

    let data = NSData::with_bytes(bytes);
    let Some(image) = NSImage::initWithData(NSImage::alloc(), &data) else {
        return;
    };

    if let Some(mtm) = MainThreadMarker::new() {
        let app = NSApplication::sharedApplication(mtm);
        unsafe {
            app.setApplicationIconImage(Some(&image));
        }
    }

    if update_bundle_file {
        if let Ok(exe) = std::env::current_exe() {
            if let Some(app_bundle) = exe
                .ancestors()
                .find(|p| p.extension().and_then(|e| e.to_str()) == Some("app"))
            {
                if let Some(bundle_str) = app_bundle.to_str() {
                    let ns_path = NSString::from_str(bundle_str);
                    let workspace = NSWorkspace::sharedWorkspace();
                    let _ = workspace.setIcon_forFile_options(
                        Some(&image),
                        &ns_path,
                        NSWorkspaceIconCreationOptions::empty(),
                    );
                }
            }
        }
    }
}

pub fn schedule_self_uninstall(data_dir: &Path) {
    let _ = std::fs::remove_dir_all(data_dir);
    if let Ok(exe) = std::env::current_exe() {
        if let Some(app_bundle) = exe
            .ancestors()
            .find(|p| p.extension().and_then(|e| e.to_str()) == Some("app"))
        {
            let _ = std::fs::remove_dir_all(app_bundle);
        } else {
            let _ = std::fs::remove_file(exe);
        }
    }
}

pub fn shortcut_hint() -> &'static str {
    "⌥⇧T"
}

pub fn set_tray_icon(tray: &TrayIcon, icon: Icon, as_template: bool) {
    if as_template {
        let _ = tray.set_icon_templated(Some(icon));
    } else {
        let _ = tray.set_icon(Some(icon));
    }
}

pub fn apply_builder_icon(
    builder: TrayIconBuilder,
    icon: Icon,
    as_template: bool,
) -> TrayIconBuilder {
    if as_template {
        builder.with_icon_templated(icon)
    } else {
        builder.with_icon(icon)
    }
}
