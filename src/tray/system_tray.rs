use ksni::{Tray, TrayMethods};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use crate::config::AppConfig;
use crate::error::Result;
use crate::tray::icons::generate_tray_icons;
use crate::utils::detect_dark_theme;
use crate::wayland::WaylandInhibitor;

pub struct SystemTray {
    is_active: bool,
    config: AppConfig,
    wayland_handle: Arc<Mutex<Option<WaylandInhibitor>>>,
    timeout_cancel: Arc<AtomicBool>,
}

impl SystemTray {
    pub fn new(config: AppConfig) -> Result<Self> {
        let wayland_inhibitor = WaylandInhibitor::new()?;

        Ok(Self {
            is_active: false,
            config,
            wayland_handle: Arc::new(Mutex::new(Some(wayland_inhibitor))),
            timeout_cancel: Arc::new(AtomicBool::new(false)),
        })
    }

    pub async fn spawn_tray(self) -> Result<()> {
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

    pub fn toggle_caffeine(&mut self) -> Result<()> {
        let mut wayland_guard =
            self.wayland_handle
                .lock()
                .map_err(|_| crate::error::CaffeinateError::Config {
                    message: "Failed to acquire wayland mutex".into(),
                })?;

        if let Some(ref mut inhibitor) = wayland_guard.as_mut() {
            let new_state = inhibitor.toggle_inhibitor()?;
            self.is_active = new_state;

            drop(wayland_guard);

            if new_state {
                self.notify_enabled();
                self.start_timeout();
            } else {
                self.notify_disabled();
                self.cancel_timeout();
            }
        }
        Ok(())
    }

    fn notify_enabled(&self) {
        if self.config.behavior.show_notifications {
            log::info!("Caffeinate enabled - preventing idle/sleep");
        }
    }

    fn notify_disabled(&self) {
        if self.config.behavior.show_notifications {
            log::info!("Caffeinate disabled - allowing idle/sleep");
        }
    }

    fn start_timeout(&mut self) {
        if self.config.behavior.auto_disable_timeout == 0 {
            return;
        }

        self.cancel_timeout();

        let timeout_duration = Duration::from_secs(self.config.behavior.auto_disable_timeout * 60);
        let wayland_handle = Arc::clone(&self.wayland_handle);
        let show_notifications = self.config.behavior.show_notifications;
        let cancel_flag = Arc::clone(&self.timeout_cancel);

        std::thread::spawn(move || {
            let sleep_interval = Duration::from_millis(500);
            let mut elapsed = Duration::ZERO;

            while elapsed < timeout_duration {
                if cancel_flag.load(Ordering::Relaxed) {
                    // Timeout was cancelled
                    return;
                }
                std::thread::sleep(sleep_interval);
                elapsed += sleep_interval;
            }

            // Timeout completed - disable caffeinate
            if let Ok(mut wayland_guard) = wayland_handle.lock() {
                if let Some(ref mut inhibitor) = wayland_guard.as_mut() {
                    if let Ok(false) = inhibitor.toggle_inhibitor() {
                        if show_notifications {
                            log::info!("Auto-disabled caffeinate after timeout");
                        }
                    }
                }
            }
        });
    }

    fn cancel_timeout(&self) {
        self.timeout_cancel.store(true, Ordering::Relaxed);
        // Reset for next timeout
        std::thread::sleep(Duration::from_millis(100));
        self.timeout_cancel.store(false, Ordering::Relaxed);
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

    fn set_timeout(&mut self, minutes: u64) {
        self.config.behavior.auto_disable_timeout = minutes;
        if let Err(e) = self.config.save() {
            log::error!("Failed to save timeout setting: {}", e);
        } else {
            log::info!("Timeout set to {} minutes", minutes);
        }

        // If currently active, restart the timeout
        if self.is_active {
            self.cancel_timeout();
            if minutes > 0 {
                self.start_timeout();
            }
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

impl Tray for SystemTray {
    fn id(&self) -> String {
        format!("caffeinate-{}", std::process::id())
    }

    fn title(&self) -> String {
        if self.is_active {
            "Caffeinate (Active)".into()
        } else {
            "Caffeinate (Inactive)".into()
        }
    }

    fn icon_pixmap(&self) -> Vec<ksni::Icon> {
        let is_dark = self.get_is_dark_theme();
        generate_tray_icons(&self.config.icons, self.is_active, is_dark)
    }

    fn menu(&self) -> Vec<ksni::MenuItem<Self>> {
        use ksni::menu::*;

        let current_timeout = self.get_timeout();
        let timeout_label = if current_timeout == 0 {
            "Timeout: None".to_string()
        } else {
            format!("Timeout: {} min", current_timeout)
        };

        vec![
            StandardItem {
                label: if self.is_active {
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
                label: if self.is_active {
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
