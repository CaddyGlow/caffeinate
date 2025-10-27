/// System tray client that communicates with the daemon via D-Bus (async version)

use futures_util::StreamExt;
use ksni::{Tray, TrayMethods};
use std::sync::{Arc, RwLock};

use crate::client::dbus_client::DbusClient;
use crate::config::AppConfig;
use crate::error::Result;
use crate::tray::icons::{create_icon, create_icon_size};
use crate::utils::detect_dark_theme;

pub struct TrayClient {
    state: Arc<RwLock<TrayState>>,
}

struct TrayState {
    is_active: bool,
    config: AppConfig,
    dbus_client: Option<DbusClient>,
    connected: bool,
    signal_task_handle: Option<tokio::task::JoinHandle<()>>,
    tray_handle: Option<ksni::Handle<TrayClient>>,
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
            signal_task_handle: None,
            tray_handle: None,
        }));

        // Start signal listener if connected
        if connected {
            if let Some(ref client) = dbus_client {
                Self::start_signal_listener(state.clone(), client.clone()).await;
            }
        }

        Ok(Self { state })
    }

    /// Start listening to D-Bus signals from the daemon
    async fn start_signal_listener(state: Arc<RwLock<TrayState>>, client: DbusClient) {
        // Subscribe to signals using the proxy directly
        let proxy = client.proxy();

        let state_changed_stream = match proxy.receive_state_changed().await {
            Ok(stream) => stream,
            Err(e) => {
                log::error!("Failed to subscribe to state_changed signal: {}", e);
                return;
            }
        };

        let timeout_triggered_stream = match proxy.receive_timeout_triggered().await {
            Ok(stream) => stream,
            Err(e) => {
                log::error!("Failed to subscribe to timeout_triggered signal: {}", e);
                return;
            }
        };

        log::info!("Subscribed to daemon signals");

        // Clone state for the spawn closure
        let state_clone = state.clone();

        // Spawn background task to listen to signals
        let handle = tokio::spawn(async move {
            let mut state_stream = state_changed_stream;
            let mut timeout_stream = timeout_triggered_stream;

            loop {
                tokio::select! {
                    Some(signal) = state_stream.next() => {
                        // Extract the active parameter from the signal
                        match signal.args() {
                            Ok(args) => {
                                log::info!("Received state_changed signal: active={}", args.active);

                                // Update the tray state
                                if let Ok(mut s) = state_clone.write() {
                                    s.is_active = args.active;
                                    // Notify tray to refresh icon
                                    if let Some(ref handle) = s.tray_handle {
                                        let _ = handle.update(|_| {});
                                    }
                                }
                            }
                            Err(e) => {
                                log::error!("Failed to parse state_changed signal: {}", e);
                            }
                        }
                    }
                    Some(_signal) = timeout_stream.next() => {
                        log::info!("Received timeout_triggered signal");

                        // Update state to inactive
                        if let Ok(mut s) = state_clone.write() {
                            s.is_active = false;
                            if s.config.behavior.show_notifications {
                                log::info!("Auto-disable timeout triggered - Caffeinate disabled");
                            }
                            // Notify tray to refresh icon
                            if let Some(ref handle) = s.tray_handle {
                                let _ = handle.update(|_| {});
                            }
                        }
                    }
                    else => {
                        log::warn!("Signal streams ended, daemon may have disconnected");
                        break;
                    }
                }
            }

            log::info!("Signal listener task exited");
        });

        // Store the handle
        if let Ok(mut s) = state.write() {
            // Abort any existing signal listener
            if let Some(old_handle) = s.signal_task_handle.take() {
                old_handle.abort();
            }
            s.signal_task_handle = Some(handle);
        }
    }

    pub async fn run(self) -> Result<()> {
        let state_ref = self.state.clone();
        let handle = self.spawn().await.map_err(|e| {
            crate::error::CaffeinateError::Config {
                message: format!("Failed to spawn tray: {}", e),
            }
        })?;

        // Store the tray handle so we can update it when state changes
        {
            let mut state = state_ref.write().expect("Failed to acquire state lock");
            state.tray_handle = Some(handle);
        }

        // Set up signal handlers for graceful shutdown
        use tokio::signal::unix::{signal, SignalKind};
        let mut sigterm = signal(SignalKind::terminate()).map_err(|e| {
            crate::error::CaffeinateError::Config {
                message: format!("Failed to set up SIGTERM handler: {}", e),
            }
        })?;
        let mut sigint = signal(SignalKind::interrupt()).map_err(|e| {
            crate::error::CaffeinateError::Config {
                message: format!("Failed to set up SIGINT handler: {}", e),
            }
        })?;

        // Wait for shutdown signal
        tokio::select! {
            _ = sigterm.recv() => {
                log::info!("Tray client received SIGTERM");
            }
            _ = sigint.recv() => {
                log::info!("Tray client received SIGINT");
            }
        }

        log::info!("Tray client shutting down...");
        Ok(())
    }

    async fn reconnect(&self) -> bool {
        // Check if already connected without holding lock
        {
            let state = self.state.read().expect("Failed to acquire state lock");
            if state.connected {
                return true;
            }
        }

        // Try to reconnect
        match DbusClient::connect().await {
            Ok(client) => {
                log::info!("Reconnected to Caffeinate daemon");

                // Update state from daemon
                let active = client.active().await.unwrap_or(false);

                // Update state and store client
                {
                    let mut state = self.state.write().expect("Failed to acquire state lock");
                    state.is_active = active;
                    state.dbus_client = Some(client.clone());
                    state.connected = true;
                }

                // Restart signal subscriptions
                Self::start_signal_listener(self.state.clone(), client).await;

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

    fn icon_name(&self) -> String {
        let state = self.state.read().expect("Failed to acquire state lock");
        // Always use icon names now (testing with real icons)
        if state.is_active {
            state.config.icons.system_active.clone()
        } else {
            state.config.icons.system_inactive.clone()
        }
    }

    fn icon_pixmap(&self) -> Vec<ksni::Icon> {
        let state = self.state.read().expect("Failed to acquire state lock");
        if state.config.icons.use_nerd_font {
            vec![] // Use icon_name instead
        } else {
            let is_dark = Self::get_is_dark_theme(&state);
            // Provide multiple sizes - system tray will pick the best one
            vec![
                create_icon(state.is_active, is_dark),  // 128x128
                create_icon_size(state.is_active, is_dark, 64),
                create_icon_size(state.is_active, is_dark, 48),
                create_icon_size(state.is_active, is_dark, 32),
                create_icon_size(state.is_active, is_dark, 24),
                create_icon_size(state.is_active, is_dark, 16),
            ]
        }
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

                                    {
                                        let mut s = state.write().expect("Failed to acquire state lock");
                                        s.is_active = active;
                                        s.dbus_client = Some(client.clone());
                                        s.connected = true;
                                    }

                                    // Restart signal subscriptions
                                    TrayClient::start_signal_listener(state, client).await;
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
                                    // Notify tray to refresh icon
                                    if let Some(ref handle) = s.tray_handle {
                                        let _ = handle.update(|_| {});
                                    }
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
                        // Notify tray to refresh icon
                        if let Some(ref handle) = s.tray_handle {
                            let _ = handle.update(|_| {});
                        }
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
