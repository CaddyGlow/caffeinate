use ksni::blocking::TrayMethods;
use std::sync::{Arc, Mutex};
use crate::wayland::WaylandInhibitor;
use crate::config::AppConfig;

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

    pub fn spawn_tray(self) -> Result<(), ksni::Error> {
        self.spawn()?;
        
        // Keep the thread alive
        loop {
            std::thread::park();
        }
    }

    fn toggle_caffeine(&self) -> crate::error::Result<()> {
        let mut wayland_guard = self.wayland_handle
            .lock()
            .map_err(|_| crate::error::CaffeinateError::Config {
                message: "Failed to acquire wayland mutex".into(),
            })?;

        if let Some(ref mut inhibitor) = wayland_guard.as_mut() {
            let new_state = inhibitor.toggle_inhibitor()?;
            if let Ok(mut active) = self.is_active.lock() {
                *active = new_state;
            }
            log::info!("Caffeinate is now {}", if new_state { "ACTIVE" } else { "INACTIVE" });
        }
        Ok(())
    }
}

impl ksni::Tray for MinimalTray {
    fn id(&self) -> String {
        format!("caffeinate-{}", std::process::id())
    }

    fn icon_name(&self) -> String {
        let is_active = self.is_active.lock().map(|guard| *guard).unwrap_or(false);
        if is_active {
            "caffeine-on".to_string()
        } else {
            "caffeine-off".to_string()
        }
    }

    fn title(&self) -> String {
        let is_active = self.is_active.lock().map(|guard| *guard).unwrap_or(false);
        if is_active {
            "Caffeinate (Active)".to_string()
        } else {
            "Caffeinate (Inactive)".to_string()
        }
    }

    fn activate(&mut self, _x: i32, _y: i32) {
        if let Err(e) = self.toggle_caffeine() {
            log::error!("Error toggling caffeine: {}", e);
        }
    }

    fn menu(&self) -> Vec<ksni::MenuItem<Self>> {
        use ksni::menu::*;
        
        let is_active = self.is_active.lock().map(|guard| *guard).unwrap_or(false);
        let toggle_text = if is_active { "Disable" } else { "Enable" };
        let status_text = if is_active { "Status: Active" } else { "Status: Inactive" };
        
        vec![
            StandardItem {
                label: status_text.to_string(),
                enabled: false,
                ..Default::default()
            }.into(),
            MenuItem::Separator,
            StandardItem {
                label: toggle_text.to_string(),
                activate: Box::new(|this: &mut Self| {
                    if let Err(e) = this.toggle_caffeine() {
                        log::error!("Error toggling caffeine: {}", e);
                    }
                }),
                ..Default::default()
            }.into(),
            MenuItem::Separator,
            StandardItem {
                label: "Quit".to_string(),
                activate: Box::new(|_| std::process::exit(0)),
                ..Default::default()
            }.into(),
        ]
    }
}