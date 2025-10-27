/// System tray client that communicates with the daemon via D-Bus (async version)
use futures_util::StreamExt;
use ksni::{Tray, TrayMethods};
use std::sync::{Arc, RwLock};

use crate::client::dbus_client::DbusClient;
use crate::config::AppConfig;
use crate::error::Result;
use crate::tray::icons::generate_tray_icons;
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
    tray_handle: Option<Arc<ksni::Handle<TrayClient>>>,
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
                log::warn!(
                    "Tray will show disconnected state. Start the daemon with: caffeinate daemon"
                );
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

                                let handle = match state_clone.write() {
                                    Ok(mut s) => {
                                        s.is_active = args.active;
                                        s.tray_handle.clone()
                                    }
                                    Err(_) => None,
                                };

                                if let Some(handle) = handle {
                                    log::info!("Calling handle.update() to refresh tray icon");
                                    TrayClient::refresh_tray_icon(handle).await;
                                } else {
                                    log::warn!("tray_handle is None, cannot update tray icon");
                                }
                            }
                            Err(e) => {
                                log::error!("Failed to parse state_changed signal: {}", e);
                            }
                        }
                    }
                    Some(_signal) = timeout_stream.next() => {
                        log::info!("Received timeout_triggered signal");

                        let handle = match state_clone.write() {
                            Ok(mut s) => {
                                s.is_active = false;
                                if s.config.behavior.show_notifications {
                                    log::info!(
                                        "Auto-disable timeout triggered - Caffeinate disabled"
                                    );
                                }
                                s.tray_handle.clone()
                            }
                            Err(_) => None,
                        };

                        if let Some(handle) = handle {
                            TrayClient::refresh_tray_icon(handle).await;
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

    async fn refresh_tray_icon(handle: Arc<ksni::Handle<TrayClient>>) {
        let _ = handle
            .update(|tray| {
                let _ = tray.icon_name();
            })
            .await;
    }

    pub async fn run(self) -> Result<()> {
        let state_ref = self.state.clone();
        let handle = self
            .spawn()
            .await
            .map_err(|e| crate::error::CaffeinateError::Config {
                message: format!("Failed to spawn tray: {}", e),
            })?;

        // Store the tray handle so we can update it when state changes
        {
            let mut state = state_ref.write().expect("Failed to acquire state lock");
            state.tray_handle = Some(Arc::new(handle.clone()));
        }

        // Set up signal handlers for graceful shutdown
        use tokio::signal::unix::{SignalKind, signal};
        let mut sigterm =
            signal(SignalKind::terminate()).map_err(|e| crate::error::CaffeinateError::Config {
                message: format!("Failed to set up SIGTERM handler: {}", e),
            })?;
        let mut sigint =
            signal(SignalKind::interrupt()).map_err(|e| crate::error::CaffeinateError::Config {
                message: format!("Failed to set up SIGINT handler: {}", e),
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

        // Abort the signal listener task if it's running
        {
            let mut state = state_ref.write().expect("Failed to acquire state lock");
            if let Some(task_handle) = state.signal_task_handle.take() {
                task_handle.abort();
                log::info!("Signal listener task aborted");
            }
        }

        // Shutdown the ksni tray service
        handle.shutdown().await;
        log::info!("Tray service stopped");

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
            Err(_) => false,
        }
    }

    async fn toggle_caffeine(&self) -> Result<()> {
        if !self.reconnect().await {
            log::error!("Cannot toggle: daemon not running");
            return Ok(());
        }

        let (client_opt, previous_state, handle_opt) = {
            let mut state = self.state.write().expect("Failed to acquire state lock");
            if !state.connected {
                log::error!("Cannot toggle: daemon not connected");
                return Ok(());
            }
            let client = state.dbus_client.clone();
            let previous_state = state.is_active;
            state.is_active = !previous_state;
            let handle = state.tray_handle.clone();
            (client, previous_state, handle)
        };

        if let Some(handle) = handle_opt {
            TrayClient::refresh_tray_icon(handle).await;
        }

        let client = match client_opt {
            Some(client) => client,
            None => {
                log::error!("Cannot toggle: missing D-Bus client instance");
                let handle = {
                    let mut state = self.state.write().expect("Failed to acquire state lock");
                    state.is_active = previous_state;
                    state.tray_handle.clone()
                };

                if let Some(handle) = handle {
                    TrayClient::refresh_tray_icon(handle).await;
                }

                return Ok(());
            }
        };

        match client.toggle().await {
            Ok(new_state) => {
                let (handle, show_notifications) = {
                    let mut state = self.state.write().expect("Failed to acquire state lock");
                    state.is_active = new_state;
                    state.dbus_client = Some(client.clone());
                    let handle = state.tray_handle.clone();
                    let show_notifications = state.config.behavior.show_notifications;
                    (handle, show_notifications)
                };

                if let Some(handle) = handle {
                    TrayClient::refresh_tray_icon(handle).await;
                }

                if new_state {
                    self.notify_enabled(show_notifications);
                } else {
                    self.notify_disabled(show_notifications);
                }
            }
            Err(e) => {
                log::error!("Error toggling caffeine: {}", e);
                let handle = {
                    let mut state = self.state.write().expect("Failed to acquire state lock");
                    state.connected = false;
                    state.dbus_client = None;
                    state.is_active = previous_state;
                    state.tray_handle.clone()
                };

                if let Some(handle) = handle {
                    TrayClient::refresh_tray_icon(handle).await;
                }
            }
        }

        Ok(())
    }

    fn notify_enabled(&self, show_notifications: bool) {
        if show_notifications {
            log::info!("Caffeinate enabled - preventing idle/sleep");
        }
    }

    fn notify_disabled(&self, show_notifications: bool) {
        if show_notifications {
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
            client
                .timeout()
                .await
                .unwrap_or(state.config.behavior.auto_disable_timeout)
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
                    let input = String::from_utf8_lossy(&output.stdout).trim().to_string();
                    if let Ok(minutes) = input.parse::<u64>() {
                        return Some(minutes);
                    }
                }
            }
        }

        log::warn!(
            "No dialog tool available (zenity/kdialog). Use CLI instead: caffeinate cli set-timeout <minutes>"
        );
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
        let icon = if state.config.icons.use_nerd_font {
            if state.is_active {
                state.config.icons.active.clone()
            } else {
                state.config.icons.inactive.clone()
            }
        } else if state.is_active {
            state.config.icons.system_active.clone()
        } else {
            state.config.icons.system_inactive.clone()
        };
        log::debug!(
            "icon_name() called: is_active={}, nerd_font={}, icon={}",
            state.is_active,
            state.config.icons.use_nerd_font,
            icon
        );
        icon
    }

    fn icon_pixmap(&self) -> Vec<ksni::Icon> {
        let state = self.state.read().expect("Failed to acquire state lock");
        let is_dark = Self::get_is_dark_theme(&state);
        generate_tray_icons(&state.config.icons, state.is_active, is_dark)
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
                                        let mut s =
                                            state.write().expect("Failed to acquire state lock");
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
                        let (client, previous_state, handle) = {
                            let mut s = state.write().expect("Failed to acquire state lock");
                            if !s.connected {
                                return;
                            }
                            let client = s.dbus_client.clone();
                            let previous_state = s.is_active;
                            s.is_active = !previous_state;
                            let handle = s.tray_handle.clone();
                            (client, previous_state, handle)
                        };

                        if let Some(handle) = handle {
                            TrayClient::refresh_tray_icon(handle).await;
                        }

                        let client = match client {
                            Some(client) => client,
                            None => {
                                log::error!("Cannot toggle from menu: missing D-Bus client");
                                let handle = {
                                    let mut s =
                                        state.write().expect("Failed to acquire state lock");
                                    s.is_active = previous_state;
                                    s.tray_handle.clone()
                                };

                                if let Some(handle) = handle {
                                    TrayClient::refresh_tray_icon(handle).await;
                                }

                                return;
                            }
                        };

                        match client.toggle().await {
                            Ok(new_state) => {
                                log::info!("Menu toggle succeeded, new_state={}", new_state);
                                let (handle, show_notifications) = {
                                    let mut s =
                                        state.write().expect("Failed to acquire state lock");
                                    s.is_active = new_state;
                                    s.dbus_client = Some(client.clone());
                                    let handle = s.tray_handle.clone();
                                    let show_notifications = s.config.behavior.show_notifications;
                                    (handle, show_notifications)
                                };

                                if let Some(handle) = handle {
                                    TrayClient::refresh_tray_icon(handle).await;
                                } else {
                                    log::warn!("tray_handle is None after menu toggle");
                                }

                                if new_state {
                                    if show_notifications {
                                        log::info!("Caffeinate enabled - preventing idle/sleep");
                                    }
                                } else if show_notifications {
                                    log::info!("Caffeinate disabled - allowing idle/sleep");
                                }
                            }
                            Err(e) => {
                                log::error!("Error toggling caffeine: {}", e);
                                let handle = {
                                    let mut s =
                                        state.write().expect("Failed to acquire state lock");
                                    s.connected = false;
                                    s.dbus_client = None;
                                    s.is_active = previous_state;
                                    s.tray_handle.clone()
                                };

                                if let Some(handle) = handle {
                                    TrayClient::refresh_tray_icon(handle).await;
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
            let (client, previous_state, handle) = {
                let mut s = state.write().expect("Failed to acquire state lock");
                if !s.connected {
                    log::warn!("Cannot toggle: daemon not connected");
                    return;
                }
                let client = s.dbus_client.clone();
                let previous_state = s.is_active;
                s.is_active = !previous_state;
                let handle = s.tray_handle.clone();
                (client, previous_state, handle)
            };

            if let Some(handle) = handle {
                TrayClient::refresh_tray_icon(handle).await;
            }

            if let Some(client) = client {
                match client.toggle().await {
                    Ok(new_state) => {
                        let (handle, show_notifications) = {
                            let mut s = state.write().expect("Failed to acquire state lock");
                            s.is_active = new_state;
                            s.dbus_client = Some(client.clone());
                            let handle = s.tray_handle.clone();
                            let show_notifications = s.config.behavior.show_notifications;
                            (handle, show_notifications)
                        };

                        if let Some(handle) = handle {
                            TrayClient::refresh_tray_icon(handle).await;
                        }

                        if new_state {
                            if show_notifications {
                                log::info!("Caffeinate enabled - preventing idle/sleep");
                            }
                        } else if show_notifications {
                            log::info!("Caffeinate disabled - allowing idle/sleep");
                        }
                    }
                    Err(e) => {
                        log::error!("Error toggling caffeine: {}", e);
                        let handle = {
                            let mut s = state.write().expect("Failed to acquire state lock");
                            s.connected = false;
                            s.dbus_client = None;
                            s.is_active = previous_state;
                            s.tray_handle.clone()
                        };

                        if let Some(handle) = handle {
                            TrayClient::refresh_tray_icon(handle).await;
                        }
                    }
                }
            }
        });
    }
}
