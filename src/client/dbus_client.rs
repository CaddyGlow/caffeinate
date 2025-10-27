/// D-Bus client wrapper for communicating with the daemon

use crate::error::{CaffeinateError, Result};
use crate::protocol::{CaffeinateDaemonProxyProxy, ConfigUpdate, DaemonStatus};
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
                CaffeinateError::DaemonNotRunning
            })?;

        Ok(Self { proxy })
    }

    /// Enable the idle inhibitor
    pub async fn enable(&self) -> Result<()> {
        self.proxy
            .enable()
            .await
            .map_err(|e| {
                log::error!("Failed to enable inhibitor: {}", e);
                CaffeinateError::DaemonNotRunning
            })?;
        Ok(())
    }

    /// Disable the idle inhibitor
    pub async fn disable(&self) -> Result<()> {
        self.proxy
            .disable()
            .await
            .map_err(|e| {
                log::error!("Failed to disable inhibitor: {}", e);
                CaffeinateError::DaemonNotRunning
            })?;
        Ok(())
    }

    /// Toggle the idle inhibitor
    pub async fn toggle(&self) -> Result<bool> {
        self.proxy
            .toggle()
            .await
            .map_err(|e| {
                log::error!("Failed to toggle inhibitor: {}", e);
                CaffeinateError::DaemonNotRunning
            })
    }

    /// Get the current daemon status
    pub async fn get_status(&self) -> Result<DaemonStatus> {
        self.proxy
            .get_status()
            .await
            .map_err(|e| {
                log::error!("Failed to get status: {}", e);
                CaffeinateError::DaemonNotRunning
            })
    }

    /// Set the auto-disable timeout in minutes
    pub async fn set_timeout(&self, minutes: u64) -> Result<()> {
        self.proxy
            .set_timeout(minutes)
            .await
            .map_err(|e| {
                log::error!("Failed to set timeout: {}", e);
                CaffeinateError::DaemonNotRunning
            })?;
        Ok(())
    }

    /// Update configuration settings
    pub async fn update_config(&self, update: ConfigUpdate) -> Result<()> {
        self.proxy
            .update_config(update)
            .await
            .map_err(|e| {
                log::error!("Failed to update config: {}", e);
                CaffeinateError::DaemonNotRunning
            })?;
        Ok(())
    }

    /// Get the active property
    pub async fn active(&self) -> Result<bool> {
        self.proxy
            .active()
            .await
            .map_err(|e| {
                log::error!("Failed to get active property: {}", e);
                CaffeinateError::DaemonNotRunning
            })
    }

    /// Get the timeout property
    pub async fn timeout(&self) -> Result<u64> {
        self.proxy
            .timeout()
            .await
            .map_err(|e| {
                log::error!("Failed to get timeout property: {}", e);
                CaffeinateError::DaemonNotRunning
            })
    }

    /// Get a reference to the underlying proxy for signal subscription
    pub fn proxy(&self) -> &CaffeinateDaemonProxyProxy<'static> {
        &self.proxy
    }
}
