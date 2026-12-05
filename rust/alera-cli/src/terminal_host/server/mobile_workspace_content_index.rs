//! Disposable, Host-private incremental byte-gram index. It is only a
//! negative filter: possible matches are always reread and matched exactly.
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock, Weak};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use alera_core::runtime::{
    open_private_runtime_file, prepare_private_runtime_directory,
};
use alera_core::workspace_files::is_protected_workspace_path;
use notify::{Event, EventKind};
use sha2::{Digest, Sha256};
use sqlx::sqlite::{SqliteConnectOptions, SqliteConnection, SqliteJournalMode};
use sqlx::{Connection, QueryBuilder, Row, Sqlite};

use crate::agent_session_history_scan::HistoryFileStamp;

type Key = [u8; 32];
const GRAM_BYTES: usize = 1024;
const GRAM_BITS: usize = GRAM_BYTES * 8;
const MAX_INDEX_FILE_BYTES: usize = 64 * 1024;
const MAX_SCOPE_ROWS: usize = 8192;
const MAX_TOTAL_ROWS: i64 = 16_384;
const MAX_DIRTY_PATHS: usize = 256;
const MAX_WATCH_ROOTS: usize = 16;

fn digest(bytes: &[u8]) -> Key {
    Sha256::digest(bytes).into()
}

fn gram_positions(bytes: &[u8]) -> (usize, usize) {
    debug_assert_eq!(bytes.len(), 4);
    let x = u32::from_le_bytes([
        bytes[0].to_ascii_lowercase(), bytes[1].to_ascii_lowercase(),
        bytes[2].to_ascii_lowercase(), bytes[3].to_ascii_lowercase(),
    ]);
    let a = x.wrapping_mul(0x9e37_79b1) ^ x.rotate_left(13);
    let b = x.wrapping_mul(0x85eb_ca6b).rotate_left(17) ^ x.rotate_right(7);
    (a as usize & (GRAM_BITS - 1), b as usize & (GRAM_BITS - 1))
}

#[derive(Clone)]
struct Signature {
    ascii: bool,
    bits: Box<[u8; GRAM_BYTES]>,
}

impl Signature {
    fn build(text: &str) -> Option<Self> {
        if text.len() > MAX_INDEX_FILE_BYTES {
            return None;
        }
        let mut bits = Box::new([0_u8; GRAM_BYTES]);
        let mut set = 0;
        for gram in text.as_bytes().windows(4) {
            let (a, b) = gram_positions(gram);
            for bit in [a, b] {
                let slot = &mut bits[bit / 8];
                let mask = 1 << (bit % 8);
                if *slot & mask == 0 {
                    *slot |= mask;
                    set += 1;
                }
            }
            // A saturated filter is unlikely to save IO. Bound cold-build CPU.
            if set > GRAM_BITS * 4 / 5 {
                return None;
            }
        }
        Some(Self { ascii: text.is_ascii(), bits })
    }

    fn contains(&self, position: usize) -> bool {
        self.bits[position / 8] & (1 << (position % 8)) != 0
    }
}

pub(super) struct QueryFilter {
    grams: Vec<(usize, usize)>,
    case_sensitive: bool,
    ascii: bool,
}

impl QueryFilter {
    pub(super) fn new(query: &str, case_sensitive: bool) -> Self {
        Self {
            grams: query.as_bytes().windows(4).map(gram_positions).collect(),
            case_sensitive,
            ascii: query.is_ascii(),
        }
    }

    fn excludes(&self, signature: &Signature) -> bool {
        // ASCII folding is a necessary condition for case-sensitive matching.
        // For Unicode-insensitive regex equivalence, do not guess at folding:
        // only use the filter if BOTH the source and query are ASCII.
        (self.case_sensitive || (self.ascii && signature.ascii))
            && self.grams.iter().any(|&(a, b)| {
                !signature.contains(a) || !signature.contains(b)
            })
    }
}

