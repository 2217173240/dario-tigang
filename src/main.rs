mod ai_watch;
mod audio;
mod gif_export;
mod icon;
mod store;
mod text_render;

use ai_watch::{AiActivity, AiProvider, AiWatcher};
use audio::{AudioPlayer, Cue};
use auto_launch::AutoLaunchBuilder;
use global_hotkey::hotkey::{Code, HotKey, Modifiers};
use global_hotkey::{GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState};
use icon::LogoStyle;
use muda::{CheckMenuItem, Menu, MenuEvent, MenuItem, PredefinedMenuItem, Submenu};
use notify_rust::Notification;
use std::f32::consts::PI;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::OnceLock;
use std::time::{Duration, Instant};
use store::{AiSyncMode, AppIconChoice, LogoMode, Store};
use tao::event::Event;
use tao::event_loop::{ControlFlow, EventLoopBuilder};
use tao::platform::macos::{ActivationPolicy, EventLoopExtMacOS};
use tray_icon::{TrayIcon, TrayIconBuilder};

const APP_DISPLAY_NAME: &str = "达里奥提肛小助手";
const TRAY_ID: &str = "io.github.dario-tigang.tray";
const AUTOLAUNCH_APP_NAME: &str = "DarioTiGang";
const GIF_EXPORT_FOLDER_NAME: &str = "DarioTiGang-GIFs";

#[cfg(target_os = "macos")]
const APP_ICON_DARIO: &[u8] = include_bytes!("../macos/AppIcon-dario.png");
#[cfg(target_os = "macos")]
const APP_ICON_ALTMAN: &[u8] = include_bytes!("../macos/AppIcon-altman.png");

#[derive(Clone, Copy)]
struct Level {
    label: &'static str,
    hold_secs: u32,
    rest_secs: u32,
    reps: u32,
}

const LEVELS: [Level; 3] = [
    Level { label: "轻 · 收 3 秒 · 10 次", hold_secs: 3, rest_secs: 3, reps: 10 },
    Level { label: "中 · 收 5 秒 · 12 次", hold_secs: 5, rest_secs: 5, reps: 12 },
    Level { label: "重 · 收 8 秒 · 10 次", hold_secs: 8, rest_secs: 6, reps: 10 },
];

const INTERVALS: [u32; 5] = [30, 45, 60, 90, 0];

#[derive(Clone, Copy)]
enum ColorSpec {
    System,
    Brand,
    Fixed([u8; 3]),
}

#[derive(Clone, Copy)]
struct ColorOption {
    label: &'static str,
    spec: ColorSpec,
}

const COLORS: [ColorOption; 11] = [
    ColorOption { label: "跟随系统", spec: ColorSpec::System },
    ColorOption { label: "跟随 Logo 品牌色", spec: ColorSpec::Brand },
    ColorOption { label: "陶土橙", spec: ColorSpec::Fixed([0xd9, 0x77, 0x57]) },
    ColorOption { label: "翠绿", spec: ColorSpec::Fixed([0x10, 0xa3, 0x7f]) },
    ColorOption { label: "晴蓝", spec: ColorSpec::Fixed([0x42, 0x85, 0xf4]) },
    ColorOption { label: "珊瑚", spec: ColorSpec::Fixed([0xe0, 0x67, 0x4a]) },
    ColorOption { label: "樱粉", spec: ColorSpec::Fixed([0xe8, 0x6a, 0x92]) },
    ColorOption { label: "薄荷", spec: ColorSpec::Fixed([0x2f, 0xaf, 0x7f]) },
    ColorOption { label: "天蓝", spec: ColorSpec::Fixed([0x3b, 0x8e, 0xea]) },
    ColorOption { label: "琥珀", spec: ColorSpec::Fixed([0xe8, 0xa3, 0x17]) },
    ColorOption { label: "紫藤", spec: ColorSpec::Fixed([0x8e, 0x6b, 0xd8]) },
];

const HOLD_EASE_SECS: f32 = 0.35;
const REST_EASE_SECS: f32 = 0.60;
const IDLE_POLL_SECS: u64 = 15;
const IDLE_PAUSE_SECS: u64 = 120;
const IDLE_RESET_SECS: u64 = 300;
const SIT_INCREMENT_CAP_SECS: u64 = 60;
const SNOOZE_MIN: u32 = 15;
const AI_POLL_WAKE_MS: u64 = 450;
const AI_AUTO_TRAIN_COOLDOWN_SECS: u64 = 120;
const AI_BREATHE_CYCLE_SDF_SECS: f32 = 1.8;
const AI_BREATHE_CYCLE_CLI_SECS: f32 = 1.2;
const DEMO_TRIO: [LogoStyle; 3] = [LogoStyle::Claude, LogoStyle::OpenAI, LogoStyle::Gemini];
const DEMO_TRIO_CYCLES_PER_LOGO: u32 = 2;
const DEMO_TRIO_SLOT_SECS: f32 = AI_BREATHE_CYCLE_SDF_SECS * DEMO_TRIO_CYCLES_PER_LOGO as f32;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Phase {
    Ready,
    Hold,
    Rest,
}

struct Session {
    phase: Phase,
    phase_start: Instant,
    phase_dur: Duration,
    rep: u32,
    last_tick_sec: u32,
}

struct PulseAnim {
    start: Instant,
    dur: Duration,
    curve: fn(f32) -> f32,
}

fn reminder_pulse_curve(p: f32) -> f32 {
    (p * PI * 3.0).sin().abs() * 0.35
}

fn done_pulse_curve(p: f32) -> f32 {
    (p * PI * 2.0).sin().abs() * 0.45
}

struct MenuHandles {
    menu: Menu,
    status: MenuItem,
    toggle: MenuItem,
    snooze: MenuItem,
    demo_mode: CheckMenuItem,
    logo_modes: Vec<CheckMenuItem>,
    ai_mode_info: MenuItem,
    ai_syncs: Vec<CheckMenuItem>,
    app_icons: Vec<CheckMenuItem>,
    levels: Vec<CheckMenuItem>,
    intervals: Vec<CheckMenuItem>,
    colors: Vec<CheckMenuItem>,
    fun_copy: CheckMenuItem,
    show_title: CheckMenuItem,
    sound: CheckMenuItem,
    notify: CheckMenuItem,
    autostart: CheckMenuItem,
    export_gif: MenuItem,
    uninstall: MenuItem,
    quit: MenuItem,
}

