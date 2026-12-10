//! Incremental, rebuildable SQLite text-page index for authenticated MCP
//! readers. Source content remains authoritative in the Host. This module
//! stores only currently indexed retained pages, never grants source access.
use anyhow::{ensure, Result};
use sqlx::{Connection, Row, SqliteConnection};

const MAX_PAGE_BYTES: usize = 256 * 1024;
const MAX_SOURCE_ID_BYTES: usize = 256;
const MAX_QUERY_BYTES: usize = 512;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SourceWindow {
    /// Live source instance, e.g. the Host PTY instance, not the tab title.
    pub generation: u64,
    pub base: u64,
    pub end: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IndexedPage {
    pub start: u64,
    pub end: u64,
    pub text: String,
}

/// The caller must still fetch uncovered pages and overlap their boundaries.
/// A cached hit is a candidate against a particular live SourceWindow.
pub struct TabTextIndex {
    connection: SqliteConnection,
}

fn cursor(value: u64) -> Result<i64> {
    Ok(i64::try_from(value)?)
}
fn valid_source(source: &str) -> Result<()> {
    ensure!(
        !source.is_empty() && source.len() <= MAX_SOURCE_ID_BYTES,
        "invalid source identity"
    );
    Ok(())
}
fn valid_window(window: SourceWindow) -> Result<()> {
    ensure!(
        window.generation != 0 && window.base <= window.end,
        "invalid source window"
    );
    cursor(window.generation)?;
    cursor(window.end)?;
    Ok(())
}
fn folded(text: &str) -> String {
    text.chars().flat_map(char::to_lowercase).collect()
}

impl TabTextIndex {
    /// First phase: private Host-owned memory database. No extra on-disk
    /// copy of terminal output or conversation text is created.
    pub async fn open_memory() -> Result<Self> {
        let mut connection = SqliteConnection::connect("sqlite::memory:").await?;
        for statement in [
            "PRAGMA foreign_keys = ON",
            "CREATE TABLE source_window (source TEXT PRIMARY KEY, generation INTEGER NOT NULL, base INTEGER NOT NULL, end_cursor INTEGER NOT NULL)",
            "CREATE TABLE text_page (id INTEGER PRIMARY KEY, source TEXT NOT NULL REFERENCES source_window(source) ON DELETE CASCADE, start_cursor INTEGER NOT NULL, end_cursor INTEGER NOT NULL, body TEXT NOT NULL, folded TEXT NOT NULL, fts_body TEXT NOT NULL, UNIQUE(source,start_cursor))",
            "CREATE INDEX text_page_source_end ON text_page(source,end_cursor)",
            "CREATE VIRTUAL TABLE text_page_fts USING fts5(fts_body, content='text_page', content_rowid='id', tokenize='trigram case_sensitive 1')",
            "CREATE TRIGGER text_page_ai AFTER INSERT ON text_page BEGIN INSERT INTO text_page_fts(rowid,fts_body) VALUES(new.id,new.fts_body); END",
            "CREATE TRIGGER text_page_ad AFTER DELETE ON text_page BEGIN INSERT INTO text_page_fts(text_page_fts,rowid,fts_body) VALUES('delete',old.id,old.fts_body); END",
            "CREATE TRIGGER text_page_au AFTER UPDATE ON text_page BEGIN INSERT INTO text_page_fts(text_page_fts,rowid,fts_body) VALUES('delete',old.id,old.fts_body); INSERT INTO text_page_fts(rowid,fts_body) VALUES(new.id,new.fts_body); END",
        ] {
            sqlx::query(statement).execute(&mut connection).await?;
        }
        Ok(Self { connection })
    }

    /// Reconcile a live source before indexing or searching. A changed
    /// instance or regressing stream invalidates the entire previous source.
    /// Partially evicted pages must be rebuilt, never searched as old text.
    pub async fn sync_window(&mut self, source: &str, window: SourceWindow) -> Result<()> {
        valid_source(source)?;
        valid_window(window)?;
        let mut tx = self.connection.begin().await?;
        let old =
            sqlx::query("SELECT generation,base,end_cursor FROM source_window WHERE source=?")
                .bind(source)
                .fetch_optional(&mut *tx)
                .await?;
        if let Some(old) = old {
            let generation: i64 = old.try_get("generation")?;
            let base: i64 = old.try_get("base")?;
            let end: i64 = old.try_get("end_cursor")?;
            if generation != cursor(window.generation)?
                || base > cursor(window.base)?
                || end > cursor(window.end)?
            {
                sqlx::query("DELETE FROM source_window WHERE source=?")
                    .bind(source)
                    .execute(&mut *tx)
                    .await?;
            }
        }
        sqlx::query("INSERT INTO source_window(source,generation,base,end_cursor) VALUES(?,?,?,?) ON CONFLICT(source) DO UPDATE SET generation=excluded.generation,base=excluded.base,end_cursor=excluded.end_cursor")
            .bind(source).bind(cursor(window.generation)?).bind(cursor(window.base)?).bind(cursor(window.end)?)
            .execute(&mut *tx).await?;
        sqlx::query("DELETE FROM text_page WHERE source=? AND (start_cursor<? OR end_cursor>?)")
            .bind(source)
            .bind(cursor(window.base)?)
            .bind(cursor(window.end)?)
            .execute(&mut *tx)
            .await?;
        tx.commit().await?;
        Ok(())
    }

    async fn require_window(&mut self, source: &str, window: SourceWindow) -> Result<()> {
        valid_source(source)?;
        valid_window(window)?;
        let present: i64 = sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM source_window WHERE source=? AND generation=? AND base=? AND end_cursor=?)")
            .bind(source).bind(cursor(window.generation)?).bind(cursor(window.base)?).bind(cursor(window.end)?)
            .fetch_one(&mut self.connection).await?;
        ensure!(
            present == 1,
            "source window changed; reconcile before indexing or searching"
        );
        Ok(())
    }

    /// Insert or replace one authoritative page. Cursor positions refer to
    /// the source stream, not UTF-8 or UTF-16 lengths of the decoded string.
    pub async fn put_page(
        &mut self,
        source: &str,
        window: SourceWindow,
        page: &IndexedPage,
    ) -> Result<()> {
        self.require_window(source, window).await?;
        ensure!(
            page.start >= window.base && page.end <= window.end && page.start < page.end,
            "page is outside current retained source"
        );
        ensure!(
            page.text.len() <= MAX_PAGE_BYTES,
            "indexed page exceeds size bound"
        );
        let normalized = folded(&page.text);
        // Embedded NUL must not hide the suffix from the FTS tokenizer. An
        // exact instr check against the unmodified folded string verifies hits.
        let index_text = normalized.replace('\0', "\u{fffd}");
        sqlx::query("INSERT INTO text_page(source,start_cursor,end_cursor,body,folded,fts_body) VALUES(?,?,?,?,?,?) ON CONFLICT(source,start_cursor) DO UPDATE SET end_cursor=excluded.end_cursor,body=excluded.body,folded=excluded.folded,fts_body=excluded.fts_body")
            .bind(source).bind(cursor(page.start)?).bind(cursor(page.end)?).bind(&page.text).bind(&normalized).bind(&index_text)
            .execute(&mut self.connection).await?;
        Ok(())
    }

    /// Uncovered byte intervals in the current retained window. The caller
    /// may extend them to create overlapping pages for cross-page matches.
    pub async fn missing_ranges(
        &mut self,
        source: &str,
        window: SourceWindow,
    ) -> Result<Vec<(u64, u64)>> {
        self.require_window(source, window).await?;
        let rows = sqlx::query("SELECT start_cursor,end_cursor FROM text_page WHERE source=? ORDER BY start_cursor,end_cursor")
            .bind(source).fetch_all(&mut self.connection).await?;
        let mut next = window.base;
        let mut missing = Vec::new();
        for row in rows {
            let start = u64::try_from(row.try_get::<i64, _>("start_cursor")?)?;
            let end = u64::try_from(row.try_get::<i64, _>("end_cursor")?)?;
            if start > next {
                missing.push((next, start));
            }
            next = next.max(end);
        }
        if next < window.end {
            missing.push((next, window.end));
        }
        Ok(missing)
    }

    /// Newest matching indexed page, not proof of a negative result for
    /// uncovered regions. Literal substring matching, including Chinese.
    pub async fn find(
        &mut self,
        source: &str,
        window: SourceWindow,
        query: &str,
    ) -> Result<Option<IndexedPage>> {
        self.require_window(source, window).await?;
        ensure!(
            !query.trim().is_empty() && query.len() <= MAX_QUERY_BYTES,
            "invalid query"
        );
        let needle = query.to_lowercase();
        let row = if needle.chars().count() >= 3 && !needle.contains('\0') {
            let phrase = format!("\"{}\"", needle.replace('"', "\"\""));
            sqlx::query("SELECT p.start_cursor,p.end_cursor,p.body FROM text_page_fts JOIN text_page p ON p.id=text_page_fts.rowid WHERE text_page_fts MATCH ? AND p.source=? AND instr(p.folded,?)>0 ORDER BY p.end_cursor DESC,p.start_cursor DESC LIMIT 1")
                .bind(phrase).bind(source).bind(&needle).fetch_optional(&mut self.connection).await?
        } else {
            sqlx::query("SELECT start_cursor,end_cursor,body FROM text_page WHERE source=? AND instr(folded,?)>0 ORDER BY end_cursor DESC,start_cursor DESC LIMIT 1")
                .bind(source).bind(&needle).fetch_optional(&mut self.connection).await?
        };
        row.map(|row| {
            Ok(IndexedPage {
                start: u64::try_from(row.try_get::<i64, _>("start_cursor")?)?,
                end: u64::try_from(row.try_get::<i64, _>("end_cursor")?)?,
                text: row.try_get("body")?,
            })
        })
        .transpose()
    }

    /// Remove a page whose logical plan is no longer current.
    pub async fn remove_page(
        &mut self,
        source: &str,
        window: SourceWindow,
        start: u64,
    ) -> Result<()> {
        self.require_window(source, window).await?;
        sqlx::query("DELETE FROM text_page WHERE source=? AND start_cursor=?")
            .bind(source)
            .bind(cursor(start)?)
            .execute(&mut self.connection)
            .await?;
        Ok(())
    }

    pub async fn drop_source(&mut self, source: &str) -> Result<()> {
        valid_source(source)?;
        sqlx::query("DELETE FROM source_window WHERE source=?")
            .bind(source)
            .execute(&mut self.connection)
            .await?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn page(start: u64, end: u64, text: &str) -> IndexedPage {
        IndexedPage {
            start,
            end,
            text: text.into(),
        }
    }

    #[tokio::test]
    async fn literal_unicode_search_and_short_queries() {
        let mut index = TabTextIndex::open_memory().await.unwrap();
        let window = SourceWindow {
            generation: 1,
            base: 0,
            end: 100,
        };
        index.sync_window("a", window).await.unwrap();
        index
            .put_page(
                "a",
                window,
                &page(0, 100, "before\0Rust 編譯錯誤 \"quoted\" İSTANBUL"),
            )
            .await
            .unwrap();
        for needle in [
            "編譯錯誤",
            "錯誤",
            "rust",
            "\"quoted\"",
            "i\u{307}stanbul",
            "\0Rust",
        ] {
            assert!(
                index.find("a", window, needle).await.unwrap().is_some(),
                "{needle}"
            );
        }
        assert!(index.find("a", window, "missing").await.unwrap().is_none());
        assert!(index.find("a", window, "").await.is_err());
    }

    #[tokio::test]
    async fn append_only_indexes_uncovered_ranges_and_replaces_pages() {
        let mut index = TabTextIndex::open_memory().await.unwrap();
        let initial = SourceWindow {
            generation: 9,
            base: 0,
            end: 100,
        };
        index.sync_window("a", initial).await.unwrap();
        index
            .put_page("a", initial, &page(0, 60, "first needle"))
            .await
            .unwrap();
        index
            .put_page("a", initial, &page(48, 100, "second needle"))
            .await
            .unwrap();
        assert!(index.missing_ranges("a", initial).await.unwrap().is_empty());
        assert_eq!(
            index
                .find("a", initial, "needle")
                .await
                .unwrap()
                .unwrap()
                .start,
            48
        );
        let extended = SourceWindow {
            end: 150,
            ..initial
        };
        index.sync_window("a", extended).await.unwrap();
        assert_eq!(
            index.missing_ranges("a", extended).await.unwrap(),
            vec![(100, 150)]
        );
        index
            .put_page("a", extended, &page(48, 150, "replacement"))
            .await
            .unwrap();
        assert!(index
            .find("a", extended, "second needle")
            .await
            .unwrap()
            .is_none());
        assert!(index
            .find("a", extended, "replacement")
            .await
            .unwrap()
            .is_some());
        assert!(index
            .missing_ranges("a", extended)
            .await
            .unwrap()
            .is_empty());
        assert!(index.find("a", initial, "needle").await.is_err());
    }

    #[tokio::test]
    async fn eviction_generation_and_close_remove_stale_hits() {
        let mut index = TabTextIndex::open_memory().await.unwrap();
        let window = SourceWindow {
            generation: 1,
            base: 0,
            end: 120,
        };
        index.sync_window("a", window).await.unwrap();
        index
            .put_page("a", window, &page(0, 60, "evicted secret"))
            .await
            .unwrap();
        index
            .put_page("a", window, &page(50, 120, "retained text"))
            .await
            .unwrap();
        let evicted = SourceWindow { base: 20, ..window };
        index.sync_window("a", evicted).await.unwrap();
        assert!(index
            .find("a", evicted, "evicted secret")
            .await
            .unwrap()
            .is_none());
        assert!(index
            .find("a", evicted, "retained text")
            .await
            .unwrap()
            .is_some());
        assert_eq!(
            index.missing_ranges("a", evicted).await.unwrap(),
            vec![(20, 50)]
        );
        assert!(index
            .put_page("a", evicted, &page(0, 60, "stale"))
            .await
            .is_err());
        let reset = SourceWindow {
            generation: 2,
            base: 0,
            end: 120,
        };
        index.sync_window("a", reset).await.unwrap();
        assert!(index
            .find("a", reset, "retained text")
            .await
            .unwrap()
            .is_none());
        assert_eq!(
            index.missing_ranges("a", reset).await.unwrap(),
            vec![(0, 120)]
        );
        index.drop_source("a").await.unwrap();
        assert!(index.find("a", reset, "retained text").await.is_err());
    }

    #[tokio::test]
    async fn different_source_id_and_regressing_cursor_are_isolated() {
        let mut index = TabTextIndex::open_memory().await.unwrap();
        let window = SourceWindow {
            generation: 1,
            base: 0,
            end: 100,
        };
        for source in ["a", "b"] {
            index.sync_window(source, window).await.unwrap();
            index
                .put_page(
                    source,
                    window,
                    &page(
                        0,
                        100,
                        if source == "a" {
                            "alpha unique"
                        } else {
                            "beta unique"
                        },
                    ),
                )
                .await
                .unwrap();
        }
        assert!(index.find("a", window, "beta").await.unwrap().is_none());
        let smaller = SourceWindow { end: 70, ..window };
        index.sync_window("a", smaller).await.unwrap();
        assert!(index.find("a", smaller, "alpha").await.unwrap().is_none());
        assert!(index.find("b", window, "beta").await.unwrap().is_some());
    }
}