#[derive(Clone)]
struct Entry {
    stamp: Key,
    signature: Signature,
}

fn checksum(scope: &Key, path: &Key, entry: &Entry) -> Key {
    let mut h = Sha256::new();
    h.update(b"alera-content-signature-v1");
    h.update(scope);
    h.update(path);
    h.update(entry.stamp);
    h.update([u8::from(entry.signature.ascii)]);
    h.update(entry.signature.bits.as_slice());
    h.finalize().into()
}

// Reuse the already-running Terminal Pulse watcher when present. No extra
// recursive watches or watcher threads are created by search cursors.
#[derive(Default)]
struct DirtyHints {
    all: bool,
    paths: HashSet<Key>,
}

type WatchMap = HashMap<PathBuf, Vec<Weak<Mutex<DirtyHints>>>>;
static WATCHES: OnceLock<Mutex<WatchMap>> = OnceLock::new();

fn subscribe(root: &Path) -> Arc<Mutex<DirtyHints>> {
    let hints = Arc::new(Mutex::new(DirtyHints::default()));
    if let Ok(mut map) = WATCHES.get_or_init(|| Mutex::new(HashMap::new())).lock() {
        map.retain(|_, subscriptions| {
            subscriptions.retain(|weak| weak.strong_count() > 0);
            !subscriptions.is_empty()
        });
        if map.len() < MAX_WATCH_ROOTS || map.contains_key(root) {
            let subscriptions = map.entry(root.to_owned()).or_default();
            if subscriptions.len() < 8 {
                subscriptions.push(Arc::downgrade(&hints));
            }
        }
    }
    hints
}

pub(super) fn note_change(root: &Path, event: Option<&Event>) {
    if event.is_some_and(|e| matches!(e.kind, EventKind::Access(_))) {
        return;
    }
    let Some(map) = WATCHES.get() else { return };
    let Ok(map) = map.lock() else { return };
    let Some(subscriptions) = map.get(root) else { return };
    let mut keys = Vec::new();
    let broad = match event {
        Some(event) if !event.need_rescan()
            && !event.paths.is_empty()
            && matches!(event.kind, EventKind::Modify(notify::event::ModifyKind::Data(_))
                | EventKind::Modify(notify::event::ModifyKind::Metadata(_))) => {
            let mut invalid = false;
            for path in &event.paths {
                let Some(relative) = path.strip_prefix(root).ok().and_then(Path::to_str) else {
                    invalid = true;
                    break;
                };
                if relative.is_empty() {
                    invalid = true;
                    break;
                }
                if is_protected_workspace_path(Path::new(relative)) {
                    continue;
                }
                keys.push(digest(relative.replace('\\', "/").as_bytes()));
                if keys.len() > MAX_DIRTY_PATHS {
                    invalid = true;
                    break;
                }
            }
            invalid
        }
        _ => true,
    };
    for weak in subscriptions {
        let Some(hints) = weak.upgrade() else { continue };
        let Ok(mut hints) = hints.lock() else { continue };
        if broad {
            hints.all = true;
            hints.paths.clear();
        } else if !hints.all {
            hints.paths.extend(keys.iter().copied());
            if hints.paths.len() > MAX_DIRTY_PATHS {
                hints.all = true;
                hints.paths.clear();
            }
        }
    }
}

fn ordinary_path(path: &Path, directory: bool) -> bool {
    match fs::symlink_metadata(path) {
        Ok(meta) => {
            #[cfg(windows)]
            {
                use std::os::windows::fs::MetadataExt;
                if meta.file_attributes() & 0x400 != 0 {
                    return false;
                }
            }
            !meta.file_type().is_symlink()
                && if directory { meta.is_dir() } else { meta.is_file() }
        }
        Err(error) => error.kind() == std::io::ErrorKind::NotFound,
    }
}

