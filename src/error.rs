use thiserror::Error;

#[derive(Error, Debug)]
pub enum CaffeinateError {
    #[error("Wayland connection failed")]
    WaylandConnection(#[from] wayland_client::ConnectError),
    
    #[error("Compositor doesn't support idle inhibit protocol")]
    UnsupportedProtocol,
    
    #[error("Configuration error: {message}")]
    Config { message: String },
    
    // #[error("System tray error")]
    // SystemTray(#[from] ksni::Error),
    
    #[error("I/O error")]
    Io(#[from] std::io::Error),
    
    #[error("Serialization error")]
    Serialization(#[from] toml::de::Error),
}

pub type Result<T> = std::result::Result<T, CaffeinateError>;
