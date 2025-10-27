use crate::config::AppConfig;
use crate::tray::icons::generate_tray_icons;
use crate::utils::detect_dark_theme;
use crate::wayland::WaylandInhibitor;
use ksni::TrayMethods;
use std::sync::{Arc, Mutex};

pub struct MinimalTray {
    wayland_handle: Arc<Mutex<Option<WaylandInhibitor>>>,
    is_active: Arc<Mutex<bool>>,
    config: AppConfig,
}

impl MinimalTray {
    pub fn new(config: AppConfig) -> crate::error::Result<Self> {
        let wayland_inhibitor = WaylandInhibitor::new()?;
        Ok(Self {
            wayland_handle: Arc::new(Mutex::new(Some(wayland_inhibitor))),
            is_active: Arc::new(Mutex::new(false)),
            config,
        })
    }

    pub async fn spawn_tray(self) -> crate::error::Result<()> {
        let _handle = self
            .spawn()
            .await
            .map_err(|e| crate::error::CaffeinateError::Config {
                message: format!("Failed to spawn tray: {}", e),
            })?;

        // Keep the handle alive by holding it and waiting indefinitely
        std::future::pending::<()>().await;
        Ok(())
    }

    fn toggle_caffeine(&self) -> crate::error::Result<()> {
        let mut wayland_guard =
            self.wayland_handle
                .lock()
                .map_err(|_| crate::error::CaffeinateError::Config {
                    message: "Failed to acquire wayland mutex".into(),
                })?;

        if let Some(ref mut inhibitor) = wayland_guard.as_mut() {
            let new_state = inhibitor.toggle_inhibitor()?;
            if let Ok(mut active) = self.is_active.lock() {
                *active = new_state;
            }
            log::info!(
                "Caffeinate is now {}",
                if new_state { "ACTIVE" } else { "INACTIVE" }
            );
        }
        Ok(())
    }

    fn get_is_dark_theme(&self) -> bool {
        if self.config.theme.force_dark {
            return true;
        }
        if self.config.theme.auto_detect {
            return detect_dark_theme();
        }
        false
    }

    fn get_is_active(&self) -> bool {
        self.is_active.lock().map(|a| *a).unwrap_or(false)
    }

    fn set_timeout(&mut self, minutes: u64) {
        self.config.behavior.auto_disable_timeout = minutes;
        if let Err(e) = self.config.save() {
            log::error!("Failed to save timeout setting: {}", e);
        } else {
            log::info!("Timeout set to {} minutes", minutes);
        }
    }

    fn get_timeout(&self) -> u64 {
        self.config.behavior.auto_disable_timeout
    }

    fn prompt_custom_timeout() -> Option<u64> {
        // Try different dialog tools in order of preference
        let dialogs = [
            (
                "zenity",
                vec![
                    "--entry",
                    "--title=Set Timeout",
                    "--text=Enter timeout in minutes (0 for no timeout):",
                    "--entry-text=30",
                ],
            ),
            (
                "kdialog",
                vec![
                    "--title",
                    "Set Timeout",
                    "--inputbox",
                    "Enter timeout in minutes (0 for no timeout):",
                    "30",
                ],
            ),
        ];

        for (cmd, args) in &dialogs {
            if let Ok(output) = std::process::Command::new(cmd).args(args).output() {
                if output.status.success() {
                    let input = String::from_utf8_lossy(&output.stdout).trim().to_string();
                    if let Ok(minutes) = input.parse::<u64>() {
                        return Some(minutes);
                    }
                }
            }
        }

        log::warn!("No dialog tool available (zenity/kdialog). Use --timeout CLI flag instead.");
        None
    }
}

impl ksni::Tray for MinimalTray {
    fn id(&self) -> String {
        format!("caffeinate-{}", std::process::id())
    }

    fn title(&self) -> String {
        if self.get_is_active() {
            "Caffeinate (Active)".into()
        } else {
            "Caffeinate (Inactive)".into()
        }
    }