fn build_menu(store: &Store, ai_mode_label: &str, demo_enabled: bool) -> MenuHandles {
    let menu = Menu::new();
    let status = MenuItem::new("今天 0 组", false, None);
    let toggle = MenuItem::new("开始一组", true, None);
    let snooze = MenuItem::new(format!("{SNOOZE_MIN} 分钟后再说"), false, None);
    let demo_mode = CheckMenuItem::new("演示模式（持续伸缩）", true, demo_enabled, None);

    let logo_sub = Submenu::new("Logo 皮肤", true);
    let mut logo_modes = Vec::new();
    for mode in LogoMode::ALL {
        let label = match mode {
            LogoMode::Auto => "自动跟随当前 AI",
            LogoMode::Claude => LogoStyle::Claude.label(),
            LogoMode::ClaudeCode => LogoStyle::ClaudeCode.label(),
            LogoMode::OpenAI => LogoStyle::OpenAI.label(),
            LogoMode::Gemini => LogoStyle::Gemini.label(),
        };
        let item = CheckMenuItem::new(label, true, store.logo_mode == mode, None);
        let _ = logo_sub.append(&item);
        logo_modes.push(item);
    }

    let ai_sub = Submenu::new("AI 运行联动", true);
    let ai_mode_info = MenuItem::new(format!("监听：{ai_mode_label}"), false, None);
    let _ = ai_sub.append(&ai_mode_info);
    let _ = ai_sub.append(&PredefinedMenuItem::separator());
    let mut ai_syncs = Vec::new();
    for mode in AiSyncMode::ALL {
        let item = CheckMenuItem::new(mode.label(), true, store.ai_sync == mode, None);
        let _ = ai_sub.append(&item);
        ai_syncs.push(item);
    }

    let app_icon_sub = Submenu::new("App 图标", true);
    let mut app_icons = Vec::new();
    for choice in AppIconChoice::ALL {
        let item = CheckMenuItem::new(choice.label(), true, store.app_icon == choice, None);
        let _ = app_icon_sub.append(&item);
        app_icons.push(item);
    }

    let level_sub = Submenu::new("强度", true);
    let mut levels = Vec::new();
    for (i, lvl) in LEVELS.iter().enumerate() {
        let item = CheckMenuItem::new(lvl.label, true, store.level == i, None);
        let _ = level_sub.append(&item);
        levels.push(item);
    }

    let interval_sub = Submenu::new("提醒", true);
    let mut intervals = Vec::new();
    for &min in &INTERVALS {
        let label = if min == 0 {
            "不提醒".to_string()
        } else {
            format!("坐满 {min} 分钟")
        };
        let item = CheckMenuItem::new(label, true, store.interval_min == min, None);
        let _ = interval_sub.append(&item);
        intervals.push(item);
    }

    let color_sub = Submenu::new("颜色", true);
    let mut colors = Vec::new();
    for (i, c) in COLORS.iter().enumerate() {
        let item = CheckMenuItem::new(c.label, true, store.color == i, None);
        let _ = color_sub.append(&item);
        colors.push(item);
    }

    let fun_copy = CheckMenuItem::new("达里奥/奥特曼整活提示", true, store.fun_copy, None);
    let show_title = CheckMenuItem::new("菜单栏显示倒数", true, store.show_title, None);
    let sound = CheckMenuItem::new("声音", true, store.sound, None);
    let notify = CheckMenuItem::new("系统通知", true, store.notify, None);
    let autostart = CheckMenuItem::new("开机启动", true, store.autostart, None);
    let export_gif = MenuItem::new("导出御三家动图 (GIF)", true, None);

    let uninstall_sub = Submenu::new("卸载", true);
    let uninstall = MenuItem::new("确认卸载（删除记录和开机启动）", true, None);
    let _ = uninstall_sub.append(&uninstall);

    let quit = MenuItem::new("退出", true, None);

    let _ = menu.append(&status);
    let _ = menu.append(&PredefinedMenuItem::separator());
    let _ = menu.append(&toggle);
    let _ = menu.append(&snooze);
    let _ = menu.append(&demo_mode);
    let _ = menu.append(&PredefinedMenuItem::separator());
    let _ = menu.append(&logo_sub);
    let _ = menu.append(&ai_sub);
    let _ = menu.append(&app_icon_sub);
    let _ = menu.append(&PredefinedMenuItem::separator());
    let _ = menu.append(&level_sub);
    let _ = menu.append(&interval_sub);
    let _ = menu.append(&color_sub);
    let _ = menu.append(&fun_copy);
    let _ = menu.append(&show_title);
    let _ = menu.append(&sound);
    let _ = menu.append(&notify);
    let _ = menu.append(&autostart);
    let _ = menu.append(&PredefinedMenuItem::separator());
    let _ = menu.append(&export_gif);
    let _ = menu.append(&PredefinedMenuItem::separator());
    let _ = menu.append(&uninstall_sub);
    let _ = menu.append(&quit);

    MenuHandles {
        menu,
        status,
        toggle,
        snooze,
        demo_mode,
        logo_modes,
        ai_mode_info,
        ai_syncs,
        app_icons,
        levels,
        intervals,
        colors,
        fun_copy,
        show_title,
        sound,
        notify,
        autostart,
        export_gif,
        uninstall,
        quit,
    }
}

#[derive(PartialEq, Eq)]
struct IconCache {
    style: LogoStyle,
    t_step: i32,
    dot: bool,
    text: Option<String>,
    resolved_rgb: Option<[u8; 3]>,
}

struct AppState {
    store: Store,
    menu: MenuHandles,
    tray: Option<TrayIcon>,
    audio: AudioPlayer,
    ai_watcher: AiWatcher,
    ai_activity: AiActivity,
    ai_was_active: bool,
    ai_breathe_start: Option<Instant>,
    demo_mode: bool,
    last_auto_train: Option<Instant>,
    last_trace_breathe: Option<Instant>,
    last_trace_style: Option<LogoStyle>,
    session: Option<Session>,
    pulse: Option<PulseAnim>,
    done_text_until: Option<Instant>,
    tray_text: String,
    icon_t_step: i32,
    icon_dot: bool,
    icon_cache: Option<IconCache>,
    sit_secs: u64,
    reminded: bool,
    last_idle_poll: Instant,
}

fn trace_elapsed() -> f32 {
    static START: OnceLock<Instant> = OnceLock::new();
    START.get_or_init(Instant::now).elapsed().as_secs_f32()
}

fn trace_enabled() -> bool {
    std::env::var_os("DARIO_TIGANG_TRACE").is_some()
}

fn is_demo_preview_env(val: Option<&str>) -> bool {
    matches!(val, Some("demo" | "preview"))
}

fn should_breathe(ai_sync: AiSyncMode, ai_active: bool, demo_mode: bool) -> bool {
    demo_mode || (ai_sync == AiSyncMode::Breathe && ai_active)
}

