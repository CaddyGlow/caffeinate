use crate::config::settings::HotkeyConfig;
use crate::error::{CaffeinateError, Result};
use rustix::event::{PollFd, PollFlags, poll};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use tokio::sync::mpsc;
use wayland_client::protocol::wl_registry;
use wayland_client::{Connection, Dispatch, EventQueue, QueueHandle};
use wayland_protocols_hyprland::global_shortcuts::v1::client::{
    hyprland_global_shortcut_v1::{Event as ShortcutEvent, HyprlandGlobalShortcutV1},
    hyprland_global_shortcuts_manager_v1::HyprlandGlobalShortcutsManagerV1,
};

pub struct HotkeyListener {
    #[allow(dead_code)] // Connection must be kept alive for Wayland session
    connection: Connection,
    event_queue: EventQueue<AppData>,
    app_data: AppData,
    #[allow(dead_code)] // Shortcut handle must be kept alive
    shortcut: Option<HyprlandGlobalShortcutV1>,
}

#[derive(Clone)]
pub struct HotkeyControl {
    running: Arc<AtomicBool>,
}

impl HotkeyControl {
    pub fn stop(&self) {
        self.running.store(false, Ordering::Relaxed);
    }

    pub fn is_running(&self) -> bool {
        self.running.load(Ordering::Relaxed)
    }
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
                event_queue,
                app_data,
                shortcut: Some(shortcut),
            },
            toggle_rx,
        ))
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
    HotkeyControl,
    tokio::task::JoinHandle<()>,
    mpsc::UnboundedReceiver<()>,
)> {
    let (mut listener, toggle_rx) = HotkeyListener::new(&config)?;

    let running = Arc::new(AtomicBool::new(true));
    let control = HotkeyControl {
        running: running.clone(),
    };

    let control_for_thread = control.clone();

    let handle = tokio::task::spawn_blocking(move || {
        'outer: loop {
            if !control_for_thread.is_running() {
                break 'outer;
            }

            match listener
                .event_queue
                .dispatch_pending(&mut listener.app_data)
            {
                Ok(count) if count > 0 => {
                    log::trace!("Hotkey listener dispatched {count} pending events");
                }
                Ok(_) => {}
                Err(e) => {
                    log::error!("Hotkey listener error: {}", e);
                    break 'outer;
                }
            }

            if !control_for_thread.is_running() {
                break 'outer;
            }

            if let Err(e) = listener.event_queue.flush() {
                log::error!("Failed to flush hotkey queue: {}", e);
                break 'outer;
            }

            let guard = match listener.event_queue.prepare_read() {
                Some(g) => g,
                None => continue,
            };

            let fd = guard.connection_fd();
            let mut poll_buf = [PollFd::new(&fd, PollFlags::IN | PollFlags::ERR)];

            loop {
                if !control_for_thread.is_running() {
                    drop(guard);
                    break 'outer;
                }

                match poll(&mut poll_buf, 100) {
                    Ok(0) => continue,
                    Ok(_) => {
                        match guard.read() {
                            Ok(count) => {
                                if count > 0 {
                                    log::trace!(
                                        "Hotkey listener read {count} events from the Wayland socket"
                                    );
                                }
                            }
                            Err(e) => {
                                log::error!("Hotkey read error: {}", e);
                                break 'outer;
                            }
                        }

                        break;
                    }
                    Err(e) => {
                        log::error!("Polling Wayland socket for hotkey listener failed: {}", e);
                        break 'outer;
                    }
                }
            }
        }

        log::info!("Hotkey listener loop exited (running = false)");
    });

    Ok((control, handle, toggle_rx))
}
