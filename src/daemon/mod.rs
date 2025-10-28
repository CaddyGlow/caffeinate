/// Caffeinate daemon - manages Wayland inhibitor and exposes D-Bus API
mod dbus_service;
mod state;

use crate::config::AppConfig;
use crate::error::Result;
use crate::wayland::HotkeyControl;
use dbus_service::start_dbus_service;
use state::DaemonState;
use std::future::pending;
use std::sync::Arc;
use tokio::signal::unix::{SignalKind, signal};
use tokio::sync::{oneshot, oneshot::Receiver};
use tokio::task::JoinHandle;

struct HotkeyHandles {
    control: HotkeyControl,
    listener_task: JoinHandle<()>,
    toggle_task: JoinHandle<()>,
    toggle_done: Option<Receiver<()>>,
}

impl HotkeyHandles {
    async fn shutdown(mut self, abort_toggle: bool) {
        self.control.stop();

        if abort_toggle {
            self.toggle_task.abort();
            let _ = self.toggle_task.await;
        } else {
            if let Some(rx) = self.toggle_done.take() {
                let _ = rx.await;
            }
            let _ = self.toggle_task.await;
        }

        self.listener_task.abort();
        let _ = self.listener_task.await;
    }
}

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
    let (state, timeout_rx, state_change_rx) = DaemonState::new(config.clone())?;
    let state = Arc::new(state);
    let state_shutdown = state.clone();

    // Set up signal handlers for graceful shutdown
    let mut sigterm = signal(SignalKind::terminate())?;
    let mut sigint = signal(SignalKind::interrupt())?;

    // Spawn config watcher
    let mut config_rx = match crate::config::spawn_config_watcher() {
        Ok(rx) => {
            log::info!("Config file watcher started");
            Some(rx)
        }
        Err(e) => {
            log::warn!("Failed to start config watcher: {}", e);
            log::warn!("Config changes will not be automatically reloaded");
            None
        }
    };

    // Spawn D-Bus service (handles timeout and state change events internally)
    let mut dbus_handle = tokio::spawn({
        let state = state.clone();
        async move {
            if let Err(e) = start_dbus_service(state, timeout_rx, state_change_rx).await {
                log::error!("D-Bus service error: {}", e);
            }
        }
    });

    // Spawn hotkey listener if enabled
    let mut hotkey_handle = if config.hotkey.enabled && config.hotkey.toggle.is_some() {
        let toggle_action = config.hotkey.toggle.as_ref().unwrap();
        if toggle_action.enabled {
            log::info!("Global hotkey is enabled");
            match crate::wayland::spawn_hotkey_listener(toggle_action.clone()).await {
                Ok((control, listener_task, mut toggle_rx)) => {
                    let (toggle_done_tx, toggle_done_rx) = oneshot::channel();
                    let state = state.clone();
                    let toggle_task = tokio::spawn(async move {
                        while toggle_rx.recv().await.is_some() {
                            log::info!("Global hotkey triggered, toggling inhibitor");
                            if let Err(e) = state.toggle().await {
                                log::error!("Failed to toggle inhibitor: {}", e);
                            }
                        }

                        let _ = toggle_done_tx.send(());
                    });
                    Some(HotkeyHandles {
                        control,
                        listener_task,
                        toggle_task,
                        toggle_done: Some(toggle_done_rx),
                    })
                }
                Err(e) => {
                    log::warn!("Failed to initialize hotkey listener: {}", e);
                    log::warn!("Continuing without global hotkey support");
                    None
                }
            }
        } else {
            log::info!("Hotkey toggle action is disabled");
            None
        }
    } else {
        log::info!("Global hotkey is disabled");
        None
    };

    log::info!("Caffeinate daemon is running");

    // Wait for shutdown signal
    let shutdown_reason = loop {
        let reason = tokio::select! {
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
            _ = async {
                if let Some(handles) = &mut hotkey_handle {
                    if let Some(rx) = handles.toggle_done.as_mut() {
                        let _ = rx.await;
                    } else {
                        pending::<()>().await;
                    }
                } else {
                    pending::<()>().await;
                }
            } => "hotkey_terminated",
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
            Some(new_config) = async {
                if let Some(ref mut rx) = config_rx {
                    rx.recv().await
                } else {
                    None
                }
            } => {
                log::info!("Config file changed, reloading configuration");
                if let Err(e) = state.reload_config(new_config).await {
                    log::error!("Failed to reload config: {}", e);
                }
                continue;
            }
        };

        if reason == "hotkey_terminated" {
            if let Some(handles) = hotkey_handle.take() {
                handles.shutdown(false).await;
            }
            log::warn!(
                "Hotkey listener terminated unexpectedly; continuing without global hotkey support"
            );
            continue;
        } else {
            break reason;
        }
    };

    // Graceful shutdown of state (this closes the timeout channel, allowing D-Bus service to exit)
    state_shutdown.shutdown().await?;

    // Abort hotkey handler if it hasn't already completed
    if let Some(handles) = hotkey_handle {
        handles
            .shutdown(shutdown_reason != "hotkey_terminated")
            .await;
    }

    // Wait for D-Bus service to finish shutting down gracefully
    // (unless it already terminated, in which case we already consumed the handle)
    if shutdown_reason != "dbus_terminated" {
        let _ = dbus_handle.await;
        log::info!("D-Bus service task completed");
    }

    Ok(())
}
