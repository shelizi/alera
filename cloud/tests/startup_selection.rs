//! The binary must reject unsupported mode/driver pairs before opening any DB.
use std::process::Command;

#[allow(clippy::disallowed_methods, clippy::expect_used)] // Starts the built binary for the tests.
fn run(mode: Option<&str>, driver: Option<&str>, args: &[&str]) -> std::process::Output {
    let mut command = Command::new(env!("CARGO_BIN_EXE_alera-cloud"));
    command
        .env_remove("ALERA_DEPLOYMENT_MODE")
        .env_remove("DATABASE_DRIVER")
        .env_remove("DATABASE_URL")
        .env_remove("DATABASE_URL_FILE")
        .env_remove("ALERA_SQLITE_PATH");
    if let Some(mode) = mode {
        command.env("ALERA_DEPLOYMENT_MODE", mode);
    }
    if let Some(driver) = driver {
        command.env("DATABASE_DRIVER", driver);
    }
    command.args(args).output().expect("run cloud binary")
}
#[test]
fn unsupported_modes_fail_before_opening_storage() {
    for (mode, driver, args, message) in [
        (
            "hosted",
            "sqlite",
            &[][..],
            "hosted SQLite adapter is not supported",
        ),
        (
            "hosted",
            "postgres",
            &["private", "help"][..],
            "private commands cannot run in hosted",
        ),
    ] {
        let result = run(Some(mode), Some(driver), args);
        assert!(!result.status.success());
        let error = String::from_utf8_lossy(&result.stderr);
        assert!(error.contains(message), "{error}");
        assert!(!error.contains("DATABASE_URL is required"), "{error}");
    }
}
#[test]
fn old_and_explicit_private_help_work_without_database() {
    for (mode, driver) in [
        (None, None),
        (Some("private"), Some("sqlite")),
        (Some("private"), Some("postgres")),
    ] {
        let result = run(mode, driver, &["private", "help"]);
        assert!(result.status.success());
        assert!(String::from_utf8_lossy(&result.stdout).contains("local-account-add"));
    }
}

#[test]
fn private_postgres_requires_its_own_connection_config() {
    let result = run(Some("private"), Some("postgres"), &["private", "init"]);
    assert!(!result.status.success());
    assert!(String::from_utf8_lossy(&result.stderr)
        .contains("DATABASE_URL or DATABASE_URL_FILE is required"));
}

