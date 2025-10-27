/// Caffeinate daemon - manages Wayland inhibitor and exposes D-Bus API
mod dbus_service;
mod state;

use crate::config::AppConfig;
use crate::error::Result;
use dbus_service::start_dbus_service;
use state::DaemonState;
use std::sync::Arc;
use tokio::signal::unix::{SignalKind, signal};
use tokio::sync::oneshot;

/// Run the daemon
pub async fn run_daemon(config: AppConfig) -> Result<()> {
    run_daemon_with_shutdown(config, None).await
}

/// Run the daemon with an optional shutdown receiver for coordinated shutdown
pub async fn run_daemon_with_shutdown(
    config: AppConfig,
    mut shutdown_rx: Option<oneshot::Receiver<()>>,
) -> Result<()> {
    log::info!("Starting Caffeinate daemon...");

    // Create daemon state
    let (state, timeout_rx) = DaemonState::new(config.clone())?;
    let state = Arc::new(state);
    let state_shutdown = state.clone();

    // Set up signal handlers for graceful shutdown
    let mut sigterm = signal(SignalKind::terminate())?;
    let mut sigint = signal(SignalKind::interrupt())?;

    // Spawn D-Bus service (handles timeout events internally)
    let mut dbus_handle = tokio::spawn({
        let state = state.clone();
        async move {
            if let Err(e) = start_dbus_service(state, timeout_rx).await {
                log::error!("D-Bus service error: {}", e);
            }
        }
    });

    // Spawn hotkey listener if enabled
    let mut hotkey_handle = if config.hotkey.enabled {
        log::info!("Global hotkey is enabled");
        match crate::wayland::spawn_hotkey_listener(config.hotkey.clone()).await {
            Ok(mut toggle_rx) => {
                let state = state.clone();
                Some(tokio::spawn(async move {
                    while toggle_rx.recv().await.is_some() {
                        log::info!("Global hotkey triggered, toggling inhibitor");
                        if let Err(e) = state.toggle().await {
                            log::error!("Failed to toggle inhibitor: {}", e);
                        }
                    }
                }))
            }
            Err(e) => {
                log::warn!("Failed to initialize hotkey listener: {}", e);
                log::warn!("Continuing without global hotkey support");
                None
            }
        }
    } else {
        log::info!("Global hotkey is disabled");
        None
    };

    log::info!("Caffeinate daemon is running");

    // Wait for shutdown signal
    let shutdown_reason = tokio::select! {
        _ = sigterm.recv() => {
            log::info!("Received SIGTERM");
            "sigterm"
        }
        _ = sigint.recv() => {
            log::info!("Received SIGINT");
            "sigint"
        }
        _ = &mut dbus_handle => {
            log::error!("D-Bus service terminated unexpectedly");
            "dbus_terminated"
        }
        Some(_) = async {
            match &mut hotkey_handle {
                Some(handle) => Some(handle.await),
                None => None,
            }
        } => {
            log::error!("Hotkey listener terminated unexpectedly");
            "hotkey_terminated"
        }
        _ = async {
            if let Some(ref mut rx) = shutdown_rx {
                let _ = rx.await;
            } else {
                // If no shutdown receiver, wait forever
                std::future::pending::<()>().await;
            }
        } => {
            log::info!("Received shutdown signal from parent");
            "parent_shutdown"
        }
    };

    // Graceful shutdown of state (this closes the timeout channel, allowing D-Bus service to exit)
    state_shutdown.shutdown().await?;

    // Abort hotkey handler if it hasn't already completed
    if let Some(handle) = hotkey_handle {
        if shutdown_reason != "hotkey_terminated" {
            handle.abort();
        }
    }

    // Wait for D-Bus service to finish shutting down gracefully
    // (unless it already terminated, in which case we already consumed the handle)
    if shutdown_reason != "dbus_terminated" {
        let _ = dbus_handle.await;
        log::info!("D-Bus service task completed");
    }

    Ok(())
}
