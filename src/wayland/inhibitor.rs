use wayland_client::protocol::{wl_compositor::WlCompositor, wl_registry, wl_surface::WlSurface};
use wayland_client::{Connection, Dispatch, QueueHandle};
use wayland_protocols::wp::idle_inhibit::zv1::client::{
    zwp_idle_inhibit_manager_v1::ZwpIdleInhibitManagerV1, 
    zwp_idle_inhibitor_v1::ZwpIdleInhibitorV1,
};
use crate::error::{CaffeinateError, Result};

pub struct WaylandInhibitor {
    #[allow(dead_code)] // Connection must be kept alive for Wayland session
    connection: Connection,
    app_data: AppData,
    queue_handle: QueueHandle<AppData>,
}

#[derive(Debug)]
struct AppData {
    idle_inhibit_manager: Option<ZwpIdleInhibitManagerV1>,
    compositor: Option<WlCompositor>,
    inhibitor: Option<ZwpIdleInhibitorV1>,
    surface: Option<WlSurface>,
}

impl WaylandInhibitor {
    pub fn new() -> Result<Self> {
        let connection = Connection::connect_to_env()
            .map_err(CaffeinateError::WaylandConnection)?;
        
        let display = connection.display();
        let mut event_queue = connection.new_event_queue();
        let queue_handle = event_queue.handle();

        let mut app_data = AppData {
            idle_inhibit_manager: None,
            compositor: None,
            inhibitor: None,
            surface: None,
        };

        let _registry = display.get_registry(&queue_handle, ());
        event_queue.roundtrip(&mut app_data)
            .map_err(|_| CaffeinateError::WaylandConnection(
                wayland_client::ConnectError::NoCompositor
            ))?;

        if app_data.idle_inhibit_manager.is_none() {
            return Err(CaffeinateError::UnsupportedProtocol);
        }

        Ok(Self {
            connection,
            app_data,
            queue_handle,
        })
    }

    pub fn toggle_inhibitor(&mut self) -> Result<bool> {
        if self.app_data.inhibitor.is_some() {
            self.disable_inhibitor();
            Ok(false)
        } else {
            self.enable_inhibitor()?;
            Ok(true)
        }
    }

    pub fn enable_inhibitor(&mut self) -> Result<()> {
        let (manager, compositor) = match (
            &self.app_data.idle_inhibit_manager,
            &self.app_data.compositor,
        ) {
            (Some(m), Some(c)) => (m, c),
            _ => return Err(CaffeinateError::UnsupportedProtocol),
        };

        let surface = compositor.create_surface(&self.queue_handle, ());
        let inhibitor = manager.create_inhibitor(&surface, &self.queue_handle, ());

        self.app_data.surface = Some(surface);
        self.app_data.inhibitor = Some(inhibitor);
        Ok(())
    }

    pub fn disable_inhibitor(&mut self) {
        if let Some(inhibitor) = self.app_data.inhibitor.take() {
            inhibitor.destroy();
        }
        if let Some(surface) = self.app_data.surface.take() {
            surface.destroy();
        }
    }
}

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
            match &interface[..] {
                "zwp_idle_inhibit_manager_v1" => {
                    let manager =
                        registry.bind::<ZwpIdleInhibitManagerV1, _, _>(name, version, qh, ());
                    state.idle_inhibit_manager = Some(manager);
                }
                "wl_compositor" => {
                    let compositor = registry.bind::<WlCompositor, _, _>(name, version, qh, ());
                    state.compositor = Some(compositor);
                }
                _ => {}
            }
        }
    }
}

impl Dispatch<ZwpIdleInhibitManagerV1, ()> for AppData {
    fn event(
        _: &mut Self,
        _: &ZwpIdleInhibitManagerV1,
        _: <ZwpIdleInhibitManagerV1 as wayland_client::Proxy>::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<ZwpIdleInhibitorV1, ()> for AppData {
    fn event(
        _: &mut Self,
        _: &ZwpIdleInhibitorV1,
        _: <ZwpIdleInhibitorV1 as wayland_client::Proxy>::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<WlCompositor, ()> for AppData {
    fn event(
        _: &mut Self,
        _: &WlCompositor,
        _: <WlCompositor as wayland_client::Proxy>::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<WlSurface, ()> for AppData {
    fn event(
        _: &mut Self,
        _: &WlSurface,
        _: <WlSurface as wayland_client::Proxy>::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