#[tokio::test]
#[ignore = "requires disposable PostgreSQL cluster and empty alera_private_cli and alera_private_occupied databases"]
#[allow(clippy::disallowed_methods)] // The test starts the built binary.
async fn private_postgres_binary_init_admin_serve_and_revocation() -> anyhow::Result<()> {
    use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
    use serde_json::{json, Value};
    use std::{
        io::Write,
        process::{Child, Stdio},
        time::Duration,
    };
    use url::Url;
    struct ChildGuard(Child);
    impl Drop for ChildGuard {
        fn drop(&mut self) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }
    let mut url = Url::parse(&std::env::var("PRIVATE_TEST_DATABASE_URL")?)?;
    url.set_path("alera_private_cli");
    let dir = tempfile::tempdir()?;
    let url_file = dir.path().join("postgres-url");
    std::fs::write(&url_file, url.as_str())?;
    let make = || {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_alera-cloud"));
        cmd.env("ALERA_DEPLOYMENT_MODE", "private")
            .env("DATABASE_DRIVER", "postgres")
            .env_remove("DATABASE_URL")
            .env_remove("ALERA_SQLITE_PATH")
            .env("DATABASE_URL_FILE", &url_file)
            .env_remove("ALERA_GOOGLE_CLIENT_ID")
            .env_remove("ALERA_GOOGLE_CLIENT_SECRET")
            .env_remove("ALERA_GOOGLE_CLIENT_SECRET_FILE")
            .env_remove("ALERA_GITHUB_CLIENT_ID")
            .env_remove("ALERA_GITHUB_CLIENT_SECRET")
            .env_remove("ALERA_GITHUB_CLIENT_SECRET_FILE");
        cmd
    };
    let checked = |out: std::process::Output| -> anyhow::Result<Vec<u8>> {
        anyhow::ensure!(
            out.status.success(),
            "CLI command failed: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        Ok(out.stdout)
    };
    assert!(!make()
        .args(["private", "accounts"])
        .output()?
        .status
        .success());
    checked(make().args(["private", "init"]).output()?)?;
    assert!(!make().args(["private", "init"]).output()?.status.success());
    let mut child = make()
        .args(["private", "local-account-add", "cli-owner@example.test"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
    child
        .stdin
        .take()
        .unwrap()
        .write_all(b"fixture password for cli\n")?;
    let provision: Value = serde_json::from_slice(&checked(child.wait_with_output()?)?)?;
    let account = provision["accountId"].as_str().unwrap();
    let accounts: Value =
        serde_json::from_slice(&checked(make().args(["private", "accounts"]).output()?)?)?;
    assert_eq!(accounts[0]["id"], account);
    assert_eq!(accounts[0]["email"], "cli-owner@example.test");
    let listener = std::net::TcpListener::bind("127.0.0.1:0")?;
    let address = listener.local_addr()?;
    drop(listener);
    let origin = format!("http://{address}");
    let mut server = make();
    server
        .env("ALERA_BIND", address.to_string())
        .env("ALERA_PUBLIC_BASE_URL", &origin)
        .env_remove("ALERA_ISSUER")
        .env("ALERA_SIGNING_KEY_ID", "cli-fixture")
        .env(
            "ALERA_SIGNING_SEED_B64URL",
            URL_SAFE_NO_PAD.encode([13u8; 32]),
        )
        .env_remove("ALERA_SIGNING_SEED_B64URL_FILE")
        .env("ALERA_PRIVATE_PROXY_SOURCE", "direct");
    // No command argument: explicit private + PostgreSQL selects private serve.
    let mut server = ChildGuard(
        server
            .stdout(Stdio::null())
            .stderr(Stdio::inherit())
            .spawn()?,
    );
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(5))
        .build()?;
    let health = tokio::time::timeout(Duration::from_secs(15), async {
        loop {
            if let Some(status) = server.0.try_wait()? {
                anyhow::bail!("private server exited: {status}")
            }
            if let Ok(response) = client.get(format!("{origin}/health")).send().await {
                if response.status().is_success() {
                    return Ok::<Value, anyhow::Error>(response.json().await?);
                }
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    })
    .await??;
    assert_eq!(health["storage"], "postgres");
    let tokens: Value = client
        .post(format!("{origin}/v1/auth/local/login"))
        .json(&json!({
            "login":"cli-owner@example.test","password":"fixture password for cli",
            "clientId":"cli-runtime","clientKind":"runtime","deviceName":"CLI fixture"
        }))
        .send()
        .await?
        .error_for_status()?
        .json()
        .await?;
    let token = tokens["accessToken"].as_str().unwrap();
    let key = URL_SAFE_NO_PAD.encode([2u8; 32]);
    client
        .post(format!("{origin}/v1/relay/identity"))
        .bearer_auth(token)
        .json(&json!({"publicKey":key,"keyVersion":1}))
        .send()
        .await?
        .error_for_status()?;
    let devices: Value = serde_json::from_slice(&checked(
        make().args(["private", "devices", account]).output()?,
    )?)?;
    // Registering its key approves the first desktop.
    assert_eq!(devices[0]["relayEnabled"], true);
    checked(
        make()
            .args([
                "private",
                "device-policy",
                account,
                "runtime",
                "cli-runtime",
                "relay",
            ])
            .output()?,
    )?;
    client
        .post(format!("{origin}/v1/relay/grants"))
        .bearer_auth(token)
        .json(&json!({"runtimeId":"cli-runtime"}))
        .send()
        .await?
        .error_for_status()?;
    checked(
        make()
            .args(["private", "account-revoke", account])
            .output()?,
    )?;
    assert_eq!(
        client
            .get(format!("{origin}/v1/account"))
            .bearer_auth(token)
            .send()
            .await?
            .status(),
        401
    );
    drop(server);

    // A populated hosted database must never be adopted by private init.
    url.set_path("alera_private_occupied");
    let pool = sqlx::postgres::PgPoolOptions::new()
        .max_connections(2)
        .connect(url.as_str())
        .await?;
    sqlx::migrate!("./migrations").run(&pool).await?;
    alera_cloud::database::require_hosted_postgres(&pool).await?;
    std::fs::write(&url_file, url.as_str())?;
    assert!(!make().args(["private", "init"]).output()?.status.success());
    assert!(!make()
        .args(["private", "accounts"])
        .output()?
        .status
        .success());
    let exists: bool = sqlx::query_scalar("SELECT to_regnamespace('alera_private') IS NOT NULL")
        .fetch_one(&pool)
        .await?;
    assert!(!exists);
    pool.close().await;
    Ok(())
}

#[test]
fn migration_cli_rejects_unconfirmed_or_wrong_direction() {
    for (driver, args) in [
        (
            "postgres",
            &["private", "migrate-from-sqlite", "unused.sqlite"][..],
        ),
        (
            "sqlite",
            &[
                "private",
                "migrate-from-sqlite",
                "unused.sqlite",
                "confirm-offline",
            ][..],
        ),
        (
            "postgres",
            &["private", "migrate-from-postgres", "confirm-offline"][..],
        ),
    ] {
        let out = run(Some("private"), Some(driver), args);
        assert!(!out.status.success());
        let error = String::from_utf8_lossy(&out.stderr);
        assert!(
            error.contains("migration requires dry-run")
                || error.contains("migration direction must match"),
            "{error}"
        );
    }
}
#[test]
#[ignore = "requires disposable PostgreSQL cluster and empty alera_private_migrate_cli database"]
#[allow(clippy::disallowed_methods)] // The test starts the built binary.
fn migration_cli_roundtrip_with_secret_file() -> anyhow::Result<()> {
    use serde_json::Value;
    use url::Url;
    let dir = tempfile::tempdir()?;
    let from = dir.path().join("source.sqlite");
    let to = dir.path().join("destination.sqlite");
    let secret = dir.path().join("postgres-url");
    let mut url = Url::parse(&std::env::var("PRIVATE_TEST_DATABASE_URL")?)?;
    url.set_path("alera_private_migrate_cli");
    std::fs::write(&secret, url.as_str())?;
    let base = || {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_alera-cloud"));
        cmd.env("ALERA_DEPLOYMENT_MODE", "private")
            .env_remove("DATABASE_URL")
            .env_remove("DATABASE_URL_FILE")
            .env_remove("ALERA_SQLITE_PATH")
            .env_remove("ALERA_MIGRATION_SOURCE_POSTGRES_URL")
            .env_remove("ALERA_MIGRATION_SOURCE_POSTGRES_URL_FILE");
        cmd
    };
    let sqlite = |path: &std::path::Path| {
        let mut cmd = base();
        cmd.env("DATABASE_DRIVER", "sqlite")
            .env("ALERA_SQLITE_PATH", path);
        cmd
    };
    let pg = || {
        let mut cmd = base();
        cmd.env("DATABASE_DRIVER", "postgres")
            .env("DATABASE_URL_FILE", &secret);
        cmd
    };
    let checked = |out: std::process::Output| -> anyhow::Result<Vec<u8>> {
        anyhow::ensure!(
            out.status.success(),
            "migration CLI failed: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        Ok(out.stdout)
    };
    checked(sqlite(&from).args(["private", "init"]).output()?)?;
    checked(
        sqlite(&from)
            .args([
                "private",
                "account-add",
                "cli-migration@example.test",
                "google",
                "fixture-subject",
            ])
            .output()?,
    )?;
    let original: Value = serde_json::from_slice(&checked(
        sqlite(&from).args(["private", "accounts"]).output()?,
    )?)?;
    checked(pg().args(["private", "init"]).output()?)?;
    let preview: Value = serde_json::from_slice(&checked(
        pg().args(["private", "migrate-from-sqlite"])
            .arg(&from)
            .arg("dry-run")
            .output()?,
    )?)?;
    assert_eq!(preview["dryRun"], true);
    assert_eq!(preview["rows"]["accounts"], 1);
    assert_eq!(preview["requiresSignIn"], true);
    let empty: Value =
        serde_json::from_slice(&checked(pg().args(["private", "accounts"]).output()?)?)?;
    assert_eq!(empty, serde_json::json!([]));
    checked(
        pg().args(["private", "migrate-from-sqlite"])
            .arg(&from)
            .arg("confirm-offline")
            .output()?,
    )?;
    let imported: Value =
        serde_json::from_slice(&checked(pg().args(["private", "accounts"]).output()?)?)?;
    assert_eq!(original, imported);
    checked(sqlite(&to).args(["private", "init"]).output()?)?;
    let reverse = || {
        let mut cmd = sqlite(&to);
        cmd.env("ALERA_MIGRATION_SOURCE_POSTGRES_URL_FILE", &secret);
        cmd
    };
    checked(
        reverse()
            .args(["private", "migrate-from-postgres", "dry-run"])
            .output()?,
    )?;
    checked(
        reverse()
            .args(["private", "migrate-from-postgres", "confirm-offline"])
            .output()?,
    )?;
    let restored: Value = serde_json::from_slice(&checked(
        sqlite(&to).args(["private", "accounts"]).output()?,
    )?)?;
    assert_eq!(restored, original);
    assert!(!reverse()
        .args(["private", "migrate-from-postgres", "confirm-offline"])
        .output()?
        .status
        .success());
    Ok(())
}
