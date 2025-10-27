/// System tray client that communicates with the daemon via D-Bus (async version)

use ksni::{Tray, TrayMethods};
use std::sync::{Arc, RwLock};

use crate::client::dbus_client::DbusClient;
use crate::config::AppConfig;
use crate::error::Result;
use crate::tray::icons::create_icon;
use crate::utils::detect_dark_theme;

pub struct TrayClient {
    state: Arc<RwLock<TrayState>>,
}

struct TrayState {
    is_active: bool,
    config: AppConfig,
    dbus_client: Option<DbusClient>,
    connected: bool,
}

impl TrayClient {
    pub async fn new(config: AppConfig) -> Result<Self> {
        // Try to connect to the daemon
        let (dbus_client, connected, is_active) = match DbusClient::connect().await {
            Ok(client) => {
                log::info!("Connected to Caffeinate daemon");
                let active = client.active().await.unwrap_or(false);
                (Some(client), true, active)
            }
            Err(e) => {
                log::warn!("Failed to connect to daemon: {}", e);
                log::warn!("Tray will show disconnected state. Start the daemon with: caffeinate daemon");
                (None, false, false)
            }
        };

        let state = Arc::new(RwLock::new(TrayState {
            is_active,
            config,
            dbus_client: dbus_client.clone(),
            connected,
        }));

        // TODO: Add D-Bus signal subscriptions to stay synchronized with daemon state changes
        // This requires handling zbus signal streams properly
        // For now, the tray will sync state when user interactions occur

        Ok(Self { state })
    }

    pub async fn run(self) -> Result<()> {
        let _handle = self.spawn().await.map_err(|e| {
            crate::error::CaffeinateError::Config {
                message: format!("Failed to spawn tray: {}", e),
            }
        })?;

        // Keep the handle alive by holding it and waiting indefinitely
        std::future::pending::<()>().await;
        Ok(())
    }

    async fn reconnect(&self) -> bool {
        let mut state = self.state.write().expect("Failed to acquire state lock");

        if state.connected {
            return true;
        }

        match DbusClient::connect().await {
            Ok(client) => {
                log::info!("Reconnected to Caffeinate daemon");

                // Update state from daemon
                if let Ok(active) = client.active().await {
                    state.is_active = active;
                }

                state.dbus_client = Some(client);
                state.connected = true;
                true
            }
            Err(_) => {
                false
            }
        }
    }

    async fn toggle_caffeine(&self) -> Result<()> {
        if !self.reconnect().await {
            log::error!("Cannot toggle: daemon not running");
            return Ok(());
        }

        // Get client without holding lock across await
        let client = {
            let state = self.state.read().expect("Failed to acquire state lock");
            if !state.connected {
                log::error!("Cannot toggle: daemon not connected");
                return Ok(());
            }
            state.dbus_client.clone()
        };

        if let Some(ref client) = client {
            match client.toggle().await {
                Ok(new_state) => {
                    let state = self.state.read().expect("Failed to acquire state lock");
                    let mut state_mut = self.state.write().expect("Failed to acquire state lock");
                    state_mut.is_active = new_state;

                    if new_state {
                        self.notify_enabled(&state);
                    } else {
                        self.notify_disabled(&state);
                    }
                }
                Err(e) => {
                    log::error!("Error toggling caffeine: {}", e);
                    let mut state = self.state.write().expect("Failed to acquire state lock");
                    state.connected = false;
                    state.dbus_client = None;
                }
            }
        }

        Ok(())
    }

    fn notify_enabled(&self, state: &TrayState) {
        if state.config.behavior.show_notifications {
            log::info!("Caffeinate enabled - preventing idle/sleep");
        }
    }

    fn notify_disabled(&self, state: &TrayState) {
        if state.config.behavior.show_notifications {
            log::info!("Caffeinate disabled - allowing idle/sleep");
        }
    }

    fn get_is_dark_theme(state: &TrayState) -> bool {
        if state.config.theme.force_dark {
            return true;
        }
        if state.config.theme.auto_detect {
            return detect_dark_theme();
        }
        false
    }

