use ksni::{Tray, TrayMethods};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use std::thread::JoinHandle;

use crate::config::AppConfig;
use crate::error::Result;
use crate::tray::icons::create_icon;
use crate::utils::detect_dark_theme;
use crate::wayland::WaylandInhibitor;

pub struct SystemTray {
    is_active: bool,
    config: AppConfig,
    wayland_handle: Arc<Mutex<Option<WaylandInhibitor>>>,
    timeout_handle: Arc<Mutex<Option<JoinHandle<()>>>>,
}

impl SystemTray {
    pub fn new(config: AppConfig) -> Result<Self> {
        let wayland_inhibitor = WaylandInhibitor::new()?;

        Ok(Self {
            is_active: false,
            config,
            wayland_handle: Arc::new(Mutex::new(Some(wayland_inhibitor))),
            timeout_handle: Arc::new(Mutex::new(None)),
        })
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

        let handle = std::thread::spawn(move || {
            std::thread::sleep(timeout_duration);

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

        if let Ok(mut timeout_guard) = self.timeout_handle.lock() {
            *timeout_guard = Some(handle);
        }
    }

    fn cancel_timeout(&self) {
        if let Ok(mut timeout_guard) = self.timeout_handle.lock() {
            if let Some(_handle) = timeout_guard.take() {
                // Note: std::thread::JoinHandle doesn't have abort()
                // The thread will complete naturally
            }
        }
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

    fn icon_name(&self) -> String {
        if self.is_active {
            "caffeine-on".into()
        } else {
            "caffeine-off".into()
        }
    }

    fn activate(&mut self, _x: i32, _y: i32) {
        if let Err(e) = self.toggle_caffeine() {
            log::error!("Error toggling caffeine: {}", e);
        }
    }
}
