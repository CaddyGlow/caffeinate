/// Daemon state management
///
/// Manages the Wayland inhibitor state, timeouts, and configuration.
use crate::config::AppConfig;
use crate::error::{CaffeinateError, Result};
use crate::wayland::WaylandInhibitor;
use std::time::Duration;
use tokio::sync::{Mutex, RwLock, mpsc};
use tokio::time::sleep;

/// Daemon state
pub struct DaemonState {
    /// Wayland inhibitor instance
    inhibitor: Mutex<WaylandInhibitor>,

    /// Current configuration
    config: RwLock<AppConfig>,

    /// Whether the inhibitor is currently active
    is_active: RwLock<bool>,

    /// Handle to cancel the timeout task
    timeout_handle: Mutex<Option<tokio::task::JoinHandle<()>>>,

    /// Sender to notify when timeout should trigger (for proper async handling)
    /// This is wrapped in Mutex<Option> so we can drop it during shutdown
    timeout_notifier: Mutex<Option<mpsc::UnboundedSender<()>>>,

    /// Sender to notify when the state changes (for D-Bus signal emission)
    state_change_notifier: Mutex<Option<mpsc::UnboundedSender<bool>>>,
}

impl DaemonState {
    /// Create a new daemon state
    /// Returns (DaemonState, timeout_receiver, state_change_receiver)
    /// - timeout_receiver: receives notifications when timeout triggers
    /// - state_change_receiver: receives notifications when state changes (true=active, false=inactive)
    pub fn new(
        config: AppConfig,
    ) -> Result<(
        Self,
        mpsc::UnboundedReceiver<()>,
        mpsc::UnboundedReceiver<bool>,
    )> {
        let inhibitor = WaylandInhibitor::new()?;
        let (timeout_tx, timeout_rx) = mpsc::unbounded_channel();
        let (state_change_tx, state_change_rx) = mpsc::unbounded_channel();

        Ok((
            Self {
                inhibitor: Mutex::new(inhibitor),
                config: RwLock::new(config),
                is_active: RwLock::new(false),
                timeout_handle: Mutex::new(None),
                timeout_notifier: Mutex::new(Some(timeout_tx)),
                state_change_notifier: Mutex::new(Some(state_change_tx)),
            },
            timeout_rx,
            state_change_rx,
        ))
    }

    /// Enable the idle inhibitor
    pub async fn enable(&self) -> Result<()> {
        let mut inhibitor = self.inhibitor.lock().await;
        let mut is_active = self.is_active.write().await;

        if *is_active {
            // Already active
            return Ok(());
        }

        inhibitor.enable_inhibitor()?;
        *is_active = true;

        drop(inhibitor);
        drop(is_active);

        // Notify state change
        self.notify_state_change(true).await;

        // Start timeout if configured
        self.start_timeout().await;

        log::info!("Idle inhibitor enabled");
        Ok(())
    }

    /// Disable the idle inhibitor
    pub async fn disable(&self) -> Result<()> {
        let mut inhibitor = self.inhibitor.lock().await;
        let mut is_active = self.is_active.write().await;

        if !*is_active {
            // Already inactive
            return Ok(());
        }

        inhibitor.disable_inhibitor();
        *is_active = false;

        drop(inhibitor);
        drop(is_active);

        // Notify state change
        self.notify_state_change(false).await;

        // Cancel timeout
        self.cancel_timeout().await;

        log::info!("Idle inhibitor disabled");
        Ok(())
    }

    /// Toggle the idle inhibitor
    pub async fn toggle(&self) -> Result<bool> {
        let is_active = *self.is_active.read().await;

        if is_active {
            self.disable().await?;
            Ok(false)
        } else {
            self.enable().await?;
            Ok(true)
        }
    }

    /// Check if the inhibitor is currently active
    pub async fn is_active(&self) -> bool {
        *self.is_active.read().await
    }

    /// Get the current timeout setting in minutes
    pub async fn get_timeout(&self) -> u64 {
        self.config.read().await.behavior.auto_disable_timeout
    }

