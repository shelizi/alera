//! Local operator console. No admin HTTP routes or remote login privilege.
use super::{
    account_id, backup_schedule, database_path, optional_value, policy, role,
    storage::{DeviceRow, Overview, PrivateStore},
};
use crate::database::DatabaseDriver;
use anyhow::{ensure, Context};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    io::{self, BufRead, IsTerminal, Read, Write},
    net::SocketAddr,
    time::Duration,
};
use uuid::Uuid;

const PROBE_TIMEOUT: Duration = Duration::from_secs(2);

async fn health_probe(bind: SocketAddr, driver: DatabaseDriver) -> &'static str {
    if !bind.ip().is_loopback() || bind.port() == 0 {
        return "invalidLoopbackBind";
    }
    let result = async {
        let client = reqwest::Client::builder()
            .no_proxy()
            .redirect(reqwest::redirect::Policy::none())
            .timeout(PROBE_TIMEOUT)
            .build()?;
        let mut response = client.get(format!("http://{bind}/health")).send().await?;
        if response.status() != reqwest::StatusCode::OK {
            return Ok::<bool, anyhow::Error>(false);
        }
        let mut bytes = Vec::new();
        while let Some(chunk) = response.chunk().await? {
            if chunk.len() > 4096usize.saturating_sub(bytes.len()) {
                return Ok(false);
            }
            bytes.extend_from_slice(&chunk);
        }
        let parsed: Value = match serde_json::from_slice(&bytes) {
            Ok(value) => value,
            Err(_) => return Ok(false),
        };
        Ok(parsed["status"] == "ok" && parsed["storage"] == driver.as_str())
    };
    match tokio::time::timeout(PROBE_TIMEOUT, result).await {
        Ok(Ok(true)) => "healthyEndpoint",
        Ok(Ok(false)) => "unexpectedResponse",
        _ => "unreachable",
    }
}

pub(super) async fn status_report(
    driver: DatabaseDriver,
    overview: Overview,
    now: i64,
) -> anyhow::Result<Value> {
    let bind = optional_value("ALERA_BIND")?.unwrap_or_else(|| "127.0.0.1:6769".into());
    let address = bind.parse::<SocketAddr>().ok();
    let health = match bind.parse::<SocketAddr>() {
        Ok(bind) => health_probe(bind, driver).await,
        Err(_) => "invalidLoopbackBind",
    };
    let live =
        super::live_diagnostics::read_from_env(driver, address, chrono::Utc::now().timestamp());
    Ok(json!({
        "storage":driver.as_str(),
        "observedAt":now,
        "database":overview,
        "healthProbe":health,
        "healthProbeScope":"configuredLoopbackEndpointOnly",
        "liveWebSocketCount":live["liveWebSocketCount"],
        "liveRelay":live,
    }))
}

pub(super) async fn status<S: PrivateStore>(store: &S) -> anyhow::Result<Value> {
    let now = chrono::Utc::now().timestamp();
    status_report(store.driver(), store.overview(now).await?, now).await
}

pub(super) fn backups(driver: DatabaseDriver) -> anyhow::Result<Value> {
    if driver == DatabaseDriver::Sqlite {
        backup_schedule::inventory_from_env(&database_path()?)
    } else {
        super::postgres_backup::inventory_from_env()
    }
}

fn history_summary(driver: DatabaseDriver) -> Value {
    let report = super::live_diagnostics::history_from_env(driver, chrono::Utc::now().timestamp());
    json!({
        "state":report["state"],
        "sampleCount":report["samples"].as_array().map_or(0, Vec::len),
        "lastSampleAt":report["lastSampleAt"],
        "retentionSamples":report["retentionSamples"],
        "alerts":report["alerts"],
        "alertEvents":report["alertEvents"].as_array().map(|events|events.iter().take(10).collect::<Vec<_>>()),
    })
}

fn prompt<R: BufRead, W: Write>(
    reader: &mut R,
    output: &mut W,
    label: &str,
) -> anyhow::Result<Option<String>> {
    write!(output, "{label}")?;
    output.flush()?;
    let mut line = String::new();
    let read = reader.take(1025).read_line(&mut line)?;
    if read == 0 {
        return Ok(None);
    }
    ensure!(line.len() <= 1024, "operator input exceeds 1024 bytes");
    Ok(Some(line.trim().to_owned()))
}

fn selected_index(value: &str, len: usize) -> Option<usize> {
    value
        .parse::<usize>()
        .ok()?
        .checked_sub(1)
        .filter(|index| *index < len)
}

fn confirmed<R: BufRead, W: Write>(
    reader: &mut R,
    output: &mut W,
    phrase: &str,
) -> anyhow::Result<bool> {
    Ok(prompt(reader, output, &format!("Type {phrase} to confirm: "))?.as_deref() == Some(phrase))
}

fn result<W: Write>(output: &mut W, result: anyhow::Result<()>) -> anyhow::Result<()> {
    // Never print SQL/database errors, which can contain operator data.
    if result.is_ok() {
        writeln!(output, "Updated. Refresh to review current state.")?;
    } else {
        writeln!(
            output,
            "Operation failed or state changed. Refresh before retrying."
        )?;
    }
    Ok(())
}

fn print_json<W: Write>(output: &mut W, report: anyhow::Result<Value>) -> anyhow::Result<()> {
    match report {
        Ok(value) => writeln!(output, "{}", serde_json::to_string_pretty(&value)?)?,
        Err(_) => writeln!(
            output,
            "Unable to read current status. Check local configuration and retry."
        )?,
    }
    Ok(())
}

