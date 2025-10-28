use crate::error::{CaffeinateError, Result};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::str::FromStr;

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct AppConfig {
    #[serde(default = "default_version")]
    pub version: u32,
    #[serde(default)]
    pub icons: IconsConfig,
    #[serde(default)]
    pub behavior: BehaviorConfig,
    #[serde(default)]
    pub hotkey: HotkeyConfig,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct IconsConfig {
    #[serde(default)]
    pub font: IconFontDefaults,
    #[serde(default = "default_icon_active")]
    pub active: IconDefinition,
    #[serde(default = "default_icon_inactive")]
    pub inactive: IconDefinition,
    #[serde(default)]
    pub embedded: EmbeddedIconConfig,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct IconFontDefaults {
    #[serde(default = "default_font_name")]
    pub font_name: String,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct IconDefinition {
    pub source: String, // "embedded", "file", or "font"
    #[serde(skip_serializing_if = "Option::is_none")]
    pub path: Option<String>, // For file source
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>, // Freedesktop icon name (fallback)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub value: Option<String>, // For font source (the glyph/character)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub font_name: Option<String>, // Override default font
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct EmbeddedIconConfig {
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
    #[serde(default)]
    pub toggle: Option<HotkeyAction>,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct HotkeyAction {
    #[serde(default = "default_true")]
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

// IconSource enum for type-safe source handling
#[derive(Debug, Clone, PartialEq)]
pub enum IconSource {
    Embedded,
    File,
    Font,
}

impl FromStr for IconSource {
    type Err = CaffeinateError;

    fn from_str(s: &str) -> Result<Self> {
        match s.to_lowercase().as_str() {
            "embedded" => Ok(IconSource::Embedded),
            "file" => Ok(IconSource::File),
            "font" => Ok(IconSource::Font),
            _ => Err(CaffeinateError::Config {
                message: format!("Invalid icon source: {}. Must be 'embedded', 'file', or 'font'", s),
            }),
        }
    }
}

impl IconDefinition {
    /// Parse the source field into an enum for easier matching
    pub fn get_source(&self) -> Result<IconSource> {
        IconSource::from_str(&self.source)
    }

    /// Check if this icon definition uses embedded source
    pub fn is_embedded(&self) -> bool {
        self.source.to_lowercase() == "embedded"
    }

    /// Check if this icon definition uses file source
    pub fn is_file(&self) -> bool {
        self.source.to_lowercase() == "file"
    }

    /// Check if this icon definition uses font source
    pub fn is_font(&self) -> bool {
        self.source.to_lowercase() == "font"
    }

    /// Get the font name to use (either override or default)
    pub fn get_font_name(&self, default_font: &str) -> String {
        self.font_name.clone().unwrap_or_else(|| default_font.to_string())
    }

    /// Get the full path for file-based icons
    pub fn get_file_path(&self) -> Option<PathBuf> {
        self.path.as_ref().map(PathBuf::from)
    }

    /// Validate the icon definition based on its source
    pub fn validate(&self) -> Result<()> {
        match self.get_source()? {
            IconSource::File => {
                if self.path.is_none() {
                    return Err(CaffeinateError::Config {
                        message: "File source requires 'path' field".into(),
                    });
                }
            }
            IconSource::Font => {
                if self.value.is_none() {
                    return Err(CaffeinateError::Config {
                        message: "Font source requires 'value' field (the glyph/character)".into(),
                    });
                }
            }
            IconSource::Embedded => {
                // Embedded doesn't require additional fields
            }
        }
        Ok(())
    }
}

// Default value functions for serde
fn default_version() -> u32 {
    1
}

fn default_font_name() -> String {
    "monospace".into() // System default monospace font
}

fn default_icon_active() -> IconDefinition {
    IconDefinition {
        source: "embedded".into(),
        path: None,
        name: Some("caffeine-on".into()), // Freedesktop fallback
        value: None,
        font_name: None,
    }
}

fn default_icon_inactive() -> IconDefinition {
    IconDefinition {
        source: "embedded".into(),
        path: None,
        name: Some("caffeine-off".into()), // Freedesktop fallback
        value: None,
        font_name: None,
    }
}

fn default_auto_detect() -> bool {
    true
}

fn default_show_notifications() -> bool {
    true
}

fn default_true() -> bool {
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
            version: default_version(),
            icons: IconsConfig::default(),
            behavior: BehaviorConfig::default(),
            hotkey: HotkeyConfig::default(),
        }
    }
}

impl Default for IconsConfig {
    fn default() -> Self {
        Self {
            font: IconFontDefaults::default(),
            active: default_icon_active(),
            inactive: default_icon_inactive(),
            embedded: EmbeddedIconConfig::default(),
        }
    }
}

impl Default for IconFontDefaults {
    fn default() -> Self {
        Self {
            font_name: default_font_name(),
        }
    }
}

impl Default for EmbeddedIconConfig {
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
            toggle: Some(HotkeyAction::default()),
        }
    }
}

impl Default for HotkeyAction {
    fn default() -> Self {
        Self {
            enabled: default_true(),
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
