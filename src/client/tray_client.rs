/// System tray client that communicates with the daemon via D-Bus (async version)
use futures_util::StreamExt;
use ksni::{Tray, TrayMethods};
use parking_lot::RwLock;
use std::sync::Arc;
use tokio::sync::Mutex;

use crate::client::dbus_client::DbusClient;
use crate::config::AppConfig;
use crate::error::{CaffeinateError, Result};
use crate::tray::icon_cache::IconCache;
use crate::tray::icons::{generate_tray_icons, generate_tray_icons_cached};
use crate::tray::menu::{PRESET_TIMEOUTS, preset_label, timeout_summary};
use crate::utils::detect_dark_theme;

#[derive(Clone)]
struct UiState {
    is_active: bool,
    config: AppConfig,
    connected: bool,
    cached_icons: Vec<ksni::Icon>,
}

impl UiState {
    fn is_dark_theme(&self) -> bool {
        if self.config.icons.embedded.force_dark {
            return true;
        }
        if self.config.icons.embedded.auto_detect {
            return detect_dark_theme();
        }
        false
    }
}

#[derive(Default)]
struct TrayInner {
    dbus_client: Option<DbusClient>,
    signal_task_handle: Option<tokio::task::JoinHandle<()>>,
    tray_handle: Option<Arc<ksni::Handle<TrayClient>>>,
}

#[derive(Clone)]
pub struct TrayClient {
    ui_state: Arc<RwLock<UiState>>,
    inner: Arc<Mutex<TrayInner>>,
    icon_cache: Arc<IconCache>,
}

impl TrayClient {
    pub async fn new(mut config: AppConfig) -> Result<Self> {
        let mut dbus_client = None;
        let mut connected = false;
        let mut is_active = false;

        match DbusClient::connect().await {
            Ok(client) => {
                log::info!("Connected to Caffeinate daemon");
                is_active = client.active().await.unwrap_or(false);
                if let Ok(timeout) = client.timeout().await {
                    config.behavior.auto_disable_timeout = timeout;
                }
                connected = true;
                dbus_client = Some(client);
            }
            Err(e) => {
                log::warn!("Failed to connect to daemon: {}", e);
                log::warn!(
                    "Tray will show disconnected state. Start the daemon with: caffeinate daemon"
                );
            }
        }

        let icon_cache = Arc::new(IconCache::new());

        // Pre-generate initial icons
        let is_dark = if config.icons.embedded.force_dark {
            true
        } else if config.icons.embedded.auto_detect {
            detect_dark_theme()
        } else {
            false
        };

        let cached_icons = generate_tray_icons_cached(&config.icons, &icon_cache, is_active, is_dark)
            .await
            .unwrap_or_else(|e| {
                log::warn!("Failed to generate icons: {}; using fallback", e);
                generate_tray_icons(&config.icons, is_active, is_dark)
            });

        let ui_state = Arc::new(RwLock::new(UiState {
            is_active,
            config,
            connected,
            cached_icons,
        }));

        let inner = Arc::new(Mutex::new(TrayInner {
            dbus_client: dbus_client.clone(),
            ..TrayInner::default()
        }));

        if let Some(client) = dbus_client {
            Self::start_signal_listener(ui_state.clone(), inner.clone(), client, icon_cache.clone()).await;
        }

        let tray = Self {
            ui_state,
            inner,
            icon_cache,
        };

        // Start config watcher
        tray.start_config_watcher();

        Ok(tray)
    }

    fn start_config_watcher(&self) {
        let ui_state = self.ui_state.clone();
        let inner = self.inner.clone();
        let icon_cache = self.icon_cache.clone();

        match crate::config::spawn_config_watcher() {
            Ok(mut config_rx) => {
                log::info!("Config file watcher started");
                tokio::spawn(async move {
                    while let Some(new_config) = config_rx.recv().await {
                        log::info!("Config file changed, reloading tray configuration");

                        // Regenerate icons with new config
                        let (is_active, is_dark) = {
                            let ui = ui_state.read();
                            (ui.is_active, ui.is_dark_theme())
                        };

                        let icons = generate_tray_icons_cached(&new_config.icons, &icon_cache, is_active, is_dark)
                            .await
                            .unwrap_or_else(|e| {
                                log::warn!("Failed to generate icons: {}; using fallback", e);
                                generate_tray_icons(&new_config.icons, is_active, is_dark)
                            });

                        {
                            let mut ui = ui_state.write();
                            ui.config = new_config;
                            ui.cached_icons = icons;
                        }

                        // Refresh tray icon and menu
                        if let Some(handle) = Self::current_tray_handle(inner.clone()).await {
                            Self::refresh_tray_icon(handle).await;
                        }
                    }
                });
            }
            Err(e) => {
                log::warn!("Failed to start config watcher: {}", e);
                log::warn!("Config changes will not be automatically reloaded");
            }
        }
    }

