//! Local, bounded native snapshots. No external serialized snapshot is
//! accepted by this module. Snapshot bytes may contain private terminal
//! data; never log them, send them to Host, or persist them implicitly.
use super::{
    check, handle, history, library_version, GhosttyError, GhosttyVt, Handle, REQUIRED_VERSION,
};
use std::ffi::{c_int, c_void};
use std::marker::PhantomData;
use std::ptr::{self, NonNull};

const NO_VALUE: c_int = -4;
const OUT_OF_SPACE: c_int = -3;
const MAX_SNAPSHOT_BYTES: usize = 32 * 1024 * 1024;
const MAX_CONTINUATION_BYTES: usize = 1024 * 1024;
const MAX_RESTORE_STEPS: usize = 16;

extern "C" {
    fn ghostty_snapshot_encode_buf(
        terminal: Handle,
        buf: *mut u8,
        len: usize,
        written: *mut usize,
    ) -> c_int;
    fn ghostty_snapshot_decoder_new_buf(
        allocator: *const c_void,
        out: *mut Handle,
        buf: *const u8,
        len: usize,
    ) -> c_int;
    fn ghostty_snapshot_decoder_free(decoder: Handle);
    fn ghostty_snapshot_decoder_set(decoder: Handle, option: c_int, value: *const c_void) -> c_int;
    fn ghostty_snapshot_decoder_ready(decoder: Handle, terminal: *mut Handle) -> c_int;
    fn ghostty_snapshot_decoder_next(decoder: Handle) -> c_int;
    fn ghostty_snapshot_decoder_get(decoder: Handle, kind: c_int, value: *mut c_void) -> c_int;
    fn ghostty_terminal_get(terminal: Handle, kind: c_int, value: *mut c_void) -> c_int;
}

/// Bytes are deliberately private and constructible only by the local
/// pinned library. The independently versioned snapshot format is not a
/// stable wire format. No Debug implementation exposes the byte content.
pub struct GhosttySnapshot {
    bytes: Vec<u8>,
    version: &'static str,
    rows: u16,
    cols: u16,
    limits: super::ScrollbackLimits,
}

impl std::fmt::Debug for GhosttySnapshot {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("GhosttySnapshot")
            .field("size", &self.bytes.len())
            .field("version", &self.version)
            .field("geometry", &(self.rows, self.cols))
            .finish()
    }
}

impl GhosttySnapshot {
    pub fn byte_len(&self) -> usize {
        self.bytes.len()
    }
    pub fn dimensions(&self) -> (u16, u16) {
        (self.rows, self.cols)
    }

    pub fn begin_restore(&self) -> Result<GhosttySnapshotRestore<'_>, GhosttyError> {
        if self.version != REQUIRED_VERSION || library_version()? != self.version {
            return Err(GhosttyError::InvalidSnapshot);
        }
        if self.bytes.is_empty() || self.bytes.len() > MAX_SNAPSHOT_BYTES {
            return Err(GhosttyError::InvalidSnapshot);
        }
        let mut raw = ptr::null_mut();
        check("snapshot_decoder_new", unsafe {
            ghostty_snapshot_decoder_new_buf(
                ptr::null(),
                &mut raw,
                self.bytes.as_ptr(),
                self.bytes.len(),
            )
        })?;
        let decoder = Decoder(handle("snapshot_decoder_new", raw)?);
        // All options are copied synchronously before decoding starts.
        let continuation = MAX_CONTINUATION_BYTES;
        let retain = true;
        let compress = true;
        // The GPUI renderer has not adopted Kitty graphics yet. Prevent
        // restoring image allocations into this experimental text renderer.
        let image_limit = 0u64;
        for (option, value) in [
            (1, ptr::from_ref(&continuation).cast::<c_void>()),
            (2, ptr::from_ref(&retain).cast::<c_void>()),
            (3, ptr::from_ref(&compress).cast::<c_void>()),
            (4, ptr::from_ref(&image_limit).cast::<c_void>()),
        ] {
            check("snapshot_decoder_set", unsafe {
                ghostty_snapshot_decoder_set(decoder.raw(), option, value)
            })?;
        }
        let mut raw_terminal = ptr::null_mut();
        check("snapshot_ready", unsafe {
            ghostty_snapshot_decoder_ready(decoder.raw(), &mut raw_terminal)
        })?;
        // READY borrows this terminal until FINISH or decoder drop. Build
        // the owner before any subsequent fallible query.
        let terminal = GhosttyVt {
            terminal: handle("snapshot_ready", raw_terminal)?,
            rows: self.rows,
            cols: self.cols,
            renderer: None,
            search: None,
            input: None,
            content_revision: history::next_revision(),
            _thread_confined: PhantomData,
        };
        let mut restore = GhosttySnapshotRestore {
            decoder: Some(decoder),
            terminal: Some(terminal),
            snapshot: self,
            complete: false,
            failed: false,
        };
        if let Err(e) = restore.validate_geometry() {
            restore.failed = true;
            return Err(e);
        }
        Ok(restore)
    }
}