fn demo_trio_style(elapsed_secs: f32) -> LogoStyle {
    let slot = (elapsed_secs.max(0.0) / DEMO_TRIO_SLOT_SECS).floor() as usize;
    DEMO_TRIO[slot % DEMO_TRIO.len()]
}

fn resolve_logo_style(logo_mode: LogoMode, provider: Option<AiProvider>) -> LogoStyle {
    match logo_mode {
        LogoMode::Auto => match provider {
            Some(AiProvider::Claude) => LogoStyle::Claude,
            Some(AiProvider::OpenAI) => LogoStyle::OpenAI,
            Some(AiProvider::Gemini) => LogoStyle::Gemini,
            None => LogoStyle::Claude,
        },
        LogoMode::Claude => LogoStyle::Claude,
        LogoMode::ClaudeCode => LogoStyle::ClaudeCode,
        LogoMode::OpenAI => LogoStyle::OpenAI,
        LogoMode::Gemini => LogoStyle::Gemini,
    }
}

fn resolve_effective_logo_style(
    logo_mode: LogoMode,
    ai_active: bool,
    provider: Option<AiProvider>,
    demo_cycling: bool,
    demo_elapsed_secs: f32,
) -> LogoStyle {
    match logo_mode {
        LogoMode::Auto if !ai_active && demo_cycling => demo_trio_style(demo_elapsed_secs),
        _ => resolve_logo_style(logo_mode, provider),
    }
}

fn breathe_wave_sample(style: LogoStyle, elapsed_secs: f32) -> (f32, f32) {
    let cycle_secs = if style == LogoStyle::ClaudeCode {
        AI_BREATHE_CYCLE_CLI_SECS
    } else {
        AI_BREATHE_CYCLE_SDF_SECS
    };
    let phase = (elapsed_secs.max(0.0) / cycle_secs).fract();
    let t = if style == LogoStyle::ClaudeCode {
        gif_export::claude_code_wave(phase)
    } else {
        gif_export::squeeze_wave(phase)
    };
    (phase, t)
}

fn resolve_color_rgb(color_idx: usize, style: LogoStyle) -> Option<[u8; 3]> {
    let opt = COLORS.get(color_idx).copied().unwrap_or(COLORS[0]);
    match opt.spec {
        ColorSpec::System => None,
        ColorSpec::Brand => Some(style.brand_rgb()),
        ColorSpec::Fixed(rgb) => Some(rgb),
    }
}

fn format_reminder_copy(mins: u64, fun_copy: bool, style: LogoStyle) -> String {
    if !fun_copy {
        return format!("已经坐了 {mins} 分钟，动一下");
    }
    match style {
        LogoStyle::Claude | LogoStyle::ClaudeCode => {
            format!("达里奥提醒：已经坐了 {mins} 分钟，趁 AI 思考赶紧提两下")
        }
        LogoStyle::OpenAI => format!("奥特曼都连轴转 {mins} 分钟了，你也动一下"),
        LogoStyle::Gemini => format!("Gemini 提醒：坐满 {mins} 分钟啦，收紧放松！"),
    }
}

fn format_done_tooltip(today: u32, fun_copy: bool, style: LogoStyle) -> String {
    if !fun_copy {
        return format!("完成 · 今天第 {today} 组");
    }
    match style {
        LogoStyle::Claude | LogoStyle::ClaudeCode => {
            format!("达里奥点赞：今天第 {today} 组完成")
        }
        LogoStyle::OpenAI => format!("奥特曼发来贺电：今天第 {today} 组完成"),
        LogoStyle::Gemini => format!("Gemini 点赞：今天第 {today} 组完成"),
    }
}

fn format_ai_status_suffix(activity: &AiActivity, fun_copy: bool) -> Option<String> {
    if !activity.active {
        return None;
    }
    if fun_copy {
        let who = match activity.provider {
            Some(AiProvider::Claude) => "达里奥",
            Some(AiProvider::OpenAI) => "奥特曼",
            Some(AiProvider::Gemini) => "Gemini",
            None => "AI",
        };
        if activity.active_count > 1 {
            Some(format!(" · {who}等 {} 位正在干活", activity.active_count))
        } else {
            Some(format!(" · {who}正在干活"))
        }
    } else if !activity.status_text.is_empty() {
        Some(format!(" · 🤖 {}", activity.status_text))
    } else {
        let name = match activity.provider {
            Some(AiProvider::Claude) => "Claude",
            Some(AiProvider::OpenAI) => "OpenAI",
            Some(AiProvider::Gemini) => "Gemini",
            None => "AI",
        };
        Some(format!(" · 🤖 {name} 运行中"))
    }
}

fn format_status_suffix(activity: &AiActivity, fun_copy: bool, demo_mode: bool) -> Option<String> {
    if let Some(suffix) = format_ai_status_suffix(activity, fun_copy) {
        Some(suffix)
    } else if demo_mode {
        Some(" · 演示模式".to_string())
    } else {
        None
    }
}

fn format_idle_tooltip(activity: &AiActivity, fun_copy: bool, demo_mode: bool) -> String {
    if activity.active {
        if fun_copy {
            match activity.provider {
                Some(AiProvider::Claude) => format!("{APP_DISPLAY_NAME} · 达里奥正在干活"),
                Some(AiProvider::OpenAI) => format!("{APP_DISPLAY_NAME} · 奥特曼正在干活"),
                Some(AiProvider::Gemini) => format!("{APP_DISPLAY_NAME} · Gemini 正在干活"),
                None => format!("{APP_DISPLAY_NAME} · AI 运行中"),
            }
        } else if !activity.status_text.is_empty() {
            format!("{APP_DISPLAY_NAME} · {}", activity.status_text)
        } else {
            format!("{APP_DISPLAY_NAME} · AI 运行中")
        }
    } else if demo_mode {
        format!("{APP_DISPLAY_NAME} · 演示模式")
    } else {
        APP_DISPLAY_NAME.to_string()
    }
}

impl AppState {
    fn demo_cycling_active(&self) -> bool {
        self.demo_mode && self.session.is_none() && !self.ai_activity.active
    }

    fn current_logo_style_at(&self, now: Instant) -> LogoStyle {
        let demo_elapsed = self
            .ai_breathe_start
            .map(|start| now.saturating_duration_since(start).as_secs_f32())
            .unwrap_or(0.0);
        resolve_effective_logo_style(
            self.store.logo_mode,
            self.ai_activity.active,
            self.ai_activity.provider,
            self.demo_cycling_active(),
            demo_elapsed,
        )
    }

