use crate::error::{CaffeinateError, Result};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct AppConfig {
    #[serde(default)]
    pub icons: IconConfig,
    #[serde(default)]
    pub theme: ThemeConfig,
    #[serde(default)]
    pub behavior: BehaviorConfig,
    #[serde(default)]
    pub hotkey: HotkeyConfig,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct IconConfig {
    #[serde(default = "default_active_icon")]
    pub active: String,
    #[serde(default = "default_inactive_icon")]
    pub inactive: String,
    #[serde(default)]
    pub use_nerd_font: bool,
    #[serde(default = "default_system_active_icon")]
    pub system_active: String,
    #[serde(default = "default_system_inactive_icon")]
    pub system_inactive: String,
    #[serde(default)]
    pub nerd_font_family: Option<String>,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct ThemeConfig {
    #[serde(default = "default_auto_detect")]
    pub auto_detect: bool,
    #[serde(default)]
    pub force_dark: bool,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct BehaviorConfig {
    #[serde(default)]
    pub auto_disable_timeout: u64,
    #[serde(default = "default_show_notifications")]
    pub show_notifications: bool,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct HotkeyConfig {
    #[serde(default)]
    pub enabled: bool,
    #[serde(default = "default_hotkey_id")]
    pub id: String,
    #[serde(default = "default_hotkey_app_id")]
    pub app_id: String,
    #[serde(default = "default_hotkey_description")]
    pub description: String,
    #[serde(default = "default_hotkey_trigger_description")]
    pub trigger_description: String,
}

// Default value functions for serde
fn default_active_icon() -> String {
    "☕".into()
}

fn default_inactive_icon() -> String {
    "💤".into()
}

fn default_system_active_icon() -> String {
    "caffeine-on".into()
}

fn default_system_inactive_icon() -> String {
    "caffeine-off".into()
}

fn default_auto_detect() -> bool {
    true
}

fn default_show_notifications() -> bool {
    true
}

fn default_hotkey_id() -> String {
    "toggle".into()
}

fn default_hotkey_app_id() -> String {
    "com.github.caffeinate".into()
}

fn default_hotkey_description() -> String {
    "Toggle idle inhibitor".into()
}

fn default_hotkey_trigger_description() -> String {
    "Super+Shift+C".into()
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            icons: IconConfig::default(),
            theme: ThemeConfig::default(),
            behavior: BehaviorConfig::default(),
            hotkey: HotkeyConfig::default(),
        }
    }
}

impl Default for IconConfig {
    fn default() -> Self {
        Self {
            active: default_active_icon(),
            inactive: default_inactive_icon(),
            use_nerd_font: false,
            system_active: default_system_active_icon(),
            system_inactive: default_system_inactive_icon(),
            nerd_font_family: None,
        }
    }
}

impl Default for ThemeConfig {
    fn default() -> Self {
        Self {
            auto_detect: default_auto_detect(),
            force_dark: false,
        }
    }
}

impl Default for BehaviorConfig {
    fn default() -> Self {
        Self {
            auto_disable_timeout: 0,
            show_notifications: default_show_notifications(),
        }
    }
}

impl Default for HotkeyConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            id: default_hotkey_id(),
            app_id: default_hotkey_app_id(),
            description: default_hotkey_description(),
            trigger_description: default_hotkey_trigger_description(),
        }
    }
}

impl AppConfig {
    pub fn load() -> Result<Self> {
        let config_path = Self::config_path()?;

        if config_path.exists() {
            let content = std::fs::read_to_string(&config_path)?;
            let config = toml::from_str(&content)?;
            Ok(config)
        } else {
            let default_config = Self::default();
            default_config.save()?;
            Ok(default_config)
        }
    }

    pub fn save(&self) -> Result<()> {
        let config_path = Self::config_path()?;
        let parent = config_path
            .parent()
            .ok_or_else(|| CaffeinateError::Config {
                message: format!("Invalid config path: {}", config_path.display()),
            })?;
        std::fs::create_dir_all(parent)?;

        let toml_string = toml::to_string_pretty(self).map_err(|e| CaffeinateError::Config {
            message: format!("Failed to serialize config: {}", e),
        })?;
        std::fs::write(&config_path, toml_string)?;
        Ok(())
    }

    fn config_path() -> Result<PathBuf> {
        dirs::config_dir()
            .ok_or_else(|| CaffeinateError::Config {
                message: "Could not find config directory".into(),
            })
            .map(|dir| dir.join("caffeinate").join("config.toml"))
    }
}
