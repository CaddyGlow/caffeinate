/// D-Bus service implementation for the daemon
use crate::daemon::state::DaemonState;
use crate::protocol::{ConfigUpdate, DaemonStatus, OBJECT_PATH, SERVICE_NAME};
use std::sync::Arc;
use zbus::{interface, object_server::SignalEmitter};

/// D-Bus service struct
pub struct DbusService {
    state: Arc<DaemonState>,
}

impl DbusService {
    pub fn new(state: Arc<DaemonState>) -> Self {
        Self { state }
    }
}

#[interface(name = "org.caffeinate.Daemon")]
impl DbusService {
    async fn enable(
        &mut self,
        #[zbus(signal_context)] ctxt: SignalEmitter<'_>,
    ) -> zbus::fdo::Result<()> {
        let was_active = self.state.is_active().await;

        self.state
            .enable()
            .await
            .map_err(|e| zbus::fdo::Error::Failed(format!("Failed to enable inhibitor: {}", e)))?;

        if !was_active {
            Self::state_changed(&ctxt, true).await?;
        }

        Ok(())
    }

    async fn disable(
        &mut self,
        #[zbus(signal_context)] ctxt: SignalEmitter<'_>,
    ) -> zbus::fdo::Result<()> {
        let was_active = self.state.is_active().await;

        self.state
            .disable()
            .await
            .map_err(|e| zbus::fdo::Error::Failed(format!("Failed to disable inhibitor: {}", e)))?;

        if was_active {
            Self::state_changed(&ctxt, false).await?;
        }

        Ok(())
    }

    async fn toggle(
        &mut self,
        #[zbus(signal_context)] ctxt: SignalEmitter<'_>,
    ) -> zbus::fdo::Result<bool> {
        let new_state =
            self.state.toggle().await.map_err(|e| {
                zbus::fdo::Error::Failed(format!("Failed to toggle inhibitor: {}", e))
            })?;

        Self::state_changed(&ctxt, new_state).await?;

        Ok(new_state)
    }

    async fn get_status(&self) -> zbus::fdo::Result<DaemonStatus> {
        let active = self.state.is_active().await;
        let timeout = self.state.get_timeout().await;

        Ok(DaemonStatus { active, timeout })
    }

    async fn set_timeout(&mut self, minutes: u64) -> zbus::fdo::Result<()> {
        self.state
            .set_timeout(minutes)
            .await
            .map_err(|e| zbus::fdo::Error::Failed(format!("Failed to set timeout: {}", e)))?;

        Ok(())
    }

    async fn update_config(&mut self, update: ConfigUpdate) -> zbus::fdo::Result<()> {
        let timeout = if update.timeout > 0 {
            Some(update.timeout)
        } else {
            None
        };
        let force_dark = match update.force_dark {
            1 => Some(false),
            2 => Some(true),
            _ => None,
        };
        let auto_detect = match update.auto_detect_theme {
            1 => Some(false),
            2 => Some(true),
            _ => None,
        };
        let show_notif = match update.show_notifications {
            1 => Some(false),
            2 => Some(true),
            _ => None,
        };

        self.state
            .update_config(timeout, force_dark, auto_detect, show_notif)
            .await
            .map_err(|e| {
                zbus::fdo::Error::Failed(format!("Failed to update configuration: {}", e))
            })?;

        Ok(())
    }

    /// Signal: Emitted when the inhibitor state changes
    #[zbus(signal)]
    async fn state_changed(ctxt: &SignalEmitter<'_>, active: bool) -> zbus::Result<()>;

    /// Signal: Emitted when auto-timeout disables the inhibitor
    #[zbus(signal)]
    async fn timeout_triggered(ctxt: &SignalEmitter<'_>) -> zbus::Result<()>;

    #[zbus(property)]
    async fn active(&self) -> bool {
        self.state.is_active().await
    }

    #[zbus(property)]
    async fn timeout(&self) -> u64 {
        self.state.get_timeout().await
    }
}

/// Start the D-Bus service
pub async fn start_dbus_service(
    state: Arc<DaemonState>,
    mut timeout_rx: tokio::sync::mpsc::UnboundedReceiver<()>,
    mut state_change_rx: tokio::sync::mpsc::UnboundedReceiver<bool>,
) -> zbus::Result<()> {
    let connection = zbus::Connection::session().await?;

    // Request the service name to ensure single instance
    connection.request_name(SERVICE_NAME).await.map_err(|e| {
        log::error!("Failed to request D-Bus name '{}': {}", SERVICE_NAME, e);
        log::error!("Another instance of caffeinate daemon may already be running");
        e
    })?;

    log::info!("Registered D-Bus service: {}", SERVICE_NAME);

    // Create the service
    let service = DbusService::new(state.clone());

    // Register the interface
    connection.object_server().at(OBJECT_PATH, service).await?;

    log::info!("D-Bus service ready at {}", OBJECT_PATH);

    // Get interface reference for emitting signals
    let object_server = connection.object_server().clone();

    // Handle timeout and state change events and emit signals
    // This loop will end when both channels are closed (on daemon shutdown)
    loop {
        tokio::select! {
            Some(()) = timeout_rx.recv() => {
                log::info!("Processing auto-disable timeout");

                // Disable the inhibitor
                if let Err(e) = state.disable().await {
                    log::error!("Failed to disable inhibitor on timeout: {}", e);
                    continue;
                }

                // Emit the timeout_triggered signal
                let iface_ref = object_server.interface::<_, DbusService>(OBJECT_PATH).await;
                if let Ok(iface) = iface_ref {
                    let signal_ctx = iface.signal_emitter();
                    if let Err(e) = DbusService::timeout_triggered(signal_ctx).await {
                        log::error!("Failed to emit timeout_triggered signal: {}", e);
                    }
                }
            }
            Some(active) = state_change_rx.recv() => {
                log::debug!("State changed to: {}", if active { "active" } else { "inactive" });

                // Emit the state_changed signal
                let iface_ref = object_server.interface::<_, DbusService>(OBJECT_PATH).await;
                if let Ok(iface) = iface_ref {
                    let signal_ctx = iface.signal_emitter();
                    if let Err(e) = DbusService::state_changed(signal_ctx, active).await {
                        log::error!("Failed to emit state_changed signal: {}", e);
                    }
                }
            }
            else => {
                // Both channels closed, exit the loop
                break;
            }
        }
    }

    log::info!("D-Bus service shutting down");

    // Release the D-Bus name
    if let Err(e) = connection.release_name(SERVICE_NAME).await {
        log::warn!("Failed to release D-Bus name: {}", e);
    }

    // Explicitly close the connection to ensure cleanup
    drop(connection);

    Ok(())
}