fn database_path(runtime_dir: &Path) -> Option<PathBuf> {
    let dir = runtime_dir.join("mobile-content-signatures");
    if !ordinary_path(&dir, true) {
        return None;
    }
    prepare_private_runtime_directory(&dir).ok()?;
    let path = dir.join("signatures-v1.sqlite");
    if !ordinary_path(&path, false) {
        return None;
    }
    // Also refuse SQLite sidecars which were replaced with links.
    for name in ["signatures-v1.sqlite-journal", "signatures-v1.sqlite-wal", "signatures-v1.sqlite-shm"] {
        if !ordinary_path(&dir.join(name), false) {
            return None;
        }
    }
    drop(open_private_runtime_file(&path).ok()?);
    Some(path)
}

async fn connect(path: &Path) -> anyhow::Result<SqliteConnection> {
    if !ordinary_path(path, false) {
        anyhow::bail!("Content signature cache is not a regular file");
    }
    let options = SqliteConnectOptions::new()
        .filename(path)
        .create_if_missing(false)
        .journal_mode(SqliteJournalMode::Delete)
        .busy_timeout(Duration::from_millis(200));
    let mut db = SqliteConnection::connect_with(&options).await?;
    sqlx::query("PRAGMA max_page_count=8192").execute(&mut db).await?;
    sqlx::query("CREATE TABLE IF NOT EXISTS signatures (
        scope BLOB NOT NULL, path_key BLOB NOT NULL, stamp BLOB NOT NULL,
        ascii INTEGER NOT NULL, grams BLOB NOT NULL, checksum BLOB NOT NULL,
        touched INTEGER NOT NULL, PRIMARY KEY(scope,path_key)
    )").execute(&mut db).await?;
    sqlx::query("CREATE INDEX IF NOT EXISTS signatures_age ON signatures(touched)")
        .execute(&mut db).await?;
    Ok(db)
}

