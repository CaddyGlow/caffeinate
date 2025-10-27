/// Caffeinate daemon - manages Wayland inhibitor and exposes D-Bus API

mod dbus_service;
mod state;

use crate::config::AppConfig;
use crate::error::Result;
use dbus_service::start_dbus_service;
use state::DaemonState;
use std::sync::Arc;
use tokio::signal::unix::{signal, SignalKind};

/// Run the daemon
pub async fn run_daemon(config: AppConfig) -> Result<()> {
    log::info!("Starting Caffeinate daemon...");

    // Create daemon state
    let (state, timeout_rx) = DaemonState::new(config)?;
    let state = Arc::new(state);
    let state_shutdown = state.clone();

    // Set up signal handlers for graceful shutdown
    let mut sigterm = signal(SignalKind::terminate())?;
    let mut sigint = signal(SignalKind::interrupt())?;

    // Spawn D-Bus service (handles timeout events internally)
    let dbus_handle = tokio::spawn({
        let state = state.clone();
        async move {
            if let Err(e) = start_dbus_service(state, timeout_rx).await {
                log::error!("D-Bus service error: {}", e);
            }
        }
    });

    log::info!("Caffeinate daemon is running");

    // Wait for shutdown signal
    tokio::select! {
        _ = sigterm.recv() => {
            log::info!("Received SIGTERM");
        }
        _ = sigint.recv() => {
            log::info!("Received SIGINT");
        }
        _ = dbus_handle => {
            log::error!("D-Bus service terminated unexpectedly");
        }
    }

    // Graceful shutdown
    state_shutdown.shutdown().await?;

    Ok(())
}