    async fn set_timeout(&self, minutes: u64) {
        if !self.reconnect().await {
            log::error!("Cannot set timeout: daemon not running");
            return;
        }

        let mut state = self.state.write().expect("Failed to acquire state lock");

        if let Some(ref client) = state.dbus_client {
            if let Err(e) = client.set_timeout(minutes).await {
                log::error!("Failed to set timeout: {}", e);
                state.connected = false;
                state.dbus_client = None;
            } else {
                state.config.behavior.auto_disable_timeout = minutes;
                log::info!("Timeout set to {} minutes", minutes);
            }
        }
    }

    fn set_timeout_sync(&self, minutes: u64) {
        let state = self.state.clone();
        tokio::spawn(async move {
            // Check connection and get client (drop lock before await)
            let client = {
                let s = state.read().expect("Failed to acquire state lock");
                if !s.connected {
                    log::error!("Cannot set timeout: daemon not running");
                    return;
                }
                s.dbus_client.clone()
            };

            // Now we can await without holding the lock
            if let Some(ref client) = client {
                if let Err(e) = client.set_timeout(minutes).await {
                    log::error!("Failed to set timeout: {}", e);
                    let mut s = state.write().expect("Failed to acquire state lock");
                    s.connected = false;
                    s.dbus_client = None;
                } else {
                    let mut s = state.write().expect("Failed to acquire state lock");
                    s.config.behavior.auto_disable_timeout = minutes;
                    log::info!("Timeout set to {} minutes", minutes);
                }
            }
        });
    }

    async fn get_timeout(&self) -> u64 {
        let state = self.state.read().expect("Failed to acquire state lock");

        if !state.connected {
            return state.config.behavior.auto_disable_timeout;
        }

        if let Some(ref client) = state.dbus_client {
            client.timeout().await.unwrap_or(state.config.behavior.auto_disable_timeout)
        } else {
            state.config.behavior.auto_disable_timeout
        }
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
                    let input = String::from_utf8_lossy(&output.stdout)
                        .trim()
                        .to_string();
                    if let Ok(minutes) = input.parse::<u64>() {
                        return Some(minutes);
                    }
                }
            }
        }

        log::warn!("No dialog tool available (zenity/kdialog). Use CLI instead: caffeinate cli set-timeout <minutes>");
        None
    }
}

impl Tray for TrayClient {
    fn id(&self) -> String {
        format!("caffeinate-tray-{}", std::process::id())
    }

    fn title(&self) -> String {
        // Note: This is a blocking method, so we can't use async here
        // This is a limitation of ksni - we return a simple status
        "Caffeinate".into()
    }

    fn icon_pixmap(&self) -> Vec<ksni::Icon> {
        // Note: This is a blocking method, so we return a default icon
        // The actual state updates happen in menu()
        vec![create_icon(false, false)]
    }