async fn device<S: PrivateStore, R: BufRead, W: Write>(
    store: &S,
    reader: &mut R,
    output: &mut W,
    account: Uuid,
    reviewed: &DeviceRow,
) -> anyhow::Result<()> {
    // Debug formatting escapes control characters in names supplied by clients.
    writeln!(
        output,
        "Account {account} / {:?} {:?}",
        reviewed.0, reviewed.1
    )?;
    writeln!(
        output,
        "Name: {:?}; relay: {}; MCP: {:?}",
        reviewed.2, reviewed.5, reviewed.6
    )?;
    writeln!(
        output,
        "Key version: {:?}; SHA-256: {}",
        reviewed.4,
        reviewed
            .3
            .as_ref()
            .map(|key| hex::encode(Sha256::digest(key)))
            .unwrap_or_else(|| "not registered".into())
    )?;
    if reviewed.7.is_some() {
        writeln!(output, "Device revoked; no policy change allowed.")?;
        return Ok(());
    }
    let Some(action) = prompt(
        reader,
        output,
        "Policy [off/relay/read/full], revoke [r], back [0]: ",
    )?
    else {
        return Ok(());
    };
    if action == "0" {
        return Ok(());
    }
    if action == "r" {
        if confirmed(reader, output, "REVOKE DEVICE")? {
            result(
                output,
                store
                    .revoke_device_checked(account, role(&reviewed.0)?, &reviewed.1)
                    .await,
            )?;
        }
        return Ok(());
    }
    let Ok((enabled, access)) = policy(&action) else {
        writeln!(output, "Invalid policy.")?;
        return Ok(());
    };
    if reviewed.0 == "mobile" && matches!(action.as_str(), "read" | "full") {
        writeln!(output, "Mobile devices cannot receive MCP policy.")?;
        return Ok(());
    }
    if reviewed.3.is_none() {
        writeln!(output, "Register the device key before changing policy.")?;
        return Ok(());
    }
    if confirmed(
        reader,
        output,
        if action == "full" {
            "APPROVE FULL"
        } else {
            "APPLY"
        },
    )? {
        result(
            output,
            store
                .set_reviewed_policy(account, reviewed, enabled, access)
                .await,
        )?;
    }
    Ok(())
}

async fn accounts<S: PrivateStore, R: BufRead, W: Write>(
    store: &S,
    reader: &mut R,
    output: &mut W,
) -> anyhow::Result<()> {
    let rows = store.accounts().await?;
    for (index, (id, email, revoked)) in rows.iter().enumerate() {
        writeln!(
            output,
            "{}. {:?} ({:?}) {}",
            index + 1,
            email,
            id,
            if revoked.is_some() {
                "[revoked]"
            } else {
                "[active]"
            }
        )?;
    }
    if rows.is_empty() {
        writeln!(
            output,
            "No accounts. Create one with private local-account-add or account-add."
        )?;
        return Ok(());
    }
    let Some(choice) = prompt(reader, output, "Select account (0 back): ")? else {
        return Ok(());
    };
    let Some(index) = selected_index(&choice, rows.len()) else {
        return Ok(());
    };
    let (id, email, revoked) = &rows[index];
    let account = account_id(id)?;
    writeln!(output, "Account {:?} ({account})", email)?;
    let devices = store.devices(account).await?;
    for (index, (kind, id, name, key, _, enabled, mcp, revoked)) in devices.iter().enumerate() {
        let state = if revoked.is_some() {
            "revoked"
        } else if key.is_none() {
            "no key"
        } else if *enabled {
            "enabled"
        } else {
            "pending/disabled"
        };
        writeln!(
            output,
            "{}. {:?} {:?} ({:?}) [{}; MCP {:?}]",
            index + 1,
            kind,
            name,
            id,
            state,
            mcp
        )?;
    }
    if revoked.is_some() {
        writeln!(output, "Account revoked; read-only view.")?;
        return Ok(());
    }
    let Some(choice) = prompt(
        reader,
        output,
        "Select device, revoke account [r], back [0]: ",
    )?
    else {
        return Ok(());
    };
    if choice == "r" {
        if confirmed(reader, output, "REVOKE ACCOUNT")? {
            let removed = store
                .change_account(None, account, crate::account_admin::AdminAction::Remove)
                .await;
            result(output, removed.map_err(Into::into))?;
        }
    } else if let Some(index) = selected_index(&choice, devices.len()) {
        device(store, reader, output, account, &devices[index]).await?;
    }
    Ok(())
}

async fn console<S: PrivateStore, R: BufRead, W: Write>(
    store: &S,
    reader: &mut R,
    output: &mut W,
) -> anyhow::Result<()> {
    loop {
        writeln!(
            output,
            "\nAlera private Relay management ({})",
            store.driver().as_str()
        )?;
        writeln!(
            output,
            "1. Status   2. Accounts and devices   3. Scheduled backups   4. History and alerts   0. Exit"
        )?;
        let Some(choice) = prompt(reader, output, "Select: ")? else {
            return Ok(());
        };
        match choice.as_str() {
            "0" => return Ok(()),
            "1" => print_json(output, status(store).await)?,
            "2" => accounts(store, reader, output)
                .await
                .context("read account/device view")?,
            "3" => print_json(output, backups(store.driver()))?,
            "4" => print_json(output, Ok(history_summary(store.driver())))?,
            _ => writeln!(output, "Invalid selection.")?,
        }
    }
}

pub(super) fn require_terminal() -> anyhow::Result<()> {
    ensure!(io::stdin().is_terminal() && io::stdout().is_terminal(),
        "private manage requires an interactive local terminal; use individual CLI commands for automation");
    Ok(())
}

pub(super) async fn run<S: PrivateStore>(store: &S) -> anyhow::Result<()> {
    require_terminal()?;
    console(store, &mut io::stdin().lock(), &mut io::stdout().lock()).await
}

#[cfg(test)]
#[path = "private_admin_console_tests.rs"]
mod tests;