    fn current_logo_style(&self) -> LogoStyle {
        self.current_logo_style_at(Instant::now())
    }

    fn sync_tray_icon(&mut self) {
        self.sync_tray_icon_at(Instant::now());
    }

    fn sync_tray_icon_at(&mut self, now: Instant) {
        let text = if self.store.show_title && !self.tray_text.is_empty() {
            Some(self.tray_text.clone())
        } else {
            None
        };
        let style = self.current_logo_style_at(now);
        let resolved_rgb = resolve_color_rgb(self.store.color, style);
        let key = IconCache {
            style,
            t_step: self.icon_t_step,
            dot: self.icon_dot,
            text: text.clone(),
            resolved_rgb,
        };
        if self.icon_cache.as_ref() == Some(&key) {
            return;
        }
        self.icon_cache = Some(key);
        if let Some(tray) = &self.tray {
            let t = self.icon_t_step as f32 / 40.0;
            let icon = icon::render_icon(style, t, self.icon_dot, text.as_deref(), resolved_rgb);
            if resolved_rgb.is_none() {
                let _ = tray.set_icon_templated(Some(icon));
            } else {
                let _ = tray.set_icon(Some(icon));
            }
        }
    }

    fn update_idle_tooltip(&self) {
        if self.session.is_some() || !self.tray_text.is_empty() {
            return;
        }
        if let Some(tray) = &self.tray {
            let tooltip =
                format_idle_tooltip(&self.ai_activity, self.store.fun_copy, self.demo_mode);
            let _ = tray.set_tooltip(Some(tooltip));
        }
    }

    fn set_demo_mode(&mut self, enabled: bool) {
        self.demo_mode = enabled;
        self.menu.demo_mode.set_checked(enabled);
        if enabled {
            if self.session.is_none() {
                self.ai_breathe_start = Some(Instant::now());
                self.last_trace_style = None;
            }
        } else {
            self.ai_breathe_start = None;
            self.last_trace_style = None;
            if self.session.is_none() && self.pulse.is_none() {
                self.icon_t_step = 0;
                self.icon_dot = self.reminded;
            }
        }
        self.refresh_menu();
        self.update_idle_tooltip();
        self.sync_tray_icon();
    }

    fn set_tray_text(&mut self, text: &str) {
        if self.tray_text == text {
            return;
        }
        if trace_enabled() {
            eprintln!(
                "{:.2}s text={text:?} style={} icon_t={:.2}",
                trace_elapsed(),
                self.current_logo_style().slug(),
                self.icon_t_step as f32 / 40.0
            );
        }
        self.tray_text = text.to_string();
        if let Some(tray) = &self.tray {
            if text.is_empty() {
                self.update_idle_tooltip();
            } else {
                let _ = tray.set_tooltip(Some(text));
            }
        }
        self.sync_tray_icon();
    }

    fn refresh_menu(&mut self) {
        let today = self.store.today_count();
        let streak = self.store.streak();
        let mut status = format!("今天 {today} 组");
        if streak > 0 {
            status.push_str(&format!(" · 连续 {streak} 天"));
        }
        if self.store.interval_min > 0 && self.sit_secs >= 60 {
            status.push_str(&format!(" · 已坐 {} 分钟", self.sit_secs / 60));
        }
        if let Some(suffix) =
            format_status_suffix(&self.ai_activity, self.store.fun_copy, self.demo_mode)
        {
            status.push_str(&suffix);
        }
        self.menu.status.set_text(status);
        self.menu
            .ai_mode_info
            .set_text(format!("监听：{}", self.ai_watcher.mode_label()));

        if self.session.is_some() {
            self.menu.toggle.set_text("停止这组");
        } else {
            self.menu.toggle.set_text("开始一组");
        }
        self.menu
            .snooze
            .set_enabled(self.reminded && self.session.is_none());
    }

    fn start_exercise(&mut self) {
        self.reminded = false;
        self.sit_secs = 0;
        self.done_text_until = None;
        self.pulse = None;
        self.ai_breathe_start = None;
        self.session = Some(Session {
            phase: Phase::Ready,
            phase_start: Instant::now(),
            phase_dur: Duration::from_secs(3),
            rep: 0,
            last_tick_sec: 3,
        });
        if self.store.sound {
            self.audio.play(Cue::Tick);
        }
        self.refresh_menu();
    }

    fn stop_exercise(&mut self) {
        self.session = None;
        self.set_tray_text("");
        self.icon_t_step = 0;
        self.icon_dot = false;
        self.sync_tray_icon();
        self.refresh_menu();
        self.update_idle_tooltip();
    }

    fn trigger_reminder(&mut self) {
        self.reminded = true;
        self.pulse = Some(PulseAnim {
            start: Instant::now(),
            dur: Duration::from_millis(2400),
            curve: reminder_pulse_curve,
        });
        if self.store.notify {
            let body = format_reminder_copy(
                self.sit_secs / 60,
                self.store.fun_copy,
                self.current_logo_style(),
            );
            send_notification(&body);
        }
        self.refresh_menu();
    }

    fn poll_ai_state(&mut self, now: Instant) {
        if self.store.ai_sync == AiSyncMode::Off && self.store.logo_mode != LogoMode::Auto {
            if self.ai_activity.active {
                self.ai_activity = AiActivity::default();
                self.ai_was_active = false;
                self.ai_breathe_start = None;
                self.refresh_menu();
                self.update_idle_tooltip();
                self.sync_tray_icon();
            }
            return;
        }

        let next = self.ai_watcher.poll();
        let changed = next != self.ai_activity;
        let became_active = !self.ai_was_active && next.active;
        self.ai_was_active = next.active;
        self.ai_activity = next;

        if changed {
            if trace_enabled() {
                eprintln!(
                    "{:.2}s ai_state active={} provider={:?} count={} style={} status={:?}",
                    trace_elapsed(),
                    self.ai_activity.active,
                    self.ai_activity.provider,
                    self.ai_activity.active_count,
                    self.current_logo_style().slug(),
                    self.ai_activity.status_text
                );
            }
            self.refresh_menu();
            self.update_idle_tooltip();
            self.sync_tray_icon();
        }

        if self.session.is_none()
            && self.store.ai_sync == AiSyncMode::AutoTrain
            && became_active
        {
            let cooldown_ok = self
                .last_auto_train
                .map(|t| now.duration_since(t) >= Duration::from_secs(AI_AUTO_TRAIN_COOLDOWN_SECS))
                .unwrap_or(true);
            if cooldown_ok {
                self.last_auto_train = Some(now);
                self.start_exercise();
            }
        }
    }