async fn load(path: &Path, scope: &Key) -> anyhow::Result<HashMap<Key, Entry>> {
    let mut db = connect(path).await?;
    let rows = sqlx::query("SELECT path_key,stamp,ascii,grams,checksum FROM signatures
        WHERE scope=? AND length(path_key)=32 AND length(stamp)=32
          AND length(grams)=1024 AND length(checksum)=32 AND ascii IN (0,1)
        ORDER BY touched DESC LIMIT ?")
        .bind(scope.as_slice()).bind(MAX_SCOPE_ROWS as i64)
        .fetch_all(&mut db).await?;
    db.close().await?;
    let mut entries = HashMap::with_capacity(rows.len());
    for row in rows {
        let path: Vec<u8> = row.try_get("path_key")?;
        let stamp: Vec<u8> = row.try_get("stamp")?;
        let ascii: i64 = row.try_get("ascii")?;
        let grams: Vec<u8> = row.try_get("grams")?;
        let stored_checksum: Vec<u8> = row.try_get("checksum")?;
        let (Ok(key), Ok(stamp), Ok(bits)) = (
            Key::try_from(path), Key::try_from(stamp),
            <[u8; GRAM_BYTES]>::try_from(grams),
        ) else { continue };
        if !matches!(ascii, 0 | 1) { continue; }
        let entry = Entry { stamp, signature: Signature {
            ascii: ascii == 1, bits: Box::new(bits),
        }};
        if checksum(scope, &key, &entry).as_slice() == stored_checksum.as_slice() {
            entries.insert(key, entry);
        }
    }
    Ok(entries)
}

async fn persist(
    path: &Path, scope: &Key, changed: &HashMap<Key, Entry>,
    deleted: &HashSet<Key>, clear_scope: bool,
) -> anyhow::Result<()> {
    let mut db = connect(path).await?;
    let mut tx = db.begin().await?;
    if clear_scope {
        sqlx::query("DELETE FROM signatures WHERE scope=?")
            .bind(scope.as_slice()).execute(&mut *tx).await?;
    } else {
        let keys = deleted.iter().collect::<Vec<_>>();
        for batch in keys.chunks(128) {
            let mut query = QueryBuilder::<Sqlite>::new("DELETE FROM signatures WHERE scope=");
            query.push_bind(scope.as_slice()).push(" AND path_key IN (");
            let mut separated = query.separated(",");
            for key in batch { separated.push_bind(key.as_slice()); }
            separated.push_unseparated(")");
            query.build().execute(&mut *tx).await?;
        }
    }
    let now = SystemTime::now().duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis().min(i64::MAX as u128) as i64).unwrap_or(0);
    let rows = changed.iter().collect::<Vec<_>>();
    for batch in rows.chunks(100) {
        let mut query = QueryBuilder::<Sqlite>::new(
            "INSERT INTO signatures(scope,path_key,stamp,ascii,grams,checksum,touched) "
        );
        query.push_values(batch, |mut row, (key, entry)| {
            row.push_bind(scope.as_slice())
                .push_bind(key.as_slice())
                .push_bind(entry.stamp.as_slice())
                .push_bind(i64::from(entry.signature.ascii))
                .push_bind(entry.signature.bits.as_slice())
                .push_bind(checksum(scope, key, entry).to_vec())
                .push_bind(now);
        });
        query.push(" ON CONFLICT(scope,path_key) DO UPDATE SET
            stamp=excluded.stamp,ascii=excluded.ascii,grams=excluded.grams,
            checksum=excluded.checksum,touched=excluded.touched");
        query.build().execute(&mut *tx).await?;
    }
    // Bound persistent storage across every registered workspace; never use
    // this cache as the source of file discovery or authorization.
    sqlx::query("DELETE FROM signatures WHERE rowid IN (
        SELECT rowid FROM signatures ORDER BY touched ASC,rowid ASC
        LIMIT (SELECT MAX(COUNT(*)-?,0) FROM signatures))")
        .bind(MAX_TOTAL_ROWS).execute(&mut *tx).await?;
    tx.commit().await?;
    db.close().await?;
    Ok(())
}

pub(super) struct ContentIndex {
    path: PathBuf,
    scope: Key,
    entries: HashMap<Key, Entry>,
    changed: HashMap<Key, Entry>,
    deleted: HashSet<Key>,
    clear_scope: bool,
    hints: Arc<Mutex<DirtyHints>>,
}

impl ContentIndex {
    /// Called on the existing blocking search lane, never the actor thread.
    pub(super) fn open(runtime_dir: &Path, workspace_id: &str, root: &Path) -> Option<Self> {
        let runtime = tokio::runtime::Handle::try_current().ok()?;
        let path = database_path(runtime_dir)?;
        let root_string = root.to_str()?;
        let mut scope_hash = Sha256::new();
        scope_hash.update(b"alera-content-scope-v1");
        scope_hash.update((workspace_id.len() as u64).to_le_bytes());
        scope_hash.update(workspace_id.as_bytes());
        scope_hash.update(root_string.as_bytes());
        let scope = scope_hash.finalize().into();
        // Subscribe before loading; watcher changes during load are retained.
        let hints = subscribe(root);
        let entries = runtime.block_on(load(&path, &scope)).ok()?;
        Some(Self { path, scope, entries, changed: HashMap::new(),
            deleted: HashSet::new(), clear_scope: false, hints })
    }

    fn refresh_hints(&mut self) {
        let hints = self.hints.lock().map(|mut hints| std::mem::take(&mut *hints));
        let Ok(hints) = hints else {
            self.entries.clear();
            self.changed.clear();
            self.deleted.clear();
            self.clear_scope = true;
            return;
        };
        if hints.all {
            self.entries.clear();
            self.changed.clear();
            self.deleted.clear();
            self.clear_scope = true;
        } else {
            for key in hints.paths {
                self.entries.remove(&key);
                self.changed.remove(&key);
                if !self.clear_scope {
                    self.deleted.insert(key);
                }
            }
            if self.deleted.len() > MAX_DIRTY_PATHS {
                self.entries.clear();
                self.changed.clear();
                self.deleted.clear();
                self.clear_scope = true;
            }
        }
    }

    pub(super) fn excludes(
        &mut self, relative: &str, stamp: &HistoryFileStamp, filter: &QueryFilter,
    ) -> bool {
        self.refresh_hints();
        let key = digest(relative.as_bytes());
        self.entries.get(&key).is_some_and(|entry| {
            entry.stamp == stamp.cache_fingerprint() && filter.excludes(&entry.signature)
        })
    }

    pub(super) fn remember(&mut self, relative: &str, stamp: &HistoryFileStamp, text: &str) {
        self.refresh_hints();
        let key = digest(relative.as_bytes());
        let stamp = stamp.cache_fingerprint();
        if self.entries.get(&key).is_some_and(|entry| entry.stamp == stamp) {
            return;
        }
        // Drop obsolete cached negatives even if the new file is not indexable.
        self.entries.remove(&key);
        self.changed.remove(&key);
        self.deleted.insert(key);
        if self.entries.len() >= MAX_SCOPE_ROWS {
            return;
        }
        let Some(signature) = Signature::build(text) else { return };
        let entry = Entry { stamp, signature };
        self.entries.insert(key, entry.clone());
        self.changed.insert(key, entry);
        self.deleted.remove(&key);
    }

    /// Flush bounded deltas once per page. The SQLite connection is closed
    /// before returning so an idle search holds no DB worker or transaction.
    pub(super) fn flush(&mut self) {
        self.refresh_hints();
        if self.changed.is_empty() && self.deleted.is_empty() && !self.clear_scope {
            return;
        }
        let Ok(runtime) = tokio::runtime::Handle::try_current() else { return };
        // Cache failure never changes the correctness of the scan. Drop the
        // bounded write batch rather than retaining an unbounded retry queue.
        let _ = runtime.block_on(persist(
            &self.path, &self.scope, &self.changed, &self.deleted, self.clear_scope,
        ));
        self.changed.clear();
        self.deleted.clear();
        self.clear_scope = false;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn byte_gram_filter_never_rejects_supported_literal_matches() {
        for text in ["alpha BETA needle\n", "中文abc😀\r\n", "xyz", "Kelvin K ſ"] {
            let signature = Signature::build(text).unwrap();
            for start in 0..text.len() {
                for end in start + 1..=text.len() {
                    if let Some(part) = text.get(start..end) {
                        assert!(!QueryFilter::new(part, true).excludes(&signature));
                        if text.is_ascii() {
                            assert!(!QueryFilter::new(&part.to_ascii_uppercase(), false)
                                .excludes(&signature));
                        }
                    }
                }
            }
        }
        let signature = Signature::build("alpha beta gamma").unwrap();
        assert!(QueryFilter::new("very-unlikely-marker", false).excludes(&signature));
        assert!(!QueryFilter::new("zzz", false).excludes(&signature));
        let unicode = Signature::build("Kelvin K ſ").unwrap();
        assert!(!QueryFilter::new("KELVIN", false).excludes(&unicode));
    }

    #[test]
    fn watcher_hints_are_bounded_and_scoped() {
        let root = tempfile::tempdir().unwrap();
        let a = subscribe(root.path());
        let b = subscribe(root.path());
        let event = Event::new(EventKind::Modify(notify::event::ModifyKind::Data(
            notify::event::DataChange::Content,
        ))).add_path(root.path().join("src/a.rs"));
        note_change(root.path(), Some(&event));
        assert!(a.lock().unwrap().paths.contains(&digest(b"src/a.rs")));
        assert!(b.lock().unwrap().paths.contains(&digest(b"src/a.rs")));
        note_change(root.path(), None);
        assert!(a.lock().unwrap().all);
        assert!(b.lock().unwrap().paths.is_empty());
    }
}