    fn menu(&self) -> Vec<ksni::MenuItem<Self>> {
        use ksni::menu::*;

        let state = self.state.read().expect("Failed to acquire state lock");

        if !state.connected {
            return vec![
                StandardItem {
                    label: "Status: Disconnected from daemon".into(),
                    enabled: false,
                    ..Default::default()
                }
                .into(),
                StandardItem {
                    label: "Start daemon: caffeinate daemon".into(),
                    enabled: false,
                    ..Default::default()
                }
                .into(),
                MenuItem::Separator,
                StandardItem {
                    label: "Retry Connection".into(),
                    activate: Box::new(|this: &mut Self| {
                        let state = this.state.clone();
                        tokio::spawn(async move {
                            // Check if already connected (drop lock before await)
                            let already_connected = {
                                let s = state.read().expect("Failed to acquire state lock");
                                s.connected
                            };

                            if already_connected {
                                return;
                            }

                            match DbusClient::connect().await {
                                Ok(client) => {
                                    log::info!("Reconnected to Caffeinate daemon");
                                    let active = client.active().await.unwrap_or(false);

                                    let mut s = state.write().expect("Failed to acquire state lock");
                                    s.is_active = active;
                                    s.dbus_client = Some(client);
                                    s.connected = true;
                                }
                                Err(_) => {}
                            }
                        });
                    }),
                    ..Default::default()
                }
                .into(),
                MenuItem::Separator,
                StandardItem {
                    label: "Quit".into(),
                    activate: Box::new(|_this: &mut Self| {
                        log::info!("Quitting Caffeinate tray...");
                        std::process::exit(0);
                    }),
                    ..Default::default()
                }
                .into(),
            ];
        }

        // Get timeout for menu
        let current_timeout = state.config.behavior.auto_disable_timeout;

        let timeout_label = if current_timeout == 0 {
            "Timeout: None".to_string()
        } else {
            format!("Timeout: {} min", current_timeout)
        };

        vec![
            StandardItem {
                label: if state.is_active {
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
                label: if state.is_active {
                    "Disable Caffeinate".into()
                } else {
                    "Enable Caffeinate".into()
                },
                activate: Box::new(|this: &mut Self| {
                    let state = this.state.clone();
                    tokio::spawn(async move {
                        // Get client without holding lock across await
                        let client = {
                            let s = state.read().expect("Failed to acquire state lock");
                            if !s.connected {
                                return;
                            }
                            s.dbus_client.clone()
                        };

                        if let Some(ref client) = client {
                            match client.toggle().await {
                                Ok(new_state) => {
                                    let mut s = state.write().expect("Failed to acquire state lock");
                                    s.is_active = new_state;
                                    drop(s);
                                    if new_state {
                                        log::info!("Caffeinate enabled - preventing idle/sleep");
                                    } else {
                                        log::info!("Caffeinate disabled - allowing idle/sleep");
                                    }
                                }
                                Err(e) => {
                                    log::error!("Error toggling caffeine: {}", e);
                                    let mut s = state.write().expect("Failed to acquire state lock");
                                    s.connected = false;
                                    s.dbus_client = None;
                                }
                            }
                        }
                    });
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
                            Self::set_timeout_sync(this, 0);
                        }),
                        ..Default::default()
                    }
                    .into(),
                    CheckmarkItem {
                        label: "15 minutes".into(),
                        checked: current_timeout == 15,
                        activate: Box::new(|this: &mut Self| {
                            Self::set_timeout_sync(this, 15);
                        }),
                        ..Default::default()
                    }
                    .into(),
                    CheckmarkItem {
                        label: "30 minutes".into(),
                        checked: current_timeout == 30,
                        activate: Box::new(|this: &mut Self| {
                            Self::set_timeout_sync(this, 30);
                        }),
                        ..Default::default()
                    }
                    .into(),
                    CheckmarkItem {
                        label: "1 hour".into(),
                        checked: current_timeout == 60,
                        activate: Box::new(|this: &mut Self| {
                            Self::set_timeout_sync(this, 60);
                        }),
                        ..Default::default()
                    }
                    .into(),
                    CheckmarkItem {
                        label: "2 hours".into(),
                        checked: current_timeout == 120,
                        activate: Box::new(|this: &mut Self| {
                            Self::set_timeout_sync(this, 120);
                        }),
                        ..Default::default()
                    }
                    .into(),
                    CheckmarkItem {
                        label: "4 hours".into(),
                        checked: current_timeout == 240,
                        activate: Box::new(|this: &mut Self| {
                            Self::set_timeout_sync(this, 240);
                        }),
                        ..Default::default()
                    }
                    .into(),
                    MenuItem::Separator,
                    StandardItem {
                        label: "Custom...".into(),
                        activate: Box::new(|this: &mut Self| {
                            if let Some(minutes) = Self::prompt_custom_timeout() {
                                Self::set_timeout_sync(this, minutes);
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
                    log::info!("Quitting Caffeinate tray...");
                    std::process::exit(0);
                }),
                ..Default::default()
            }
            .into(),
        ]
    }

    fn activate(&mut self, _x: i32, _y: i32) {
        // Spawn async task to toggle (same as menu callback)
        let state = self.state.clone();
        tokio::spawn(async move {
            // Get client without holding lock across await
            let client = {
                let s = state.read().expect("Failed to acquire state lock");
                if !s.connected {
                    log::warn!("Cannot toggle: daemon not connected");
                    return;
                }
                s.dbus_client.clone()
            };

            if let Some(ref client) = client {
                match client.toggle().await {
                    Ok(new_state) => {
                        let mut s = state.write().expect("Failed to acquire state lock");
                        s.is_active = new_state;
                        drop(s);
                        if new_state {
                            log::info!("Caffeinate enabled - preventing idle/sleep");
                        } else {
                            log::info!("Caffeinate disabled - allowing idle/sleep");
                        }
                    }
                    Err(e) => {
                        log::error!("Error toggling caffeine: {}", e);
                        let mut s = state.write().expect("Failed to acquire state lock");
                        s.connected = false;
                        s.dbus_client = None;
                    }
                }
            }
        });
    }
}