struct Decoder(NonNull<c_void>);
impl Decoder {
    fn raw(&self) -> Handle {
        self.0.as_ptr()
    }
}
impl Drop for Decoder {
    fn drop(&mut self) {
        unsafe { ghostty_snapshot_decoder_free(self.raw()) };
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GhosttyRestoreProgress {
    pub consumed_bytes: usize,
    pub total_bytes: usize,
    pub complete: bool,
}

/// Borrowed bytes remain immutable and alive while the SDK reads them.
/// The decoder is dropped before the terminal on every path, including
/// cancellation. Nothing is published until FINISH and exact length check.
pub struct GhosttySnapshotRestore<'a> {
    decoder: Option<Decoder>,
    terminal: Option<GhosttyVt>,
    snapshot: &'a GhosttySnapshot,
    complete: bool,
    failed: bool,
}

impl GhosttySnapshotRestore<'_> {
    fn validate_geometry(&self) -> Result<(), GhosttyError> {
        let terminal = self
            .terminal
            .as_ref()
            .ok_or(GhosttyError::InvalidSnapshot)?;
        let mut rows = 0u16;
        let mut cols = 0u16;
        for (kind, out) in [(1, &mut cols), (2, &mut rows)] {
            check("snapshot_geometry", unsafe {
                ghostty_terminal_get(terminal.terminal.as_ptr(), kind, ptr::from_mut(out).cast())
            })?;
        }
        if (rows, cols) != self.snapshot.dimensions()
            || !(5..=200).contains(&rows)
            || !(20..=512).contains(&cols)
        {
            return Err(GhosttyError::InvalidSnapshot);
        }
        Ok(())
    }

    fn progress(&self) -> Result<GhosttyRestoreProgress, GhosttyError> {
        let mut consumed = 0usize;
        let decoder = self.decoder.as_ref().ok_or(GhosttyError::InvalidSnapshot)?;
        check("snapshot_source_offset", unsafe {
            ghostty_snapshot_decoder_get(decoder.raw(), 2, ptr::from_mut(&mut consumed).cast())
        })?;
        let total = self.snapshot.byte_len();
        if consumed > total || (self.complete && consumed != total) {
            return Err(GhosttyError::InvalidSnapshot);
        }
        Ok(GhosttyRestoreProgress {
            consumed_bytes: consumed,
            total_bytes: total,
            complete: self.complete,
        })
    }

    /// A scheduling turn processes at most 16 native history/image records.
    /// The READY call itself and one native record can still take time.
    pub fn advance(&mut self, max_steps: usize) -> Result<GhosttyRestoreProgress, GhosttyError> {
        if self.failed {
            return Err(GhosttyError::InvalidSnapshot);
        }
        let raw = self
            .decoder
            .as_ref()
            .ok_or(GhosttyError::InvalidSnapshot)?
            .raw();
        for _ in 0..max_steps.min(MAX_RESTORE_STEPS) {
            if self.complete {
                break;
            }
            match unsafe { ghostty_snapshot_decoder_next(raw) } {
                0 => {}
                NO_VALUE => {
                    self.complete = true;
                    break;
                }
                code => {
                    self.failed = true;
                    return Err(GhosttyError::Native {
                        operation: "snapshot_next",
                        code,
                    });
                }
            }
        }
        let progress = self.progress();
        if progress.is_err() {
            self.failed = true;
        }
        progress
    }

    pub fn finish(mut self) -> Result<GhosttyVt, GhosttyError> {
        if self.failed || !self.complete {
            return Err(GhosttyError::SnapshotNotReady);
        }
        self.progress()?;
        self.validate_geometry()?;
        drop(self.decoder.take());
        let mut terminal = self.terminal.take().ok_or(GhosttyError::InvalidSnapshot)?;
        // Reapply the local policy, which is not part of the native format.
        terminal.configure_scrollback(self.snapshot.limits)?;
        Ok(terminal)
    }
}

impl Drop for GhosttySnapshotRestore<'_> {
    fn drop(&mut self) {
        drop(self.decoder.take());
    }
}

impl GhosttyVt {
    pub(super) fn enable_snapshot_continuation(&mut self) -> Result<(), GhosttyError> {
        check("continuation_limit", unsafe {
            super::ghostty_terminal_set(
                self.terminal.as_ptr(),
                32,
                ptr::from_ref(&MAX_CONTINUATION_BYTES).cast(),
            )
        })
    }

