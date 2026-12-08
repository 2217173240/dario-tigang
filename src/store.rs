use chrono::{Days, Local};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum LogoMode {
    #[default]
    Auto,
    Claude,
    ClaudeCode,
    OpenAI,
    Gemini,
}

impl LogoMode {
    pub const ALL: [LogoMode; 5] = [
        LogoMode::Auto,
        LogoMode::Claude,
        LogoMode::ClaudeCode,
        LogoMode::OpenAI,
        LogoMode::Gemini,
    ];
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum AiSyncMode {
    Off,
    #[default]
    Breathe,
    AutoTrain,
}

impl AiSyncMode {
    pub const ALL: [AiSyncMode; 3] = [
        AiSyncMode::Off,
        AiSyncMode::Breathe,
        AiSyncMode::AutoTrain,
    ];

    pub fn label(self) -> &'static str {
        match self {
            AiSyncMode::Off => "关闭联动",
            AiSyncMode::Breathe => "AI 在跑就跟着缩（伴随呼吸）",
            AiSyncMode::AutoTrain => "AI 在跑就拉起提肛节拍",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum AppIconChoice {
    #[default]
    Dario,
    Altman,
}

impl AppIconChoice {
    pub const ALL: [AppIconChoice; 2] = [AppIconChoice::Dario, AppIconChoice::Altman];

    pub fn label(self) -> &'static str {
        match self {
            AppIconChoice::Dario => "达里奥（橘毛绒）",
            AppIconChoice::Altman => "奥特曼（绿毛绒）",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Store {
    pub records: BTreeMap<String, u32>,
    pub level: usize,
    pub interval_min: u32,
    pub sound: bool,
    pub notify: bool,
    pub show_title: bool,
    pub autostart: bool,
    pub color: usize,
    pub logo_mode: LogoMode,
    pub ai_sync: AiSyncMode,
    pub app_icon: AppIconChoice,
    pub fun_copy: bool,
}

impl Default for Store {
    fn default() -> Self {
        Self {
            records: BTreeMap::new(),
            level: 0,
            interval_min: 45,
            sound: false,
            notify: false,
            show_title: true,
            autostart: false,
            color: 0,
            logo_mode: LogoMode::Auto,
            ai_sync: AiSyncMode::Breathe,
            app_icon: AppIconChoice::Dario,
            fun_copy: true,
        }
    }
}

pub fn data_dir() -> PathBuf {
    if let Ok(home) = std::env::var("HOME") {
        PathBuf::from(home)
            .join("Library/Application Support")
            .join("DarioTiGang")
    } else {
        std::env::temp_dir().join("DarioTiGang")
    }
}

pub fn state_path() -> PathBuf {
    let dir = data_dir();
    let _ = fs::create_dir_all(&dir);
    dir.join("state.json")
}

impl Store {
    pub fn load() -> Self {
        let path = state_path();
        match fs::read_to_string(&path) {
            Ok(content) => serde_json::from_str(&content).unwrap_or_default(),
            Err(_) => Self::default(),
        }
    }

    pub fn save(&self) {
        let path = state_path();
        if let Ok(json) = serde_json::to_string_pretty(self) {
            let _ = fs::write(path, json);
        }
    }

    pub fn record_today(&mut self) {
        let key = Local::now().format("%Y-%m-%d").to_string();
        *self.records.entry(key).or_insert(0) += 1;
        self.save();
    }

    pub fn today_count(&self) -> u32 {
        let key = Local::now().format("%Y-%m-%d").to_string();
        self.records.get(&key).copied().unwrap_or(0)
    }

    pub fn streak(&self) -> u32 {
        let mut day = Local::now().date_naive();
        let today_key = day.format("%Y-%m-%d").to_string();
        if self.records.get(&today_key).copied().unwrap_or(0) == 0 {
            let Some(prev) = day.checked_sub_days(Days::new(1)) else {
                return 0;
            };
            day = prev;
        }
        let mut count = 0u32;
        loop {
            let key = day.format("%Y-%m-%d").to_string();
            if self.records.get(&key).copied().unwrap_or(0) > 0 {
                count += 1;
                let Some(prev) = day.checked_sub_days(Days::new(1)) else {
                    break;
                };
                day = prev;
            } else {
                break;
            }
        }
        count
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn partial_state_json_deserializes_with_defaults() {
        let partial = r#"{
            "records": {"2026-12-07": 3},
            "level": 1,
            "interval_min": 60,
            "sound": true,
            "notify": true,
            "show_title": false,
            "autostart": true,
            "color": 0
        }"#;
        let store: Store = serde_json::from_str(partial).expect("parse partial state");
        assert_eq!(store.records.get("2026-12-07"), Some(&3));
        assert_eq!(store.level, 1);
        assert_eq!(store.interval_min, 60);
        assert!(store.sound);
        assert!(store.notify);
        assert!(!store.show_title);
        assert!(store.autostart);
        assert_eq!(store.color, 0);
        assert_eq!(store.logo_mode, LogoMode::Auto);
        assert_eq!(store.ai_sync, AiSyncMode::Breathe);
        assert_eq!(store.app_icon, AppIconChoice::Dario);
        assert!(store.fun_copy);
    }

    #[test]
    fn default_store_is_clean_menubar_template() {
        let store = Store::default();
        assert_eq!(store.color, 0);
        assert_eq!(store.logo_mode, LogoMode::Auto);
        assert_eq!(store.ai_sync, AiSyncMode::Breathe);
        assert_eq!(store.app_icon, AppIconChoice::Dario);
        assert!(store.fun_copy);
        assert_eq!(LogoMode::ALL.len(), 5);
        assert_eq!(AppIconChoice::ALL.len(), 2);
    }

    #[test]
    fn round_trip_store_fields() {
        let store = Store {
            logo_mode: LogoMode::OpenAI,
            ai_sync: AiSyncMode::AutoTrain,
            app_icon: AppIconChoice::Altman,
            fun_copy: false,
            color: 1,
            ..Store::default()
        };
        let json = serde_json::to_string(&store).expect("serialize");
        let parsed: Store = serde_json::from_str(&json).expect("deserialize");
        assert_eq!(parsed.logo_mode, LogoMode::OpenAI);
        assert_eq!(parsed.ai_sync, AiSyncMode::AutoTrain);
        assert_eq!(parsed.app_icon, AppIconChoice::Altman);
        assert!(!parsed.fun_copy);
        assert_eq!(parsed.color, 1);
    }

    #[test]
    fn data_dir_uses_dario_tigang_folder() {
        let dir = data_dir();
        assert_eq!(
            dir.file_name().and_then(|s| s.to_str()),
            Some("DarioTiGang")
        );
    }
}
