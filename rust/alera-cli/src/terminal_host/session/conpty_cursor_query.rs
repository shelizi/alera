use memchr::memmem;

const QUERY: &[u8] = b"\x1b[6n";

/// ConPTY's initial cursor inheritance handshake belongs to the Host.
/// Remove exactly one query from the terminal output if the Host admits
/// its reply. On definitive enqueue rejection, preserve the original query
/// in its original position for downstream handling; never retry an
/// admitted write whose delivery may be uncertain. Hold at most three
/// prefix bytes across reads, and pass allocations through once settled.
#[derive(Default)]
pub(super) struct StartupCursorQuery {
    matched: u8,
}

impl StartupCursorQuery {
    pub(super) fn answered() -> Self {
        Self {
            matched: QUERY.len() as u8,
        }
    }

    pub(super) fn settled(&self) -> bool {
        self.matched as usize == QUERY.len()
    }

    pub(super) fn filter<E>(
        &mut self,
        mut data: Vec<u8>,
        reply: impl FnOnce() -> Result<(), E>,
    ) -> (Vec<u8>, Option<E>) {
        let matched = self.matched as usize;
        if matched == QUERY.len() || data.is_empty() {
            return (data, None);
        }
        if matched != 0 {
            let mut combined = Vec::with_capacity(matched + data.len());
            combined.extend_from_slice(&QUERY[..matched]);
            combined.append(&mut data);
            data = combined;
        }
        if let Some(index) = memmem::find(&data, QUERY) {
            *self = Self::answered();
            return match reply() {
                Ok(()) => {
                    data.drain(index..index + QUERY.len());
                    (data, None)
                }
                Err(error) => (data, Some(error)),
            };
        }
        self.matched = 0;
        for count in (1..=data.len().min(QUERY.len() - 1)).rev() {
            if data.ends_with(&QUERY[..count]) {
                self.matched = count as u8;
                data.truncate(data.len() - count);
                break;
            }
        }
        (data, None)
    }