    fn poll_sit_timer(&mut self, now: Instant) {
        let elapsed_poll = now.duration_since(self.last_idle_poll).as_secs();
        if elapsed_poll < IDLE_POLL_SECS {
            return;
        }
        self.last_idle_poll = now;
        if self.session.is_none() && self.store.interval_min > 0 {
            if let Some(idle) = system_idle_secs() {
                if idle >= IDLE_RESET_SECS {
                    self.sit_secs = 0;
                    if self.reminded {
                        self.reminded = false;
                        self.refresh_menu();
                    }
                } else if idle < IDLE_PAUSE_SECS {
                    self.sit_secs += elapsed_poll.min(SIT_INCREMENT_CAP_SECS);
                    if self.reminded {
                        self.refresh_menu();
                    } else if self.sit_secs >= self.store.interval_min as u64 * 60 {
                        self.trigger_reminder();
                    }
                } else if self.reminded {
                    self.refresh_menu();
                }
            }
        }
    }

    fn tick_exercise(&mut self) -> Option<Instant> {
        let level = LEVELS.get(self.store.level).copied().unwrap_or(LEVELS[0]);
        let session = self.session.as_mut()?;
        let elapsed = session.phase_start.elapsed();

        if elapsed >= session.phase_dur {
            match session.phase {
                Phase::Ready => {
                    session.phase = Phase::Hold;
                    session.phase_start = Instant::now();
                    session.phase_dur = Duration::from_secs(level.hold_secs as u64);
                    session.rep = 1;
                    session.last_tick_sec = 0;
                    if self.store.sound {
                        self.audio.play(Cue::Squeeze);
                    }
                    return self.tick_exercise();
                }
                Phase::Hold => {
                    session.phase = Phase::Rest;
                    session.phase_start = Instant::now();
                    session.phase_dur = Duration::from_secs(level.rest_secs as u64);
                    session.last_tick_sec = 0;
                    if self.store.sound {
                        self.audio.play(Cue::Relax);
                    }
                    return self.tick_exercise();
                }
                Phase::Rest => {
                    if session.rep < level.reps {
                        session.rep += 1;
                        session.phase = Phase::Hold;
                        session.phase_start = Instant::now();
                        session.phase_dur = Duration::from_secs(level.hold_secs as u64);
                        session.last_tick_sec = 0;
                        if self.store.sound {
                            self.audio.play(Cue::Squeeze);
                        }
                        return self.tick_exercise();
                    } else {
                        self.session = None;
                        self.store.record_today();
                        self.sit_secs = 0;
                        if self.store.sound {
                            self.audio.play(Cue::Done);
                        }
                        self.pulse = Some(PulseAnim {
                            start: Instant::now(),
                            dur: Duration::from_millis(900),
                            curve: done_pulse_curve,
                        });
                        self.done_text_until = Some(Instant::now() + Duration::from_millis(2500));
                        self.set_tray_text("完成");
                        let done_tip = format_done_tooltip(
                            self.store.today_count(),
                            self.store.fun_copy,
                            self.current_logo_style(),
                        );
                        if let Some(tray) = &self.tray {
                            let _ = tray.set_tooltip(Some(&done_tip));
                        }
                        if self.store.notify {
                            send_notification(&done_tip);
                        }
                        self.refresh_menu();
                        return Some(Instant::now() + Duration::from_millis(33));
                    }
                }
            }
        }

        let remaining = session.phase_dur.saturating_sub(elapsed);
        let ceil_secs = remaining.as_secs_f32().ceil() as u32;
        let elapsed_secs = elapsed.as_secs_f32();
        let phase = session.phase;
        let rep = session.rep;
        let phase_end = session.phase_start + session.phase_dur;

        let (text, t_step) = match phase {
            Phase::Ready => {
                if ceil_secs < session.last_tick_sec {
                    session.last_tick_sec = ceil_secs;
                    if self.store.sound {
                        self.audio.play(Cue::Tick);
                    }
                }
                (format!("{ceil_secs}"), 0)
            }
            Phase::Hold => {
                let u = (elapsed_secs / HOLD_EASE_SECS).min(1.0);
                let ease = 1.0 - (1.0 - u).powi(3);
                (format!("收 {ceil_secs}"), (ease * 40.0).round() as i32)
            }
            Phase::Rest => {
                let u = (elapsed_secs / REST_EASE_SECS).min(1.0);
                let ease = (1.0 - u).powi(3);
                (format!("放 {ceil_secs}"), (ease * 40.0).round() as i32)
            }
        };

        let text_changed = self.tray_text != text;
        self.icon_t_step = t_step;
        self.icon_dot = false;
        self.sync_tray_icon();
        self.set_tray_text(&text);

        if text_changed {
            if let Some(tray) = &self.tray {
                let tip = format!("第 {}/{} 次", rep.max(1), level.reps);
                let _ = tray.set_tooltip(Some(tip));
            }
        }

        let now = Instant::now();
        let animating = match phase {
            Phase::Hold => elapsed_secs < HOLD_EASE_SECS,
            Phase::Rest => elapsed_secs < REST_EASE_SECS,
            Phase::Ready => false,
        };
        if animating {
            Some(now + Duration::from_millis(33))
        } else {
            let next_sec_delay = (elapsed_secs.floor() - elapsed_secs + 1.0 + 0.005).max(0.005);
            let next_tick = now + Duration::from_secs_f32(next_sec_delay);
            Some(next_tick.min(phase_end))
        }
    }
}

fn send_notification(body: &str) {
    let _ = Notification::new().summary(APP_DISPLAY_NAME).body(body).show();
}

fn export_gifs_to_desktop() {
    let base = std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir);
    let out_dir = base.join("Desktop").join(GIF_EXPORT_FOLDER_NAME);
    match gif_export::export_all_gifs(&out_dir) {
        Ok(paths) => {
            let _ = Command::new("open").arg(&out_dir).spawn();
            send_notification(&format!(
                "已导出 {} 个透明动图到 ~/Desktop/{GIF_EXPORT_FOLDER_NAME}",
                paths.len()
            ));
        }
        Err(err) => {
            send_notification(&format!("导出 GIF 失败：{err}"));
        }
    }
}