    /// Set the auto-disable timeout in minutes
    pub async fn set_timeout(&self, minutes: u64) -> Result<()> {
        let config_snapshot = {
            let mut config = self.config.write().await;
            config.behavior.auto_disable_timeout = minutes;
            config.clone()
        };

        Self::persist_config(config_snapshot).await?;

        log::info!("Timeout set to {} minutes", minutes);

        // If currently active, restart the timeout
        if self.is_active().await {
            self.cancel_timeout().await;
            if minutes > 0 {
                self.start_timeout().await;
            }
        }

        Ok(())
    }

    /// Update configuration settings
    pub async fn update_config(
        &self,
        timeout: Option<u64>,
        force_dark: Option<bool>,
        auto_detect_theme: Option<bool>,
        show_notifications: Option<bool>,
    ) -> Result<()> {
        let config_snapshot = {
            let mut config = self.config.write().await;

            if let Some(t) = timeout {
                config.behavior.auto_disable_timeout = t;
            }
            if let Some(fd) = force_dark {
                config.icons.embedded.force_dark = fd;
            }
            if let Some(ad) = auto_detect_theme {
                config.icons.embedded.auto_detect = ad;
            }
            if let Some(sn) = show_notifications {
                config.behavior.show_notifications = sn;
            }

            config.clone()
        };

        Self::persist_config(config_snapshot).await?;

        log::info!("Configuration updated");

        // If timeout was changed and currently active, restart timeout
        if timeout.is_some() && self.is_active().await {
            self.cancel_timeout().await;
            if timeout.unwrap() > 0 {
                self.start_timeout().await;
            }
        }

        Ok(())
    }

    /// Reload configuration from a new AppConfig
    /// This is used when the config file changes on disk
    pub async fn reload_config(&self, new_config: AppConfig) -> Result<()> {
        let old_timeout = {
            let mut config = self.config.write().await;
            let old_timeout = config.behavior.auto_disable_timeout;
            *config = new_config;
            old_timeout
        };

        let new_timeout = self.get_timeout().await;

        log::info!("Configuration reloaded from file");

        // If timeout changed and currently active, restart timeout
        if old_timeout != new_timeout && self.is_active().await {
            self.cancel_timeout().await;
            if new_timeout > 0 {
                self.start_timeout().await;
            }
        }

        Ok(())
    }

    /// Start the auto-disable timeout
    async fn start_timeout(&self) {
        let timeout_minutes = self.get_timeout().await;

        if timeout_minutes == 0 {
            return;
        }

        // Cancel any existing timeout
        self.cancel_timeout().await;

        let Some(timeout_seconds) = timeout_minutes.checked_mul(60) else {
            log::warn!(
                "Timeout value {} minutes is too large; disabling auto-timeout",
                timeout_minutes
            );
            return;
        };

        let timeout_duration = Duration::from_secs(timeout_seconds);
        let notifier = {
            let guard = self.timeout_notifier.lock().await;
            guard.clone()
        };

        if let Some(notifier) = notifier {
            let handle = tokio::spawn(async move {
                sleep(timeout_duration).await;
                log::info!("Auto-disable timeout triggered");
                // Notify the daemon to disable the inhibitor
                let _ = notifier.send(());
            });

            *self.timeout_handle.lock().await = Some(handle);
        }
    }

    /// Cancel the current timeout
    async fn cancel_timeout(&self) {
        let mut handle_guard = self.timeout_handle.lock().await;

        if let Some(handle) = handle_guard.take() {
            handle.abort();
        }
    }

    /// Notify listeners that the state has changed
    async fn notify_state_change(&self, active: bool) {
        let notifier = {
            let guard = self.state_change_notifier.lock().await;
            guard.clone()
        };

        if let Some(notifier) = notifier {
            let _ = notifier.send(active);
        }
    }

    /// Graceful shutdown - disable inhibitor if active
    pub async fn shutdown(&self) -> Result<()> {
        log::info!("Shutting down daemon...");

        self.cancel_timeout().await;

        if self.is_active().await {
            self.disable().await?;
        }

        // Drop the notifiers to close the channels and allow D-Bus service to exit
        *self.timeout_notifier.lock().await = None;
        *self.state_change_notifier.lock().await = None;

        log::info!("Daemon shutdown complete");
        Ok(())
    }

    async fn persist_config(config: AppConfig) -> Result<()> {
        tokio::task::spawn_blocking(move || config.save())
            .await
            .map_err(|e| CaffeinateError::Config {
                message: format!("Failed to join config save task: {}", e),
            })??;
        Ok(())
    }
}