    async fn start_signal_listener(
        ui_state: Arc<RwLock<UiState>>,
        inner: Arc<Mutex<TrayInner>>,
        client: DbusClient,
        icon_cache: Arc<IconCache>,
    ) {
        let proxy = client.proxy();

        let state_changed_stream = match proxy.receive_state_changed().await {
            Ok(stream) => stream,
            Err(e) => {
                log::error!("Failed to subscribe to state_changed signal: {}", e);
                let mut guard = inner.lock().await;
                guard.dbus_client = None;
                return;
            }
        };

        let timeout_triggered_stream = match proxy.receive_timeout_triggered().await {
            Ok(stream) => stream,
            Err(e) => {
                log::error!("Failed to subscribe to timeout_triggered signal: {}", e);
                let mut guard = inner.lock().await;
                guard.dbus_client = None;
                return;
            }
        };

        let ui_for_task = ui_state.clone();
        let inner_for_task = inner.clone();

        let handle = tokio::spawn(async move {
            let mut state_stream = state_changed_stream;
            let mut timeout_stream = timeout_triggered_stream;

            loop {
                tokio::select! {
                    Some(signal) = state_stream.next() => {
                        match signal.args() {
                            Ok(args) => {
                                // Regenerate icons for new state
                                let (config, is_dark) = {
                                    let ui = ui_for_task.read();
                                    (ui.config.clone(), ui.is_dark_theme())
                                };

                                let icons = generate_tray_icons_cached(&config.icons, &icon_cache, args.active, is_dark)
                                    .await
                                    .unwrap_or_else(|e| {
                                        log::warn!("Failed to generate icons: {}; using fallback", e);
                                        generate_tray_icons(&config.icons, args.active, is_dark)
                                    });

                                {
                                    let mut ui = ui_for_task.write();
                                    ui.is_active = args.active;
                                    ui.connected = true;
                                    ui.cached_icons = icons;
                                }

                                if let Some(handle) = TrayClient::current_tray_handle(inner_for_task.clone()).await {
                                    TrayClient::refresh_tray_icon(handle).await;
                                }
                            }
                            Err(e) => {
                                log::error!("Failed to parse state_changed signal: {}", e);
                            }
                        }
                    }
                    Some(_signal) = timeout_stream.next() => {
                        log::info!("Received timeout_triggered signal");

                        {
                            let mut ui = ui_for_task.write();
                            ui.is_active = false;
                        }

                        if let Some(handle) = TrayClient::current_tray_handle(inner_for_task.clone()).await {
                            TrayClient::refresh_tray_icon(handle).await;
                        }
                    }
                    else => {
                        log::warn!("Signal streams ended, daemon may have disconnected");
                        break;
                    }
                }
            }

            {
                let mut ui = ui_for_task.write();
                ui.connected = false;
            }

            if let Some(handle) = TrayClient::current_tray_handle(inner_for_task.clone()).await {
                TrayClient::refresh_tray_icon(handle).await;
            }
        });

        let mut guard = inner.lock().await;
        if let Some(old) = guard.signal_task_handle.take() {
            old.abort();
        }
        guard.signal_task_handle = Some(handle);
        guard.dbus_client = Some(client);
    }

    async fn current_tray_handle(
        inner: Arc<Mutex<TrayInner>>,
    ) -> Option<Arc<ksni::Handle<TrayClient>>> {
        let guard = inner.lock().await;
        guard.tray_handle.clone()
    }

    async fn refresh_tray_icon(handle: Arc<ksni::Handle<TrayClient>>) {
        let _ = handle
            .update(|tray| {
                let _ = tray.icon_name();
            })
            .await;
    }

    fn snapshot(&self) -> UiState {
        self.ui_state.read().clone()
    }

    fn update_ui<F>(&self, f: F)
    where
        F: FnOnce(&mut UiState),
    {
        let mut ui = self.ui_state.write();
        f(&mut ui);
    }

    async fn ensure_connection(&self) -> bool {
        let has_client = {
            let guard = self.inner.lock().await;
            guard.dbus_client.is_some()
        };

        if has_client {
            return true;
        }

        match DbusClient::connect().await {
            Ok(client) => {
                log::info!("Reconnected to Caffeinate daemon");
                let active = client.active().await.unwrap_or(false);
                if let Ok(timeout) = client.timeout().await {
                    self.update_ui(|ui| ui.config.behavior.auto_disable_timeout = timeout);
                }
                self.update_ui(|ui| {
                    ui.is_active = active;
                    ui.connected = true;
                });

                TrayClient::start_signal_listener(
                    self.ui_state.clone(),
                    self.inner.clone(),
                    client.clone(),
                    self.icon_cache.clone(),
                )
                .await;

                let mut guard = self.inner.lock().await;
                guard.dbus_client = Some(client);
                true
            }
            Err(e) => {
                log::error!("Cannot connect to daemon: {}", e);
                self.update_ui(|ui| ui.connected = false);
                false
            }
        }
    }

