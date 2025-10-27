use crate::error::{CaffeinateError, Result};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct AppConfig {
    pub icons: IconConfig,
    pub theme: ThemeConfig,
    pub behavior: BehaviorConfig,
    #[serde(default)]
    pub hotkey: HotkeyConfig,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct IconConfig {
    pub active: String,
    pub inactive: String,
    pub use_nerd_font: bool,
    pub system_active: String,
    pub system_inactive: String,
    #[serde(default)]
    pub nerd_font_family: Option<String>,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct ThemeConfig {
    pub auto_detect: bool,
    pub force_dark: bool,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct BehaviorConfig {
    pub auto_disable_timeout: u64,
    pub show_notifications: bool,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct HotkeyConfig {
    pub enabled: bool,
    pub id: String,
    pub app_id: String,
    pub description: String,
    pub trigger_description: String,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            icons: IconConfig {
                active: "☕".into(),
                inactive: "💤".into(),
                use_nerd_font: false,
                system_active: "caffeine-on".into(),
                system_inactive: "caffeine-off".into(),
                nerd_font_family: None,
            },
            theme: ThemeConfig {
                auto_detect: true,
                force_dark: false,
            },
            behavior: BehaviorConfig {
                auto_disable_timeout: 0,
                show_notifications: true,
            },
            hotkey: HotkeyConfig::default(),
        }
    }
}

impl Default for HotkeyConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            id: "toggle".into(),
            app_id: "com.github.caffeinate".into(),
            description: "Toggle idle inhibitor".into(),
            trigger_description: "Super+Shift+C".into(),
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
