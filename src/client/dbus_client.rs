/// D-Bus client wrapper for communicating with the daemon
use crate::error::{CaffeinateError, Result};
use crate::protocol::{CaffeinateDaemonProxyProxy, DaemonStatus};
use zbus::Connection;

/// Async D-Bus client
#[derive(Clone)]
pub struct DbusClient {
    proxy: CaffeinateDaemonProxyProxy<'static>,
}

impl DbusClient {
    /// Connect to the daemon
    pub async fn connect() -> Result<Self> {
        let connection = Connection::session()
            .await
            .map_err(|_| CaffeinateError::DbusSessionBus)?;

        let proxy = CaffeinateDaemonProxyProxy::new(&connection)
            .await
            .map_err(|e| {
                log::error!("Failed to create D-Bus proxy: {}", e);
                map_dbus_error(e)
            })?;

        Ok(Self { proxy })
    }

    /// Enable the idle inhibitor
    pub async fn enable(&self) -> Result<()> {
        self.proxy.enable().await.map_err(|e| {
            log::error!("Failed to enable inhibitor: {}", e);
            map_dbus_error(e)
        })?;
        Ok(())
    }

    /// Disable the idle inhibitor
    pub async fn disable(&self) -> Result<()> {
        self.proxy.disable().await.map_err(|e| {
            log::error!("Failed to disable inhibitor: {}", e);
            map_dbus_error(e)
        })?;
        Ok(())
    }

    /// Toggle the idle inhibitor
    pub async fn toggle(&self) -> Result<bool> {
        self.proxy.toggle().await.map_err(|e| {
            log::error!("Failed to toggle inhibitor: {}", e);
            map_dbus_error(e)
        })
    }

    /// Get the current daemon status
    pub async fn get_status(&self) -> Result<DaemonStatus> {
        self.proxy.get_status().await.map_err(|e| {
            log::error!("Failed to get status: {}", e);
            map_dbus_error(e)
        })
    }

    /// Set the auto-disable timeout in minutes
    pub async fn set_timeout(&self, minutes: u64) -> Result<()> {
        self.proxy.set_timeout(minutes).await.map_err(|e| {
            log::error!("Failed to set timeout: {}", e);
            map_dbus_error(e)
        })?;
        Ok(())
    }

    /// Get the active property
    pub async fn active(&self) -> Result<bool> {
        self.proxy.active().await.map_err(|e| {
            log::error!("Failed to get active property: {}", e);
            map_dbus_error(e)
        })
    }

    /// Get the timeout property
    pub async fn timeout(&self) -> Result<u64> {
        self.proxy.timeout().await.map_err(|e| {
            log::error!("Failed to get timeout property: {}", e);
            map_dbus_error(e)
        })
    }

    /// Get a reference to the underlying proxy for signal subscription
    pub fn proxy(&self) -> &CaffeinateDaemonProxyProxy<'static> {
        &self.proxy
    }
}

fn map_dbus_error(error: zbus::Error) -> CaffeinateError {
    if let zbus::Error::FDO(fdo_error) = &error {
        return match fdo_error.as_ref() {
            zbus::fdo::Error::ServiceUnknown(_) | zbus::fdo::Error::NameHasNoOwner(_) => {
                CaffeinateError::DaemonNotRunning
            }
            other => CaffeinateError::DbusService(other.clone()),
        };
    }

    CaffeinateError::DbusConnection(error)
}