    /// Preserve an incomplete unrelated escape sequence on normal EOF.
    pub(super) fn finish(&mut self) -> Vec<u8> {
        let matched = self.matched as usize;
        *self = Self::answered();
        if matched == QUERY.len() {
            Vec::new()
        } else {
            QUERY[..matched].to_vec()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn accept() -> Result<(), ()> {
        Ok(())
    }

    fn filter_chunks(data: &[u8], size: usize) -> (Vec<u8>, usize) {
        let mut matcher = StartupCursorQuery::default();
        let mut output = Vec::new();
        let mut replies = 0;
        for chunk in data.chunks(size) {
            let (bytes, error) = matcher.filter(chunk.to_vec(), || {
                replies += 1;
                accept()
            });
            output.extend(bytes);
            assert_eq!(error, None);
            assert_eq!(matcher.filter(Vec::new(), accept), (Vec::new(), None));
        }
        output.extend(matcher.finish());
        assert!(matcher.finish().is_empty());
        (output, replies)
    }

    #[test]
    fn removes_first_query_across_every_split_and_preserves_second() {
        let data = b"before\x1b[6nafter\x1b[6n";
        for size in 1..=data.len() {
            assert_eq!(
                filter_chunks(data, size),
                (b"beforeafter\x1b[6n".to_vec(), 1),
                "chunk size {size}"
            );
        }
    }

    #[test]
    fn suppresses_fragmented_query_only() {
        let mut matcher = StartupCursorQuery::default();
        assert_eq!(
            matcher.filter(b"\x1b[".to_vec(), accept),
            (Vec::new(), None)
        );
        assert!(!matcher.settled());
        assert_eq!(matcher.filter(b"6n".to_vec(), accept), (Vec::new(), None));
        assert!(matcher.settled());
        assert_eq!(
            matcher.filter(QUERY.to_vec(), || panic!("second reply")),
            (QUERY.to_vec(), None::<()>)
        );
    }

    #[test]
    fn mismatch_and_overlapping_escapes_are_preserved() {
        let data = b"\x1b\x1b[6x\x1b[\x1b[6\x1b[6n\x1b[6n";
        for size in 1..=data.len() {
            assert_eq!(
                filter_chunks(data, size),
                (b"\x1b\x1b[6x\x1b[\x1b[6\x1b[6n".to_vec(), 1)
            );
        }
    }

    #[test]
    fn flushes_unmatched_tail_at_exit_and_does_not_rearm() {
        for count in 0..QUERY.len() {
            let mut matcher = StartupCursorQuery::default();
            let mut data = b"output".to_vec();
            data.extend_from_slice(&QUERY[..count]);
            assert_eq!(matcher.filter(data, accept), (b"output".to_vec(), None));
            assert_eq!(matcher.finish(), QUERY[..count]);
            assert_eq!(
                matcher.filter(QUERY.to_vec(), accept),
                (QUERY.to_vec(), None)
            );
        }
    }

    #[test]
    fn restored_session_passes_through_without_allocation() {
        let mut matcher = StartupCursorQuery::answered();
        let data = b"output\x1b[6n".to_vec();
        let ptr = data.as_ptr();
        let (data, error) = matcher.filter(data, || panic!("restored query must pass through"));
        assert_eq!(error, None::<()>);
        assert_eq!(data, b"output\x1b[6n");
        assert_eq!(data.as_ptr(), ptr);
    }

    #[test]
    fn enqueue_rejection_preserves_exact_stream_and_never_attempts_second_reply() {
        let data = b"prefix\x1b[6nmiddle\x1b[6nsuffix";
        for size in 1..=data.len() {
            let mut matcher = StartupCursorQuery::default();
            let mut output = Vec::new();
            let mut attempted = 0;
            let mut rejected = 0;
            for chunk in data.chunks(size) {
                let (bytes, error) = matcher.filter(chunk.to_vec(), || {
                    attempted += 1;
                    Err("queue full")
                });
                output.extend(bytes);
                if let Some(error) = error {
                    assert_eq!(error, "queue full");
                    rejected += 1;
                }
            }
            output.extend(matcher.finish());
            assert_eq!(output, data, "size {size}");
            assert_eq!((attempted, rejected), (1, 1), "size {size}");
        }
    }

    #[test]
    fn admission_against_a_real_bounded_channel_controls_query_ownership() {
        use std::sync::mpsc::{TrySendError, sync_channel};
        let response = b"\x1b[1;1R";
        for full in [false, true] {
            let (tx, rx) = sync_channel(1);
            if full {
                tx.try_send(b"queued user input".as_slice()).unwrap();
            }
            let mut matcher = StartupCursorQuery::default();
            let (data, error) = matcher.filter(QUERY.to_vec(), || tx.try_send(response.as_slice()));
            if full {
                assert!(matches!(error, Some(TrySendError::Full(_))));
                assert_eq!(data, QUERY);
                assert_eq!(rx.try_recv().unwrap(), b"queued user input");
            } else {
                assert!(error.is_none());
                assert!(data.is_empty());
                assert_eq!(rx.try_recv().unwrap(), response);
            }
            assert!(rx.try_recv().is_err());
            assert_eq!(
                matcher.filter(QUERY.to_vec(), || panic!("later query")),
                (QUERY.to_vec(), None::<()>)
            );
        }
    }

    #[test]
    fn disconnected_writer_preserves_initial_query() {
        let (tx, rx) = std::sync::mpsc::sync_channel::<Vec<u8>>(1);
        drop(rx);
        let mut matcher = StartupCursorQuery::default();
        let (data, error) = matcher.filter(QUERY.to_vec(), || tx.try_send(b"\x1b[1;1R".to_vec()));
        assert!(matches!(
            error,
            Some(std::sync::mpsc::TrySendError::Disconnected(_))
        ));
        assert_eq!(data, QUERY);
    }

    #[test]
    fn binary_streams_preserve_every_byte_except_first_query() {
        let mut random = 0xface_1234_u32;
        for trial in 0..96 {
            let mut data = Vec::new();
            for index in 0..4096 {
                random ^= random << 13;
                random ^= random >> 17;
                random ^= random << 5;
                data.push(random as u8);
                if index % 127 == 0 {
                    data.extend_from_slice(b"\x1b[6x\x1b[");
                }
                if trial % 2 == 0 && index == trial * 31 {
                    data.extend_from_slice(QUERY);
                }
            }
            data.extend_from_slice(&QUERY[..trial % QUERY.len()]);
            let mut expected = data.clone();
            let replies = if let Some(index) = memmem::find(&expected, QUERY) {
                expected.drain(index..index + QUERY.len());
                1
            } else {
                0
            };
            assert_eq!(
                filter_chunks(&data, trial % 29 + 1),
                (expected, replies),
                "trial {trial}"
            );
        }
    }
}