#[cfg(target_os = "macos")]
fn apply_app_icon(choice: AppIconChoice, update_bundle_file: bool) {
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

#[cfg(not(target_os = "macos"))]
fn apply_app_icon(_choice: AppIconChoice, _update_bundle_file: bool) {}

fn build_auto_launch() -> Option<auto_launch::AutoLaunch> {
    let exe = std::env::current_exe().ok()?;
    let mut target = exe.clone();
    for anc in exe.ancestors() {
        if anc.extension().and_then(|e| e.to_str()) == Some("app") {
            target = anc.to_path_buf();
            break;
        }
    }
    AutoLaunchBuilder::new()
        .set_app_name(AUTOLAUNCH_APP_NAME)
        .set_app_path(target.to_str()?)
        .build()
        .ok()
}

fn uninstall() {
    if let Some(al) = build_auto_launch() {
        let _ = al.disable();
    }
    let _ = std::fs::remove_dir_all(store::data_dir());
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

#[cfg(target_os = "macos")]
fn system_idle_secs() -> Option<u64> {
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
                CFDataGetBytes(val, CFRange { location: 0, length: 8 }, buf.as_mut_ptr());
                ns = u64::from_ne_bytes(buf);
            }
        }
        CFRelease(props);
        Some(ns / 1_000_000_000)
    }
}

#[cfg(not(target_os = "macos"))]
fn system_idle_secs() -> Option<u64> {
    None
}

fn handle_cli_args() -> Option<i32> {
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        if arg == "--export-gif" {
            let Some(dir) = args.next() else {
                eprintln!("Usage: dario-tigang --export-gif <output_dir>");
                return Some(2);
            };
            match gif_export::export_all_gifs(Path::new(&dir)) {
                Ok(paths) => {
                    for p in paths {
                        println!("{}", p.display());
                    }
                    return Some(0);
                }
                Err(err) => {
                    eprintln!("Error exporting GIFs: {err}");
                    return Some(1);
                }
            }
        }
    }
    None
}