    /// Two passes avoid an unbounded allocation from the SDK. No PTY or
    /// clipboard callbacks are registered by snapshot encode or restore.
    pub fn capture_snapshot(&self) -> Result<GhosttySnapshot, GhosttyError> {
        let mut needed = 0usize;
        let code = unsafe {
            ghostty_snapshot_encode_buf(self.terminal.as_ptr(), ptr::null_mut(), 0, &mut needed)
        };
        if code != OUT_OF_SPACE {
            check("snapshot_measure", code)?;
        }
        if needed == 0 {
            return Err(GhosttyError::InvalidSnapshot);
        }
        if needed > MAX_SNAPSHOT_BYTES {
            return Err(GhosttyError::SnapshotTooLarge);
        }
        let mut bytes = vec![0u8; needed];
        let mut written = 0usize;
        check("snapshot_encode", unsafe {
            ghostty_snapshot_encode_buf(
                self.terminal.as_ptr(),
                bytes.as_mut_ptr(),
                bytes.len(),
                &mut written,
            )
        })?;
        if written != needed {
            return Err(GhosttyError::InvalidOutput);
        }
        Ok(GhosttySnapshot {
            bytes,
            version: REQUIRED_VERSION,
            rows: self.rows,
            cols: self.cols,
            limits: self.configured_scrollback()?,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn restore(snapshot: &GhosttySnapshot) -> GhosttyVt {
        let mut restore = snapshot.begin_restore().unwrap();
        let mut previous = restore.advance(0).unwrap().consumed_bytes;
        for _ in 0..100_000 {
            let p = restore.advance(1).unwrap();
            assert!(p.consumed_bytes >= previous);
            previous = p.consumed_bytes;
            if p.complete {
                return restore.finish().unwrap();
            }
        }
        panic!("snapshot restore did not finish");
    }

    #[test]
    fn ghostty_snapshot_restores_grid_history_modes_and_alternate_screen() {
        let mut vt = GhosttyVt::new(5, 40).unwrap();
        vt.feed(b"old-anchor\r\n");
        for _ in 0..500 {
            vt.feed(b"history\r\n");
        }
        vt.feed(b"primary\x1b[?2004h\x1b[?1h\x1b[?1049h\x1b[Halternate");
        let snapshot = vt.capture_snapshot().unwrap();
        assert!(snapshot.byte_len() > 0);
        let mut restored = restore(&snapshot);
        assert_eq!(restored.dimensions(), vt.dimensions());
        assert_eq!(restored.modes().unwrap(), vt.modes().unwrap());
        assert!(restored.contents().unwrap().contains("alternate"));
        restored.feed(b"\x1b[?1049l");
        vt.feed(b"\x1b[?1049l");
        assert_eq!(restored.contents().unwrap(), vt.contents().unwrap());
        assert_eq!(restored.scrollback().unwrap(), vt.scrollback().unwrap());
        let first = -(restored.scrollback().unwrap().available as i32);
        assert_eq!(
            restored.visible_search_row_text(first).unwrap().as_deref(),
            Some("old-anchor")
        );
    }

    #[test]
    fn ghostty_snapshot_preserves_split_utf8_and_ansi_parser_state() {
        let mut vt = GhosttyVt::new(5, 40).unwrap();
        vt.feed(b"prefix ");
        let bytes = "貓".as_bytes();
        vt.feed(&bytes[..1]);
        let mut restored = restore(&vt.capture_snapshot().unwrap());
        vt.feed(&bytes[1..]);
        restored.feed(&bytes[1..]);
        vt.feed(b"\x1b[38;2;1;");
        restored.feed(b"\x1b[38;2;1;");
        restored = restore(&restored.capture_snapshot().unwrap());
        vt.feed(b"2;3mX");
        restored.feed(b"2;3mX");
        let a = vt.render_frame().unwrap();
        let b = restored.render_frame().unwrap();
        assert_eq!(
            a.rows.iter().map(|r| &r.cells).collect::<Vec<_>>(),
            b.rows.iter().map(|r| &r.cells).collect::<Vec<_>>()
        );
        assert_eq!(a.cursor, b.cursor);
        assert!(restored.contents().unwrap().contains("prefix 貓X"));
    }

    #[test]
    fn ghostty_snapshot_cancellation_and_truncation_do_not_publish_state() {
        let mut vt = GhosttyVt::new(5, 40).unwrap();
        vt.feed(b"live");
        for _ in 0..500 {
            vt.feed(b"history\r\n");
        }
        let snapshot = vt.capture_snapshot().unwrap();
        let pending = snapshot.begin_restore().unwrap();
        assert!(matches!(
            pending.finish(),
            Err(GhosttyError::SnapshotNotReady)
        ));
        let mut bad = vt.capture_snapshot().unwrap();
        bad.bytes.truncate(bad.bytes.len() - 1);
        match bad.begin_restore() {
            Err(_) => {}
            Ok(mut restore) => {
                let mut rejected = false;
                for _ in 0..100_000 {
                    match restore.advance(1) {
                        Err(_) => {
                            rejected = true;
                            break;
                        }
                        Ok(p) if p.complete => panic!("truncated snapshot accepted"),
                        Ok(_) => {}
                    }
                }
                assert!(rejected);
            }
        }
        let mut trailing = vt.capture_snapshot().unwrap();
        trailing.bytes.push(0);
        match trailing.begin_restore() {
            Err(_) => {}
            Ok(mut restore) => {
                let mut rejected = false;
                for _ in 0..100_000 {
                    match restore.advance(16) {
                        Err(_) => {
                            rejected = true;
                            break;
                        }
                        Ok(p) if p.complete => panic!("trailing data accepted"),
                        Ok(_) => {}
                    }
                }
                assert!(rejected);
            }
        }
        assert_eq!(
            restore(&snapshot).contents().unwrap(),
            vt.contents().unwrap()
        );
    }
}