    fn icon_pixmap(&self) -> Vec<ksni::Icon> {
        let is_dark = self.get_is_dark_theme();
        let is_active = self.get_is_active();
        generate_tray_icons(&self.config.icons, is_active, is_dark)
    }

    fn menu(&self) -> Vec<ksni::MenuItem<Self>> {
        use ksni::menu::*;

        let is_active = self.get_is_active();
        let current_timeout = self.get_timeout();
        let timeout_label = if current_timeout == 0 {
            "Timeout: None".to_string()
        } else {
            format!("Timeout: {} min", current_timeout)
        };

        vec![
            StandardItem {
                label: if is_active {
                    "Status: Active (preventing idle)".into()
                } else {
                    "Status: Inactive (idle allowed)".into()
                },
                enabled: false,
                ..Default::default()
            }
            .into(),
            StandardItem {
                label: timeout_label,
                enabled: false,
                ..Default::default()
            }
            .into(),
            MenuItem::Separator,
            StandardItem {
                label: if is_active {
                    "Disable Caffeinate".into()
                } else {
                    "Enable Caffeinate".into()
                },
                activate: Box::new(|this: &mut Self| {
                    if let Err(e) = this.toggle_caffeine() {
                        log::error!("Error toggling caffeine: {}", e);
                    }
                }),
                ..Default::default()
            }
            .into(),
            MenuItem::Separator,
            SubMenu {
                label: "Set Timeout".into(),
                submenu: vec![
                    CheckmarkItem {
                        label: "No timeout".into(),
                        checked: current_timeout == 0,
                        activate: Box::new(|this: &mut Self| {
                            this.set_timeout(0);
                        }),
                        ..Default::default()
                    }
                    .into(),
                    CheckmarkItem {
                        label: "15 minutes".into(),
                        checked: current_timeout == 15,
                        activate: Box::new(|this: &mut Self| {
                            this.set_timeout(15);
                        }),
                        ..Default::default()
                    }
                    .into(),
                    CheckmarkItem {
                        label: "30 minutes".into(),
                        checked: current_timeout == 30,
                        activate: Box::new(|this: &mut Self| {
                            this.set_timeout(30);
                        }),
                        ..Default::default()
                    }
                    .into(),
                    CheckmarkItem {
                        label: "1 hour".into(),
                        checked: current_timeout == 60,
                        activate: Box::new(|this: &mut Self| {
                            this.set_timeout(60);
                        }),
                        ..Default::default()
                    }
                    .into(),
                    CheckmarkItem {
                        label: "2 hours".into(),
                        checked: current_timeout == 120,
                        activate: Box::new(|this: &mut Self| {
                            this.set_timeout(120);
                        }),
                        ..Default::default()
                    }
                    .into(),
                    CheckmarkItem {
                        label: "4 hours".into(),
                        checked: current_timeout == 240,
                        activate: Box::new(|this: &mut Self| {
                            this.set_timeout(240);
                        }),
                        ..Default::default()
                    }
                    .into(),
                    MenuItem::Separator,
                    StandardItem {
                        label: "Custom...".into(),
                        activate: Box::new(|this: &mut Self| {
                            if let Some(minutes) = Self::prompt_custom_timeout() {
                                this.set_timeout(minutes);
                            }
                        }),
                        ..Default::default()
                    }
                    .into(),
                ],
                ..Default::default()
            }
            .into(),
            MenuItem::Separator,
            StandardItem {
                label: "Quit".into(),
                activate: Box::new(|_this: &mut Self| {
                    log::info!("Quitting Caffeinate...");
                    std::process::exit(0);
                }),
                ..Default::default()
            }
            .into(),
        ]
    }

    fn activate(&mut self, _x: i32, _y: i32) {
        if let Err(e) = self.toggle_caffeine() {
            log::error!("Error toggling caffeine: {}", e);
        }
    }
}
