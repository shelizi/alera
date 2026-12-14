//! Private SQLite migration compatibility for reviewed historical line endings.
//! Never update the migration ledger or ignore SQLx's checksum validation.
use anyhow::{ensure, Context};
#[cfg(test)]
use sha2::{Digest, Sha384};
use sqlx::{
    migrate::{Migration, Migrator},
    AssertSqlSafe, SqlSafeStr, SqliteConnection,
};

// Canonical LF SHA-384 hashes of the seven released migrations. The only
// permitted legacy alternative is the exact CRLF representation of these
// immutable SQL scripts. Future migrations require explicit review before
// accepting any additional historical representations.
const REVIEWED_LF: [&str; 7] = [
    "ef320ff75a6b3d2c05eb645d95dc5cb372750907869f8e3ee5fc19ad1af15cbcc51252f61a05dd1e0cb0cff378964c4e",
    "a900d506663f8c848ab36d5e3677e0ec2d5988e9c9e8e6800029762fddbec4aa7aacffe97ecdb3e3f6e92bb424f0b17d",
    "5feff6352c5b928826f1862cbd80a32f1af3068e7af72f244bd8ac9a73479eaf8565741fb5c6d68458abfe9045d2daa0",
    "77f18161236b244c8132cb2913eb85c7a64b3f496bd535806b131d92e3b68b6d95f1e37a00db738f357cef3ff8da133f",
    "ff93aadd2d4f744f5f484fbcbb225030e41d1b86842a1faa3f8f6b88fa1855081819b475b456897c2adfa971d6dc5d2a",
    "a67541f0f084a4db46cc4b717a5224fdbb6c30afc231a76186eb6895f795faf5963818998984c7c89bac00af093caad4",
    "14bd194832f096a07620978e735578ec9be2a85e037fe889bd74b332e932d6c0250a8ffc178644492b58b6f4d1a6d8f6",
];

type Applied = (i64, bool, Vec<u8>);

fn representation(migration: Migration, sql: String) -> Migration {
    // SQL is derived exclusively from the compiled-in migration text.
    // No database values, environment variables or external input enter it.
    Migration::new(
        migration.version,
        migration.description,
        migration.migration_type,
        AssertSqlSafe(sql).into_sql_str(),
        migration.no_tx,
    )
}

fn reviewed(version: i64) -> Option<&'static str> {
    let index = usize::try_from(version.checked_sub(1)?).ok()?;
    REVIEWED_LF.get(index).copied()
}

fn canonical() -> anyhow::Result<Vec<Migration>> {
    let embedded = sqlx::migrate!("./sqlite_migrations");
    let mut migrations = Vec::new();
    for migration in embedded.iter() {
        let sql = migration.sql.as_str().replace("\r\n", "\n");
        ensure!(
            !sql.contains('\r'),
            "unsupported private migration line endings"
        );
        let canonical = representation(migration.clone(), sql);
        if let Some(digest) = reviewed(canonical.version) {
            ensure!(
                hex::encode(&canonical.checksum) == digest,
                "reviewed private migration {} has changed",
                canonical.version
            );
        }
        migrations.push(canonical);
    }
    ensure!(
        migrations.len() >= REVIEWED_LF.len()
            && migrations
                .iter()
                .take(REVIEWED_LF.len())
                .enumerate()
                .all(|(index, migration)| migration.version == index as i64 + 1),
        "reviewed private migration is missing"
    );
    Ok(migrations)
}

fn legacy_crlf(migration: &Migration) -> Migration {
    representation(
        migration.clone(),
        migration.sql.as_str().replace('\n', "\r\n"),
    )
}

fn select_applied(applied: &[Applied], complete: bool) -> anyhow::Result<Migrator> {
    let mut migrations = canonical()?;
    ensure!(
        applied.len() <= migrations.len() && (!complete || applied.len() == migrations.len()),
        "private database schema must match this binary"
    );
    // Require a contiguous successful prefix before any pending SQL is applied.
    // A mismatch cannot be repaired by guessing or by rewriting a checksum.
    for ((version, success, checksum), migration) in applied.iter().zip(&mut migrations) {
        ensure!(
            *success && *version == migration.version,
            "private migration history mismatch at version {version}"
        );
        if checksum.as_slice() == migration.checksum.as_ref() {
            continue;
        }
        ensure!(
            reviewed(*version).is_some(),
            "private migration checksum mismatch at version {version}"
        );
        let legacy = legacy_crlf(migration);
        ensure!(
            checksum.as_slice() == legacy.checksum.as_ref(),
            "private migration checksum mismatch at version {version}"
        );
        *migration = legacy;
    }
    Ok(Migrator::with_migrations(migrations))
}

pub(crate) async fn select(
    connection: &mut SqliteConnection,
    complete: bool,
) -> anyhow::Result<Migrator> {
    let exists: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM sqlite_schema WHERE type='table' AND name='_sqlx_migrations')",
    )
    .fetch_one(&mut *connection)
    .await?;
    let applied: Vec<Applied> = if exists {
        sqlx::query_as("SELECT version,success,checksum FROM _sqlx_migrations ORDER BY version")
            .fetch_all(&mut *connection)
            .await
            .context("read private migration history")?
    } else {
        ensure!(!complete, "not an initialized private SQLite database");
        Vec::new()
    };
    select_applied(&applied, complete)
}

#[cfg(test)]
pub(crate) fn legacy_fixture(crlf_versions: &[i64], through: i64) -> Migrator {
    Migrator::with_migrations(
        canonical()
            .unwrap()
            .into_iter()
            .filter(|m| m.version <= through)
            .map(|m| {
                if crlf_versions.contains(&m.version) {
                    legacy_crlf(&m)
                } else {
                    m
                }
            })
            .collect(),
    )
}

#[cfg(test)]
#[path = "private_sqlite_migrations_tests.rs"]
mod tests;