    async fn tray_handle(&self) -> Option<Arc<ksni::Handle<TrayClient>>> {
        let guard = self.inner.lock().await;
        guard.tray_handle.clone()
    }

    fn show_notifications(&self) -> bool {
        self.ui_state.read().config.behavior.show_notifications
    }

    fn notify_state(&self, active: bool) {
        if !self.show_notifications() {
            return;
        }

        if active {
            log::info!("Caffeinate enabled - preventing idle/sleep");
        } else {
            log::info!("Caffeinate disabled - allowing idle/sleep");
        }
    }

    pub async fn run(self) -> Result<()> {
        let handle = self
            .clone()
            .spawn()
            .await
            .map_err(|e| CaffeinateError::Config {
                message: format!("Failed to spawn tray: {}", e),
            })?;

        let handle = Arc::new(handle);
        {
            let mut guard = self.inner.lock().await;
            guard.tray_handle = Some(handle.clone());
        }

        // Set up signal handlers for graceful shutdown
        use tokio::signal::unix::{SignalKind, signal};
        let mut sigterm = signal(SignalKind::terminate()).map_err(|e| CaffeinateError::Config {
            message: format!("Failed to set up SIGTERM handler: {}", e),
        })?;
        let mut sigint = signal(SignalKind::interrupt()).map_err(|e| CaffeinateError::Config {
            message: format!("Failed to set up SIGINT handler: {}", e),
        })?;

        tokio::select! {
            _ = sigterm.recv() => {
                log::info!("Tray client received SIGTERM");
            }
            _ = sigint.recv() => {
                log::info!("Tray client received SIGINT");
            }
        }

        log::info!("Tray client shutting down...");

        {
            let mut guard = self.inner.lock().await;
            if let Some(task) = guard.signal_task_handle.take() {
                task.abort();
                log::info!("Signal listener task aborted");
            }
            guard.tray_handle = None;
            guard.dbus_client = None;
        }

        handle.shutdown().await;
        log::info!("Tray service stopped");

        Ok(())
    }

    fn spawn_toggle_task(&self) {
        let client = self.clone();
        tokio::spawn(async move {
            if let Err(e) = client.toggle_remote().await {
                log::error!("Toggle failed: {}", e);
            }
        });
    }

    async fn toggle_remote(&self) -> Result<()> {
        if !self.ensure_connection().await {
            log::warn!("Cannot toggle: daemon not connected");
            return Ok(());
        }

        let client = {
            let guard = self.inner.lock().await;
            guard.dbus_client.clone()
        };

        let Some(client) = client else {
            log::error!("Cannot toggle: missing D-Bus client instance");
            self.update_ui(|ui| ui.connected = false);
            if let Some(handle) = self.tray_handle().await {
                TrayClient::refresh_tray_icon(handle).await;
            }
            return Ok(());
        };

        let previous_state = {
            let mut ui = self.ui_state.write();
            let previous = ui.is_active;
            ui.is_active = !ui.is_active;
            previous
        };

        if let Some(handle) = self.tray_handle().await {
            TrayClient::refresh_tray_icon(handle).await;
        }

        match client.toggle().await {
            Ok(new_state) => {
                self.update_ui(|ui| {
                    ui.is_active = new_state;
                    ui.connected = true;
                });

                if let Some(handle) = self.tray_handle().await {
                    TrayClient::refresh_tray_icon(handle).await;
                }

                self.notify_state(new_state);
            }
            Err(e) => {
                log::error!("Error toggling caffeine: {}", e);

                self.update_ui(|ui| {
                    ui.is_active = previous_state;
                    ui.connected = false;
                });

                {
                    let mut guard = self.inner.lock().await;
                    guard.dbus_client = None;
                    if let Some(task) = guard.signal_task_handle.take() {
                        task.abort();
                    }
                }

                if let Some(handle) = self.tray_handle().await {
                    TrayClient::refresh_tray_icon(handle).await;
                }
            }
        }

        Ok(())
    }

    fn spawn_set_timeout(&self, minutes: u64) {
        let client = self.clone();
        tokio::spawn(async move {
            client.set_timeout_remote(minutes).await;
        });
    }

