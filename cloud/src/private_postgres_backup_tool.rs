//! Fixed PostgreSQL client adapter. No shell, arbitrary argv, or database URL
//! is exposed to the browser, process arguments or logs.
use super::{live_diagnostics, optional_value};
use anyhow::{ensure, Context};
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File, OpenOptions},
    io::{Read, Write},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    time::{Duration, Instant},
};
use url::Url;

const TIMEOUT: Duration = Duration::from_secs(600);
pub(super) struct Connection {
    host: String,
    port: String,
    user: String,
    database: String,
    pass: String,
    sslmode: String,
}
fn decode(value: &str) -> anyhow::Result<String> {
    let mut bytes = Vec::with_capacity(value.len());
    let mut iter = value.bytes();
    while let Some(b) = iter.next() {
        if b == b'%' {
            let a = iter
                .next()
                .and_then(|b| (b as char).to_digit(16))
                .context("invalid URL escape")?;
            let b = iter
                .next()
                .and_then(|b| (b as char).to_digit(16))
                .context("invalid URL escape")?;
            bytes.push((a * 16 + b) as u8);
        } else {
            bytes.push(b);
        }
    }
    let value = String::from_utf8(bytes)?;
    ensure!(
        !value.chars().any(char::is_control),
        "invalid database locator"
    );
    Ok(value)
}
fn identifier(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 128
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"_.-".contains(&b))
}
impl Connection {
    pub(super) fn parse(value: &str) -> anyhow::Result<Self> {
        let url =
            Url::parse(value).map_err(|_| anyhow::anyhow!("invalid PostgreSQL backup locator"))?;
        ensure!(
            matches!(url.scheme(), "postgres" | "postgresql") && url.fragment().is_none(),
            "invalid PostgreSQL backup locator"
        );
        let host = url
            .host_str()
            .context("explicit PostgreSQL host required")?
            .trim_matches(['[', ']'])
            .to_owned();
        ensure!(
            !host.is_empty()
                && host
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b".-_:".contains(&b)),
            "unsupported PostgreSQL host"
        );
        let user = decode(url.username())?;
        let database = decode(url.path().strip_prefix('/').unwrap_or_default())?;
        ensure!(
            identifier(&user) && identifier(&database),
            "automatic backup requires explicit simple database and role names"
        );
        let pass = decode(
            url.password()
                .context("password-authenticated backup connection required")?,
        )?;
        ensure!(!pass.is_empty(), "backup connection password missing");
        let mut sslmode = "prefer".to_owned();
        let mut seen = false;
        for (k, v) in url.query_pairs() {
            ensure!(
                k == "sslmode"
                    && !seen
                    && matches!(
                        v.as_ref(),
                        "disable" | "allow" | "prefer" | "require" | "verify-ca" | "verify-full"
                    ),
                "unsupported automatic backup connection option; use manual operator backup"
            );
            seen = true;
            sslmode = v.into_owned();
        }
        Ok(Self {
            host,
            port: url.port().unwrap_or(5432).to_string(),
            user,
            database,
            pass,
            sslmode,
        })
    }
    pub(super) fn identity(&self) -> String {
        let mut hash = Sha256::new();
        for part in [&self.host, &self.port, &self.user, &self.database] {
            hash.update(part.as_bytes());
            hash.update([0]);
        }
        hex::encode(hash.finalize())
    }
    pub(super) fn database(&self) -> &str {
        &self.database
    }
    fn configure(&self, command: &mut Command, passfile: &Path) {
        clean_env(command);
        command
            .env("PGHOST", &self.host)
            .env("PGPORT", &self.port)
            .env("PGUSER", &self.user)
            .env("PGDATABASE", &self.database)
            .env("PGSSLMODE", &self.sslmode)
            .env("PGCONNECT_TIMEOUT", "10")
            .env("PGPASSFILE", passfile);
    }
    fn passfile(&self, dir: &Path) -> anyhow::Result<tempfile::NamedTempFile> {
        let escape = |s: &str| s.replace('\\', "\\\\").replace(':', "\\:");
        let mut file = tempfile::NamedTempFile::new_in(dir)?;
        writeln!(
            file,
            "{}:{}:{}:{}:{}",
            escape(&self.host),
            self.port,
            escape(&self.database),
            escape(&self.user),
            escape(&self.pass)
        )?;
        file.as_file().sync_all()?;
        Ok(file)
    }
}
fn clean_env(command: &mut Command) {
    for (key, _) in std::env::vars_os() {
        let name = key.to_string_lossy().to_ascii_uppercase();
        if name.starts_with("PG")
            || name.starts_with("ALERA_")
            || matches!(name.as_str(), "DATABASE_URL" | "DATABASE_URL_FILE")
        {
            command.env_remove(key);
        }
    }
    command.stdin(Stdio::null()).stderr(Stdio::null());
}
fn wait(mut command: Command, output: Option<(&Path, u64)>) -> anyhow::Result<()> {
    let mut child = command
        .spawn()
        .map_err(|_| anyhow::anyhow!("PostgreSQL client could not start"))?;
    let start = Instant::now();
    loop {
        if let Some(status) = child.try_wait()? {
            ensure!(status.success(), "PostgreSQL client failed");
            if let Some((path, limit)) = output {
                ensure!(
                    fs::metadata(path)?.len() <= limit,
                    "PostgreSQL archive exceeds capacity"
                );
            }
            return Ok(());
        }
        let too_large = match output {
            Some((path, limit)) => fs::metadata(path).map(|m| m.len() > limit).unwrap_or(true),
            None => false,
        };
        if too_large || start.elapsed() >= TIMEOUT {
            let _ = child.kill();
            let _ = child.wait();
            anyhow::bail!("PostgreSQL client timeout or archive capacity exceeded");
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}
pub(super) struct Tools {
    dump: PathBuf,
    restore: PathBuf,
}
impl Tools {
    pub(super) fn from_env() -> anyhow::Result<Self> {
        let path = PathBuf::from(
            optional_value("ALERA_POSTGRES_BACKUP_BIN_DIR")?
                .context("PostgreSQL backup client directory required")?,
        );
        ensure!(
            path.is_absolute(),
            "PostgreSQL backup client directory must be absolute"
        );
        let exe = |name: &str| -> anyhow::Result<PathBuf> {
            let path = path.join(format!("{name}{}", std::env::consts::EXE_SUFFIX));
            let path = fs::canonicalize(path)?;
            ensure!(path.is_file(), "PostgreSQL backup client missing");
            Ok(path)
        };
        Ok(Self {
            dump: exe("pg_dump")?,
            restore: exe("pg_restore")?,
        })
    }
    pub(super) fn dump(
        &self,
        source: &Connection,
        dir: &Path,
        path: &Path,
        max: u64,
    ) -> anyhow::Result<()> {
        let passfile = source.passfile(dir)?;
        let mut opts = OpenOptions::new();
        opts.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            opts.mode(0o600);
        }
        let file = opts.open(path)?;
        #[allow(clippy::disallowed_methods)] // Runs the configured PostgreSQL client program.
        let mut command = Command::new(&self.dump);
        source.configure(&mut command, passfile.path());
        command
            .args([
                "--format=custom",
                "--schema=alera_private",
                "--strict-names",
                "--no-owner",
                "--no-privileges",
                "--no-password",
                "--lock-wait-timeout=10s",
            ])
            .stdout(Stdio::from(file));
        wait(command, Some((path, max)))?;
        OpenOptions::new().write(true).open(path)?.sync_all()?;
        Ok(())
    }
    pub(super) fn verify(&self, path: &Path) -> anyhow::Result<()> {
        live_diagnostics::regular_file(path)?;
        #[allow(clippy::disallowed_methods)] // Runs the configured PostgreSQL client program.
        let mut command = Command::new(&self.restore);
        clean_env(&mut command);
        // Decode the complete archive to SQL, discard stdout. This checks
        // readable archive payload, not execution against a restored database.
        command
            .args(["--file=-", "--no-owner", "--no-privileges"])
            .arg(path)
            .stdout(Stdio::null());
        wait(command, None)
    }
    pub(super) fn restore_candidate(
        &self,
        target: &Connection,
        dir: &Path,
        path: &Path,
    ) -> anyhow::Result<()> {
        live_diagnostics::regular_file(path)?;
        let passfile = target.passfile(dir)?;
        #[allow(clippy::disallowed_methods)] // Runs the configured PostgreSQL client program.
        let mut command = Command::new(&self.restore);
        target.configure(&mut command, passfile.path());
        // No --clean, --create, arbitrary SQL or role override. The caller
        // checks the separately provisioned empty database before execution.
        command
            .args([
                "--single-transaction",
                "--exit-on-error",
                "--no-owner",
                "--no-privileges",
                "--no-password",
            ])
            .arg(format!("--dbname={}", target.database()))
            .arg(path)
            .stdout(Stdio::null());
        wait(command, None)
    }
}
pub(super) fn digest(path: &Path, max: u64) -> anyhow::Result<(u64, String)> {
    live_diagnostics::regular_file(path)?;
    let mut file = File::open(path)?;
    let mut hash = Sha256::new();
    let mut total = 0u64;
    let mut bytes = [0u8; 65536];
    loop {
        let n = file.read(&mut bytes)?;
        if n == 0 {
            break;
        }
        total = total
            .checked_add(n as u64)
            .context("archive size overflow")?;
        ensure!(total <= max, "archive exceeds capacity");
        hash.update(&bytes[..n]);
    }
    ensure!(total > 0, "empty PostgreSQL archive");
    Ok((total, hex::encode(hash.finalize())))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn locator_is_stable_across_password_rotation_and_rejects_overrides() {
        let a = Connection::parse("postgres://qa:a%3Ab%5Cc@localhost/db?sslmode=require").unwrap();
        assert_eq!(a.pass, "a:b\\c");
        assert_eq!(
            a.identity(),
            Connection::parse("postgres://qa:other@localhost/db")
                .unwrap()
                .identity()
        );
        assert_ne!(
            a.identity(),
            Connection::parse("postgres://qa:other@localhost/db2")
                .unwrap()
                .identity()
        );
        assert!(Connection::parse("postgres://qa:pw@localhost/db?host=other").is_err());
        assert!(Connection::parse("postgres://qa:pw@localhost/db%3Dother").is_err());
    }
}
