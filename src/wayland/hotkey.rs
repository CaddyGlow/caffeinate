use crate::config::settings::HotkeyConfig;
use crate::error::{CaffeinateError, Result};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use tokio::sync::mpsc;
use wayland_client::protocol::wl_registry;
use wayland_client::{Connection, Dispatch, QueueHandle};
use wayland_protocols_hyprland::global_shortcuts::v1::client::{
    hyprland_global_shortcut_v1::{Event as ShortcutEvent, HyprlandGlobalShortcutV1},
    hyprland_global_shortcuts_manager_v1::HyprlandGlobalShortcutsManagerV1,
};

pub struct HotkeyListener {
    #[allow(dead_code)] // Connection must be kept alive for Wayland session
    connection: Connection,
    app_data: AppData,
    #[allow(dead_code)] // Shortcut handle must be kept alive
    shortcut: Option<HyprlandGlobalShortcutV1>,
}

#[derive(Debug)]
struct AppData {
    manager: Option<HyprlandGlobalShortcutsManagerV1>,
    toggle_tx: mpsc::UnboundedSender<()>,
}

impl HotkeyListener {
    pub fn new(config: &HotkeyConfig) -> Result<(Self, mpsc::UnboundedReceiver<()>)> {
        let connection =
            Connection::connect_to_env().map_err(CaffeinateError::WaylandConnection)?;

        let display = connection.display();
        let mut event_queue = connection.new_event_queue();
        let queue_handle = event_queue.handle();

        let (toggle_tx, toggle_rx) = mpsc::unbounded_channel();

        let mut app_data = AppData {
            manager: None,
            toggle_tx,
        };

        // Get registry and bind to global shortcuts manager
        let _registry = display.get_registry(&queue_handle, ());
        event_queue.roundtrip(&mut app_data).map_err(|_| {
            CaffeinateError::WaylandConnection(wayland_client::ConnectError::NoCompositor)
        })?;

        if app_data.manager.is_none() {
            return Err(CaffeinateError::Config {
                message: "Global shortcuts protocol not supported by compositor".into(),
            });
        }

        // Register the shortcut
        let manager = app_data
            .manager
            .as_ref()
            .ok_or_else(|| CaffeinateError::Config {
                message: "Manager not initialized".into(),
            })?;

        let shortcut = manager.register_shortcut(
            config.id.clone(),
            config.app_id.clone(),
            config.description.clone(),
            config.trigger_description.clone(),
            &queue_handle,
            (),
        );

        // Initial roundtrip to ensure shortcut is registered
        event_queue
            .roundtrip(&mut app_data)
            .map_err(|_| CaffeinateError::Config {
                message: "Failed to register shortcut".into(),
            })?;

        log::info!("Registered global shortcut: {}", config.trigger_description);

        Ok((
            Self {
                connection,
                app_data,
                shortcut: Some(shortcut),
            },
            toggle_rx,
        ))
    }

    /// Process pending Wayland events
    /// This should be called regularly to handle shortcut events
    pub fn process_events(&mut self) -> Result<()> {
        let mut event_queue = self.connection.new_event_queue();
        event_queue
            .dispatch_pending(&mut self.app_data)
            .map_err(|e| CaffeinateError::Config {
                message: format!("Failed to process events: {}", e),
            })?;
        Ok(())
    }

    /// Run the event loop in a blocking manner
    pub fn run_event_loop(&mut self) -> Result<()> {
        let mut event_queue = self.connection.new_event_queue();
        loop {
            event_queue
                .blocking_dispatch(&mut self.app_data)
                .map_err(|e| CaffeinateError::Config {
                    message: format!("Event loop error: {}", e),
                })?;
        }
    }
}

// Implement Dispatch for registry to bind to the global shortcuts manager
impl Dispatch<wl_registry::WlRegistry, ()> for AppData {
    fn event(
        state: &mut Self,
        registry: &wl_registry::WlRegistry,
        event: wl_registry::Event,
        _: &(),
        _: &Connection,
        qh: &QueueHandle<AppData>,
    ) {
        if let wl_registry::Event::Global {
            name,
            interface,
            version,
        } = event
        {
            if interface == "hyprland_global_shortcuts_manager_v1" {
                let manager =
                    registry.bind::<HyprlandGlobalShortcutsManagerV1, _, _>(name, version, qh, ());
                log::debug!("Bound to hyprland_global_shortcuts_manager_v1");
                state.manager = Some(manager);
            }
        }
    }
}

// Implement Dispatch for the shortcuts manager
impl Dispatch<HyprlandGlobalShortcutsManagerV1, ()> for AppData {
    fn event(
        _state: &mut Self,
        _proxy: &HyprlandGlobalShortcutsManagerV1,
        _event: <HyprlandGlobalShortcutsManagerV1 as wayland_client::Proxy>::Event,
        _data: &(),
        _conn: &Connection,
        _qhandle: &QueueHandle<Self>,
    ) {
        // Manager has no events
    }
}

// Implement Dispatch for individual shortcuts to handle pressed/released events
impl Dispatch<HyprlandGlobalShortcutV1, ()> for AppData {
    fn event(
        state: &mut Self,
        _proxy: &HyprlandGlobalShortcutV1,
        event: ShortcutEvent,
        _data: &(),
        _conn: &Connection,
        _qhandle: &QueueHandle<Self>,
    ) {
        match event {
            ShortcutEvent::Pressed {
                tv_sec_hi: _,
                tv_sec_lo: _,
                tv_nsec: _,
            } => {
                log::debug!("Global shortcut pressed");
                // Send toggle event
                if let Err(e) = state.toggle_tx.send(()) {
                    log::error!("Failed to send toggle event: {}", e);
                }
            }
            ShortcutEvent::Released {
                tv_sec_hi: _,
                tv_sec_lo: _,
                tv_nsec: _,
            } => {
                log::debug!("Global shortcut released");
                // We trigger on press, not release
            }
            _ => {}
        }
    }
}

/// Spawn the hotkey listener in a background task
/// Returns the blocking task handle and a receiver that emits toggle events.
pub async fn spawn_hotkey_listener(
    config: HotkeyConfig,
) -> Result<(
    Arc<AtomicBool>,
    tokio::task::JoinHandle<()>,
    mpsc::UnboundedReceiver<()>,
)> {
    let (mut listener, toggle_rx) = HotkeyListener::new(&config)?;

    let running = Arc::new(AtomicBool::new(true));
    let running_handle = running.clone();

    // Spawn a blocking task to process events periodically
    let handle = tokio::task::spawn_blocking(move || {
        while running_handle.load(Ordering::Relaxed) {
            if let Err(e) = listener.process_events() {
                log::error!("Hotkey listener error: {}", e);
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(25));
        }
    });

    Ok((running, handle, toggle_rx))
}