    async fn set_timeout_remote(&self, minutes: u64) {
        if !self.ensure_connection().await {
            log::warn!("Cannot set timeout: daemon not connected");
            return;
        }

        let client = {
            let guard = self.inner.lock().await;
            guard.dbus_client.clone()
        };

        let Some(client) = client else {
            log::error!("Cannot set timeout: missing D-Bus client instance");
            self.update_ui(|ui| ui.connected = false);
            return;
        };

        if let Err(e) = client.set_timeout(minutes).await {
            log::error!("Failed to set timeout: {}", e);
            self.update_ui(|ui| ui.connected = false);

            let mut guard = self.inner.lock().await;
            guard.dbus_client = None;
            if let Some(task) = guard.signal_task_handle.take() {
                task.abort();
            }
            return;
        }

        self.update_ui(|ui| ui.config.behavior.auto_disable_timeout = minutes);
        log::info!("Timeout set to {} minutes", minutes);

        if minutes == 0 {
            log::info!("Auto-disable timeout removed");
        }
    }

    fn spawn_custom_timeout_dialog(&self) {
        let client = self.clone();
        tokio::spawn(async move {
            if let Some(minutes) = Self::prompt_custom_timeout().await {
                client.set_timeout_remote(minutes).await;
            }
        });
    }

    async fn prompt_custom_timeout() -> Option<u64> {
        if let Ok(output) = tokio::process::Command::new("zenity")
            .args([
                "--entry",
                "--title=Caffeinate Timeout",
                "--text=Enter auto-disable timeout in minutes (0 to disable):",
                "--entry-text=30",
            ])
            .output()
            .await
        {
            if output.status.success() {
                let input = String::from_utf8_lossy(&output.stdout);
                if let Ok(minutes) = input.trim().parse::<u64>() {
                    return Some(minutes);
                }
            }
        }

        if let Ok(output) = tokio::process::Command::new("kdialog")
            .args([
                "--inputbox",
                "Enter auto-disable timeout in minutes (0 to disable):",
                "30",
                "--title",
                "Caffeinate Timeout",
            ])
            .output()
            .await
        {
            if output.status.success() {
                let input = String::from_utf8_lossy(&output.stdout);
                if let Ok(minutes) = input.trim().parse::<u64>() {
                    return Some(minutes);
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
        "Caffeinate".into()
    }

    fn icon_name(&self) -> String {
        let snapshot = self.snapshot();

        // Get the appropriate icon definition
        let icon_def = if snapshot.is_active {
            &snapshot.config.icons.active
        } else {
            &snapshot.config.icons.inactive
        };

        // If a freedesktop icon name is provided, use it
        // Otherwise, use a generic name
        icon_def.name.clone().unwrap_or_else(|| {
            if snapshot.is_active {
                "caffeine-on".into()
            } else {
                "caffeine-off".into()
            }
        })
    }

    fn icon_pixmap(&self) -> Vec<ksni::Icon> {
        // Return pre-generated cached icons
        let snapshot = self.snapshot();
        snapshot.cached_icons.clone()
    }

    fn menu(&self) -> Vec<ksni::MenuItem<Self>> {
        use ksni::menu::*;

        let snapshot = self.snapshot();

        if !snapshot.connected {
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

        let current_timeout = snapshot.config.behavior.auto_disable_timeout;

        let mut timeout_items: Vec<ksni::MenuItem<Self>> = PRESET_TIMEOUTS
            .iter()
            .copied()
            .map(|minutes| {
                ksni::menu::CheckmarkItem {
                    label: preset_label(minutes),
                    checked: current_timeout == minutes,
                    activate: Box::new(move |this: &mut Self| {
                        this.spawn_set_timeout(minutes);
                    }),
                    ..Default::default()
                }
                .into()
            })
            .collect();

        timeout_items.push(MenuItem::Separator);
        timeout_items.push(
            StandardItem {
                label: "Custom...".into(),
                activate: Box::new(|this: &mut Self| {
                    this.spawn_custom_timeout_dialog();
                }),
                ..Default::default()
            }
            .into(),
        );

        vec![
            StandardItem {
                label: if snapshot.is_active {
                    "Status: Active (preventing idle)".into()
                } else {
                    "Status: Inactive (idle allowed)".into()
                },
                enabled: false,
                ..Default::default()
            }
            .into(),
            StandardItem {
                label: timeout_summary(current_timeout),
                enabled: false,
                ..Default::default()
            }
            .into(),
            MenuItem::Separator,
            StandardItem {
                label: if snapshot.is_active {
                    "Disable Caffeinate".into()
                } else {
                    "Enable Caffeinate".into()
                },
                activate: Box::new(|this: &mut Self| {
                    this.spawn_toggle_task();
                }),
                ..Default::default()
            }
            .into(),
            MenuItem::Separator,
            SubMenu {
                label: "Set Timeout".into(),
                submenu: timeout_items,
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
        self.spawn_toggle_task();
    }
}
