/// D-Bus protocol definitions for Caffeinate daemon and clients
///
/// Service name: org.caffeinate.Daemon
/// Object path: /org/caffeinate/Daemon

use serde::{Deserialize, Serialize};
use zbus::proxy;

/// D-Bus service name
pub const SERVICE_NAME: &str = "org.caffeinate.Daemon";

/// D-Bus object path
pub const OBJECT_PATH: &str = "/org/caffeinate/Daemon";

/// Status information returned by GetStatus method
#[derive(Debug, Clone, Serialize, Deserialize, zbus::zvariant::Type, zbus::zvariant::Value)]
pub struct DaemonStatus {
    /// Whether the idle inhibitor is currently active
    pub active: bool,
    /// Auto-disable timeout in minutes (0 = no timeout)
    pub timeout: u64,
}

/// Configuration update request
#[derive(Debug, Clone, Serialize, Deserialize, zbus::zvariant::Type)]
pub struct ConfigUpdate {
    /// Optional: Set auto-disable timeout in minutes (0 means unchanged)
    pub timeout: u64,
    /// Optional: Force dark theme (0 = unchanged, 1 = false, 2 = true)
    pub force_dark: u8,
    /// Optional: Enable theme auto-detection (0 = unchanged, 1 = false, 2 = true)
    pub auto_detect_theme: u8,
    /// Optional: Show notifications (0 = unchanged, 1 = false, 2 = true)
    pub show_notifications: u8,
}

impl ConfigUpdate {
    pub fn new() -> Self {
        Self {
            timeout: 0,
            force_dark: 0,
            auto_detect_theme: 0,
            show_notifications: 0,
        }
    }

    pub fn with_timeout(mut self, minutes: u64) -> Self {
        self.timeout = minutes;
        self
    }

    pub fn with_force_dark(mut self, value: bool) -> Self {
        self.force_dark = if value { 2 } else { 1 };
        self
    }

    pub fn with_auto_detect_theme(mut self, value: bool) -> Self {
        self.auto_detect_theme = if value { 2 } else { 1 };
        self
    }

    pub fn with_show_notifications(mut self, value: bool) -> Self {
        self.show_notifications = if value { 2 } else { 1 };
        self
    }
}

impl Default for ConfigUpdate {
    fn default() -> Self {
        Self::new()
    }
}

/// D-Bus proxy for the daemon (client-side)
///
/// This proxy is used by clients to communicate with the daemon.
#[proxy(
    interface = "org.caffeinate.Daemon",
    default_service = "org.caffeinate.Daemon",
    default_path = "/org/caffeinate/Daemon"
)]
pub trait CaffeinateDaemonProxy {
    /// Enable the idle inhibitor
    async fn enable(&self) -> zbus::Result<()>;

    /// Disable the idle inhibitor
    async fn disable(&self) -> zbus::Result<()>;

    /// Toggle the idle inhibitor state
    async fn toggle(&self) -> zbus::Result<bool>;

    /// Get the current daemon status
    async fn get_status(&self) -> zbus::Result<DaemonStatus>;

    /// Set the auto-disable timeout in minutes
    async fn set_timeout(&self, minutes: u64) -> zbus::Result<()>;

    /// Update configuration settings
    async fn update_config(&self, update: ConfigUpdate) -> zbus::Result<()>;

    /// Subscribe to state change signals
    #[zbus(signal)]
    fn state_changed(&self, active: bool) -> zbus::Result<()>;

    /// Subscribe to timeout triggered signals
    #[zbus(signal)]
    fn timeout_triggered(&self) -> zbus::Result<()>;

    /// Property: Current active state
    #[zbus(property)]
    fn active(&self) -> zbus::Result<bool>;

    /// Property: Current timeout setting
    #[zbus(property)]
    fn timeout(&self) -> zbus::Result<u64>;
}
