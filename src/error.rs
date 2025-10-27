use thiserror::Error;

#[derive(Error, Debug)]
pub enum CaffeinateError {
    #[error("Wayland connection failed")]
    WaylandConnection(#[from] wayland_client::ConnectError),

    #[error("Compositor doesn't support idle inhibit protocol")]
    UnsupportedProtocol,

    #[error("Configuration error: {message}")]
    Config { message: String },

    #[error("System tray error")]
    SystemTray(#[from] ksni::Error),

    #[error("I/O error")]
    Io(#[from] std::io::Error),

    #[error("Serialization error")]
    Serialization(#[from] toml::de::Error),

    #[error("D-Bus connection error: {0}")]
    DbusConnection(#[from] zbus::Error),

    #[error("D-Bus service error: {0}")]
    DbusService(#[from] zbus::fdo::Error),

    #[error("Caffeinate daemon is not running. Start it with: systemctl --user start caffeinate")]
    DaemonNotRunning,

    #[error("Failed to connect to D-Bus session bus")]
    DbusSessionBus,

    #[error("Another instance of the daemon is already running")]
    DaemonAlreadyRunning,
}

pub type Result<T> = std::result::Result<T, CaffeinateError>;
