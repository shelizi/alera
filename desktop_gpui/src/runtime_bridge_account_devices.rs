//! Devices of the private cloud account, asked over the native RPC bridge.
use super::RuntimeCliBridge;
use serde_json::{json, Value};
use std::io::{self, ErrorKind};

impl RuntimeCliBridge {
    /// The devices of the account, or `None` while no private cloud account is
    /// in use. Only the list itself asks the server.
    pub fn account_devices(&self) -> io::Result<Option<Value>> {
        let status = self.account_call("account.status", json!({}))?;
        if status["connected"] != true || status["privateCloudEnabled"] != true {
            return Ok(None);
        }
        self.account_call("account.devices.list", json!({}))
            .map(Some)
    }

    /// `change` is what `AccountDevice::change` made from the reviewed device.
    pub fn change_account_device(&self, change: Value) -> io::Result<()> {
        self.account_call("account.devices.change", change)
            .map(drop)
    }

    /// Accounts of the private server, for its administrators.
    pub fn admin_accounts(&self) -> io::Result<Option<Value>> {
        let status = self.account_call("account.status", json!({}))?;
        if status["connected"] != true || status["privateCloudEnabled"] != true {
            return Ok(None);
        }
        self.account_call("account.admin.list", json!({}))
            .map(Some)
    }

    pub fn change_admin_account(&self, change: Value) -> io::Result<()> {
        self.account_call("account.admin.change", change).map(drop)
    }

    fn account_call(&self, method: &str, payload: Value) -> io::Result<Value> {
        if !self.has_control_file() {
            return Err(io::Error::new(
                ErrorKind::NotConnected,
                "Classic Runtime Host is not running",
            ));
        }
        self.rpc_client
            .request(method, payload)
            .map_err(|error| error.into_io())
    }
}