fn main() {
    if let Some(code) = handle_cli_args() {
        std::process::exit(code);
    }

    let mut event_loop = EventLoopBuilder::new().build();
    event_loop.set_activation_policy(ActivationPolicy::Accessory);

    let mut store = Store::load();
    let mut ai_watcher = AiWatcher::new();
    let initial_ai = ai_watcher.poll();

    let demo_env = std::env::var("DARIO_TIGANG_DEMO").ok();
    let start_demo_mode = is_demo_preview_env(demo_env.as_deref());
    if matches!(
        demo_env.as_deref(),
        Some("ai_claude" | "ai_openai" | "ai_gemini")
    ) {
        if store.ai_sync == AiSyncMode::Off {
            store.ai_sync = AiSyncMode::Breathe;
        }
        store.logo_mode = LogoMode::Auto;
    } else if start_demo_mode {
        store.logo_mode = LogoMode::Auto;
    }

    apply_app_icon(store.app_icon, false);

    let menu = build_menu(&store, &ai_watcher.mode_label(), start_demo_mode);

    let hotkey_manager = GlobalHotKeyManager::new().ok();
    let toggle_hotkey = HotKey::new(Some(Modifiers::ALT | Modifiers::SHIFT), Code::KeyT);
    if let Some(mgr) = &hotkey_manager {
        let _ = mgr.register(toggle_hotkey);
    }

    let initial_style = resolve_effective_logo_style(
        store.logo_mode,
        initial_ai.active,
        initial_ai.provider,
        start_demo_mode && !initial_ai.active,
        0.0,
    );
    let initial_rgb = resolve_color_rgb(store.color, initial_style);
    let initial_icon = icon::render_icon(initial_style, 0.0, false, None, initial_rgb);
    let mut tray_builder = TrayIconBuilder::new()
        .with_id(TRAY_ID)
        .with_menu(Box::new(menu.menu.clone()))
        .with_tooltip(APP_DISPLAY_NAME);
    tray_builder = if initial_rgb.is_none() {
        tray_builder.with_icon_templated(initial_icon)
    } else {
        tray_builder.with_icon(initial_icon)
    };
    let tray = tray_builder.build().ok();

    let mut state = AppState {
        store,
        menu,
        tray,
        audio: AudioPlayer::new(),
        ai_watcher,
        ai_was_active: initial_ai.active,
        ai_activity: initial_ai,
        ai_breathe_start: None,
        demo_mode: start_demo_mode,
        last_auto_train: None,
        last_trace_breathe: None,
        last_trace_style: None,
        session: None,
        pulse: None,
        done_text_until: None,
        tray_text: String::new(),
        icon_t_step: 0,
        icon_dot: false,
        icon_cache: None,
        sit_secs: 0,
        reminded: false,
        last_idle_poll: Instant::now(),
    };
    state.sync_tray_icon();
    state.refresh_menu();
    state.update_idle_tooltip();

    if let Some(demo) = demo_env.as_deref() {
        match demo {
            "train" => state.start_exercise(),
            "remind" => {
                state.sit_secs = state.store.interval_min as u64 * 60;
                state.trigger_reminder();
            }
            "uninstall" => {
                uninstall();
                return;
            }
            _ => {}
        }
    }

    let menu_rx = MenuEvent::receiver();
    let hotkey_rx = GlobalHotKeyEvent::receiver();
    let toggle_hotkey_id = toggle_hotkey.id();

    event_loop.run(move |event, _, control_flow| {
        let _keep_hotkey_alive = &hotkey_manager;

        while let Ok(ev) = hotkey_rx.try_recv() {
            if ev.id == toggle_hotkey_id && ev.state == HotKeyState::Pressed {
                if state.session.is_some() {
                    state.stop_exercise();
                } else {
                    state.start_exercise();
                }
            }
        }

        while let Ok(ev) = menu_rx.try_recv() {
            let id = &ev.id;
            if id == state.menu.toggle.id() {
                if state.session.is_some() {
                    state.stop_exercise();
                } else {
                    state.start_exercise();
                }
            } else if id == state.menu.snooze.id() {
                state.reminded = false;
                state.sit_secs = (state.store.interval_min.max(SNOOZE_MIN) as u64) * 60
                    - (SNOOZE_MIN as u64) * 60;
                state.refresh_menu();
            } else if id == state.menu.demo_mode.id() {
                let enabled = state.menu.demo_mode.is_checked();
                state.set_demo_mode(enabled);
            } else if let Some(idx) = state.menu.logo_modes.iter().position(|m| m.id() == id) {
                for (i, item) in state.menu.logo_modes.iter().enumerate() {
                    item.set_checked(i == idx);
                }
                state.store.logo_mode = LogoMode::ALL[idx];
                state.store.save();
                if state.demo_mode && state.session.is_none() {
                    state.ai_breathe_start = Some(Instant::now());
                    state.last_trace_style = None;
                }
                state.sync_tray_icon();
            } else if let Some(idx) = state.menu.ai_syncs.iter().position(|m| m.id() == id) {
                for (i, item) in state.menu.ai_syncs.iter().enumerate() {
                    item.set_checked(i == idx);
                }
                state.store.ai_sync = AiSyncMode::ALL[idx];
                if !state.demo_mode {
                    state.ai_breathe_start = None;
                }
                state.store.save();
                state.refresh_menu();
                state.sync_tray_icon();
            } else if let Some(idx) = state.menu.app_icons.iter().position(|m| m.id() == id) {
                for (i, item) in state.menu.app_icons.iter().enumerate() {
                    item.set_checked(i == idx);
                }
                let choice = AppIconChoice::ALL[idx];
                state.store.app_icon = choice;
                state.store.save();
                apply_app_icon(choice, true);
            } else if let Some(idx) = state.menu.levels.iter().position(|m| m.id() == id) {
                for (i, item) in state.menu.levels.iter().enumerate() {
                    item.set_checked(i == idx);
                }
                state.store.level = idx;
                state.store.save();
            } else if let Some(idx) = state.menu.intervals.iter().position(|m| m.id() == id) {
                for (i, item) in state.menu.intervals.iter().enumerate() {
                    item.set_checked(i == idx);
                }
                state.store.interval_min = INTERVALS[idx];
                state.sit_secs = 0;
                state.reminded = false;
                state.store.save();
                state.refresh_menu();
            } else if let Some(idx) = state.menu.colors.iter().position(|m| m.id() == id) {
                for (i, item) in state.menu.colors.iter().enumerate() {
                    item.set_checked(i == idx);
                }
                state.store.color = idx;
                state.store.save();
                state.sync_tray_icon();
            } else if id == state.menu.fun_copy.id() {
                state.store.fun_copy = state.menu.fun_copy.is_checked();
                state.store.save();
                state.refresh_menu();
                state.update_idle_tooltip();
            } else if id == state.menu.show_title.id() {
                state.store.show_title = state.menu.show_title.is_checked();
                state.store.save();
                state.sync_tray_icon();
            } else if id == state.menu.sound.id() {
                state.store.sound = state.menu.sound.is_checked();
                state.store.save();
                if state.store.sound {
                    state.audio.play(Cue::Done);
                }
            } else if id == state.menu.notify.id() {
                state.store.notify = state.menu.notify.is_checked();
                state.store.save();
                if state.store.notify {
                    let preview = if state.store.fun_copy {
                        "达里奥/奥特曼会以这种方式提醒你提肛"
                    } else {
                        "提醒会以这种方式出现"
                    };
                    send_notification(preview);
                }
            } else if id == state.menu.autostart.id() {
                let want = state.menu.autostart.is_checked();
                if let Some(al) = build_auto_launch() {
                    let res = if want { al.enable() } else { al.disable() };
                    if res.is_err() {
                        state.menu.autostart.set_checked(!want);
                    }
                }
                state.store.autostart = state.menu.autostart.is_checked();
                state.store.save();
            } else if id == state.menu.export_gif.id() {
                export_gifs_to_desktop();
            } else if id == state.menu.uninstall.id() {
                uninstall();
                state.tray = None;
                *control_flow = ControlFlow::Exit;
                return;
            } else if id == state.menu.quit.id() {
                state.tray = None;
                *control_flow = ControlFlow::Exit;
                return;
            }
        }

        if let Event::MainEventsCleared | Event::NewEvents(_) = event {
            state.audio.maybe_release();
            let now = Instant::now();

            state.poll_ai_state(now);

            if let Some(next_wake) = state.tick_exercise() {
                *control_flow = ControlFlow::WaitUntil(next_wake);
                return;
            }

            if let Some(until) = state.done_text_until {
                if now >= until {
                    state.done_text_until = None;
                    state.set_tray_text("");
                }
            }

            state.poll_sit_timer(now);

            if let Some(pulse) = &state.pulse {
                let p = pulse.start.elapsed().as_secs_f32() / pulse.dur.as_secs_f32();
                if p < 1.0 {
                    let t = (pulse.curve)(p);
                    state.icon_t_step = (t * 40.0).round() as i32;
                    state.icon_dot = state.reminded;
                    state.sync_tray_icon();
                    *control_flow = ControlFlow::WaitUntil(now + Duration::from_millis(33));
                    return;
                } else {
                    state.pulse = None;
                }
            }

            let ai_breathing =
                state.store.ai_sync == AiSyncMode::Breathe && state.ai_activity.active;
            if should_breathe(state.store.ai_sync, state.ai_activity.active, state.demo_mode) {
                let start = *state.ai_breathe_start.get_or_insert(now);
                let elapsed_secs = now.saturating_duration_since(start).as_secs_f32();
                let style = state.current_logo_style_at(now);
                let (phase, t) = breathe_wave_sample(style, elapsed_secs);
                state.icon_t_step = (t * 40.0).round() as i32;
                state.icon_dot = state.reminded;
                state.sync_tray_icon_at(now);

                if trace_enabled() {
                    let style_changed = state.last_trace_style != Some(style);
                    let should_log = style_changed
                        || state
                            .last_trace_breathe
                            .map(|last| now.duration_since(last) >= Duration::from_millis(300))
                            .unwrap_or(true);
                    if should_log {
                        state.last_trace_breathe = Some(now);
                        state.last_trace_style = Some(style);
                        let kind = if ai_breathing {
                            "ai_breathe"
                        } else {
                            "demo_breathe"
                        };
                        eprintln!(
                            "{:.2}s {kind} style={} phase={:.2} icon_t={:.2}",
                            trace_elapsed(),
                            style.slug(),
                            phase,
                            state.icon_t_step as f32 / 40.0
                        );
                    }
                }

                *control_flow = ControlFlow::WaitUntil(now + Duration::from_millis(33));
                return;
            }

            state.ai_breathe_start = None;
            state.last_trace_style = None;
            state.icon_t_step = 0;
            state.icon_dot = state.reminded;
            state.sync_tray_icon_at(now);

            let mut next_wake = state.last_idle_poll + Duration::from_secs(IDLE_POLL_SECS);
            if state.store.ai_sync != AiSyncMode::Off || state.store.logo_mode == LogoMode::Auto {
                next_wake = next_wake.min(now + Duration::from_millis(AI_POLL_WAKE_MS));
            }
            if let Some(until) = state.done_text_until {
                next_wake = next_wake.min(until);
            }
            if state.audio.is_stream_open() {
                next_wake = next_wake.min(now + Duration::from_secs(1));
            }
            *control_flow = ControlFlow::WaitUntil(next_wake);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn logo_auto_mode_maps_providers_and_idle_fallback() {
        assert_eq!(
            resolve_logo_style(LogoMode::Auto, None),
            LogoStyle::Claude
        );
        assert_eq!(
            resolve_logo_style(LogoMode::Auto, Some(AiProvider::Claude)),
            LogoStyle::Claude
        );
        assert_eq!(
            resolve_logo_style(LogoMode::Auto, Some(AiProvider::OpenAI)),
            LogoStyle::OpenAI
        );
        assert_eq!(
            resolve_logo_style(LogoMode::Auto, Some(AiProvider::Gemini)),
            LogoStyle::Gemini
        );
        assert_eq!(
            resolve_logo_style(LogoMode::ClaudeCode, Some(AiProvider::OpenAI)),
            LogoStyle::ClaudeCode
        );
    }

    #[test]
    fn color_resolution_supports_system_brand_and_fixed() {
        assert_eq!(resolve_color_rgb(0, LogoStyle::Claude), None);
        assert_eq!(
            resolve_color_rgb(1, LogoStyle::Claude),
            Some(LogoStyle::Claude.brand_rgb())
        );
        assert_eq!(
            resolve_color_rgb(1, LogoStyle::OpenAI),
            Some(LogoStyle::OpenAI.brand_rgb())
        );
        assert_eq!(
            resolve_color_rgb(1, LogoStyle::Gemini),
            Some(LogoStyle::Gemini.brand_rgb())
        );
        assert_eq!(
            resolve_color_rgb(2, LogoStyle::OpenAI),
            Some([0xd9, 0x77, 0x57])
        );
    }

    #[test]
    fn reminder_copy_respects_fun_copy_toggle() {
        assert_eq!(
            format_reminder_copy(45, false, LogoStyle::Claude),
            "已经坐了 45 分钟，动一下"
        );
        assert!(format_reminder_copy(45, true, LogoStyle::Claude).contains("达里奥"));
        assert!(format_reminder_copy(45, true, LogoStyle::OpenAI).contains("奥特曼"));
        assert!(format_reminder_copy(45, true, LogoStyle::Gemini).contains("Gemini"));
    }

    #[test]
    fn demo_mode_auto_cycles_trio_and_respects_real_ai_or_fixed_skin() {
        assert_eq!(
            resolve_effective_logo_style(LogoMode::Auto, false, None, true, 0.0),
            LogoStyle::Claude
        );
        assert_eq!(
            resolve_effective_logo_style(LogoMode::Auto, false, None, true, 3.59),
            LogoStyle::Claude
        );
        assert_eq!(
            resolve_effective_logo_style(LogoMode::Auto, false, None, true, 3.60),
            LogoStyle::OpenAI
        );
        assert_eq!(
            resolve_effective_logo_style(LogoMode::Auto, false, None, true, 7.19),
            LogoStyle::OpenAI
        );
        assert_eq!(
            resolve_effective_logo_style(LogoMode::Auto, false, None, true, 7.20),
            LogoStyle::Gemini
        );
        assert_eq!(
            resolve_effective_logo_style(LogoMode::Auto, false, None, true, 10.79),
            LogoStyle::Gemini
        );
        assert_eq!(
            resolve_effective_logo_style(LogoMode::Auto, false, None, true, 10.80),
            LogoStyle::Claude
        );

        assert_eq!(
            resolve_effective_logo_style(
                LogoMode::Auto,
                true,
                Some(AiProvider::Gemini),
                true,
                0.5
            ),
            LogoStyle::Gemini
        );

        for t in [0.0, 4.0, 8.0] {
            assert_eq!(
                resolve_effective_logo_style(LogoMode::ClaudeCode, false, None, true, t),
                LogoStyle::ClaudeCode
            );
            assert_eq!(
                resolve_effective_logo_style(LogoMode::OpenAI, false, None, true, t),
                LogoStyle::OpenAI
            );
            assert_eq!(
                resolve_effective_logo_style(LogoMode::Gemini, false, None, true, t),
                LogoStyle::Gemini
            );
        }

        assert_eq!(
            resolve_effective_logo_style(LogoMode::Auto, false, None, false, 5.0),
            LogoStyle::Claude
        );
    }

    #[test]
    fn demo_mode_breathing_state_wave_and_status_copy() {
        assert!(should_breathe(AiSyncMode::Off, false, true));
        assert!(should_breathe(AiSyncMode::Breathe, false, true));
        assert!(should_breathe(AiSyncMode::AutoTrain, false, true));

        assert!(!should_breathe(AiSyncMode::Off, true, false));
        assert!(!should_breathe(AiSyncMode::AutoTrain, true, false));
        assert!(!should_breathe(AiSyncMode::Breathe, false, false));
        assert!(should_breathe(AiSyncMode::Breathe, true, false));

        let (p0, t0) = breathe_wave_sample(LogoStyle::Claude, 0.0);
        assert!(p0.abs() < 1e-5 && t0.abs() < 1e-5);
        let (_p_hold, t_hold) = breathe_wave_sample(LogoStyle::OpenAI, 1.8 * 0.30);
        assert!((t_hold - 1.0).abs() < 1e-5);
        let (p_switch, t_switch) = breathe_wave_sample(LogoStyle::OpenAI, DEMO_TRIO_SLOT_SECS);
        assert!(p_switch.abs() < 1e-5 && t_switch.abs() < 1e-5);

        let (_p_cli, t_cli) = breathe_wave_sample(LogoStyle::ClaudeCode, 1.2 * 0.47);
        assert!((t_cli - 1.0).abs() < 1e-5);

        assert!(is_demo_preview_env(Some("demo")));
        assert!(is_demo_preview_env(Some("preview")));
        assert!(!is_demo_preview_env(Some("train")));
        assert!(!is_demo_preview_env(Some("ai_claude")));
        assert!(!is_demo_preview_env(None));

        let idle = AiActivity::default();
        assert_eq!(format_status_suffix(&idle, true, false), None);
        assert_eq!(
            format_status_suffix(&idle, true, true).as_deref(),
            Some(" · 演示模式")
        );
        assert_eq!(format_idle_tooltip(&idle, true, false), APP_DISPLAY_NAME);
        assert_eq!(
            format_idle_tooltip(&idle, true, true),
            "达里奥提肛小助手 · 演示模式"
        );

        let active_ai = AiActivity {
            active: true,
            provider: Some(AiProvider::OpenAI),
            active_count: 1,
            status_text: "Codex 运行中".to_string(),
        };
        let suffix = format_status_suffix(&active_ai, true, true).unwrap();
        assert!(suffix.contains("奥特曼"));
        assert!(!suffix.contains("演示模式"));
        assert_eq!(
            format_idle_tooltip(&active_ai, true, true),
            "达里奥提肛小助手 · 奥特曼正在干活"
        );
    }
}
