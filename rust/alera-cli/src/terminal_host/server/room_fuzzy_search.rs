//! Finds messages of the group chat in spite of typos. Every message is
//! compared, from the newest to the oldest, a few at a time and beside the
//! Host. When that takes too long, the answer says how far it came, and the
//! app goes on from there with the same two numbers it uses for more results.
use super::room_attachments::hide_paths;
use super::room_requests::stored;
use super::room_search::Asked;
use super::{ServerActor, ServerCommand};
use crate::terminal_host::host_error::{HostError, HostResult};
use alera_core::runtime::{RoomMessage, RoomSearch, RuntimeStore};
use serde_json::{json, Value};
use std::sync::Arc;
use std::time::{Duration, Instant};

pub(super) const MAX_FUZZY_TIME: Duration = Duration::from_secs(1);
/// Messages in memory at once.
const BATCH: i64 = 500;
/// A place among the results is the rank of a match and then its age. As one
/// number it stays exact in a browser, and it does not move when a message
/// comes or goes.
const AGE_BITS: u32 = 40;

#[derive(Clone, Copy)]
struct FoldedChar {
    value: char,
    /// The character of the message it comes from.
    index: usize,
}

fn folded_chars(text: &str) -> Vec<FoldedChar> {
    text.chars()
        .enumerate()
        .flat_map(|(index, character)| {
            character
                .to_lowercase()
                .map(move |value| FoldedChar { value, index })
        })
        .collect()
}

fn folded(text: &str) -> String {
    text.chars().flat_map(char::to_lowercase).collect()
}

struct Word {
    chars: Vec<char>,
    /// Typos that still count as this word.
    allowed: usize,
    /// One more than the typos, so one of them is untouched in every match.
    pieces: Vec<String>,
}

impl Word {
    fn new(word: &str) -> Self {
        let chars: Vec<char> = folded(word).chars().collect();
        let is_cjk = |character: &char| {
            matches!(
                character,
                '\u{3040}'..='\u{30ff}' | '\u{3400}'..='\u{9fff}' | '\u{ac00}'..='\u{d7af}'
            )
        };
        let allowed = match chars.len() {
            2.. if chars.iter().all(is_cjk) => 1,
            0..=2 => 0,
            3..=5 => 1,
            _ => 2,
        };
        let pieces = chars
            .chunks(chars.len().div_ceil(allowed + 1).max(1))
            .map(|piece| piece.iter().collect())
            .collect();
        Self {
            chars,
            allowed,
            pieces,
        }
    }

    /// The typos of the closest place in the text, and where it is.
    fn closest(&self, text: &[FoldedChar]) -> Option<(usize, (usize, usize))> {
        #[derive(Clone, Copy)]
        struct Cell {
            cost: usize,
            start: usize,
        }
        let columns = text.len();
        let mut previous: Vec<Cell> = (0..=columns).map(|start| Cell { cost: 0, start }).collect();
        let mut current = previous.clone();
        for (row, wanted) in self.chars.iter().enumerate() {
            current[0] = Cell {
                cost: row + 1,
                start: 0,
            };
            for column in 1..=columns {
                let step = |cell: Cell, cost: usize| Cell {
                    cost: cell.cost + cost,
                    start: cell.start,
                };
                let differs = usize::from(*wanted != text[column - 1].value);
                current[column] = [
                    step(current[column - 1], 1),
                    step(previous[column], 1),
                    step(previous[column - 1], differs),
                ]
                .into_iter()
                .min_by_key(|cell| (cell.cost, column.saturating_sub(cell.start)))?;
            }
            std::mem::swap(&mut previous, &mut current);
        }
        let (cost, _, start, end) = (1..=columns)
            .map(|end| {
                let cell = previous[end];
                (cell.cost, end.saturating_sub(cell.start), cell.start, end)
            })
            .filter(|(cost, length, ..)| *cost <= self.allowed && *length > 0)
            .min_by_key(|(cost, length, start, _)| (*cost, *length, *start))?;
        Some((cost, (text[start].index, text[end - 1].index + 1)))
    }
}

/// The words somebody looks for.
struct Words {
    whole: String,
    each: Vec<Word>,
}

impl Words {
    fn new(text: &str) -> Self {
        Self {
            whole: folded(text),
            each: text.split_whitespace().map(Word::new).collect(),
        }
    }

    /// The parts of a text that match, and how well: 0 for the very words, and
    /// more for each typo.
    fn find(&self, text: &str) -> Option<(u64, Vec<(usize, usize)>)> {
        let plain = folded(text);
        if let Some(at) = plain.find(&self.whole) {
            let start = plain[..at].chars().count();
            let end = start + self.whole.chars().count();
            let text = folded_chars(text);
            let last = end.checked_sub(1)?;
            return Some((0, vec![(text.get(start)?.index, text.get(last)?.index + 1)]));
        }
        // Cheap, and enough to pass over most messages.
        let possible = |word: &Word| word.pieces.iter().any(|piece| plain.contains(piece));
        if !self.each.iter().all(possible) {
            return None;
        }
        let text = folded_chars(text);
        let mut rank = 1;
        let mut ranges = Vec::with_capacity(self.each.len());
        for word in &self.each {
            let (cost, range) = word.closest(&text)?;
            rank += cost as u64;
            ranges.push(range);
        }
        ranges.sort_unstable();
        Some((rank, ranges))
    }
}

struct Hit {
    rank: u64,
    sequence: i64,
}

impl Hit {
    fn place(&self, snapshot: i64) -> u64 {
        (self.rank << AGE_BITS) | (snapshot - self.sequence).max(0) as u64
    }
}

/// The matches among these messages, newest first, and the oldest message
/// that was compared. At least one is, so whoever goes on always gets further.
fn compare(
    words: &Words,
    texts: &[(i64, String)],
    until: Option<Instant>,
) -> (Vec<Hit>, Option<i64>) {
    let mut hits = Vec::new();
    let mut oldest = None;
    for (sequence, text) in texts {
        if let Some((rank, _)) = words.find(text) {
            hits.push(Hit {
                rank,
                sequence: *sequence,
            });
        }
        oldest = Some(*sequence);
        if until.is_some_and(|until| Instant::now() >= until) {
            break;
        }
    }
    (hits, oldest)
}

pub(super) struct FuzzySearch {
    pub(super) search: RoomSearch,
    pub(super) limit: usize,
    /// The newest message that is looked at.
    pub(super) snapshot: Option<i64>,
    /// The first place that was not shown yet.
    pub(super) offset: u64,
}

pub struct FoundRoomMessages {
    /// The best one last, because an app shows a page from its end.
    messages: Vec<RoomMessage>,
    /// Where the next page begins.
    next: Option<(i64, u64)>,
    /// Older messages were not compared yet.
    unfinished: bool,
    project: Option<String>,
}

impl FuzzySearch {
    pub(super) async fn look(
        self,
        store: RuntimeStore,
        time: Duration,
    ) -> HostResult<FoundRoomMessages> {
        let snapshot = match self.snapshot {
            Some(snapshot) => snapshot,
            None => store.latest_room_sequence().await.map_err(stored)?,
        };
        // The places after the first page count among all messages, and the
        // first page only gives such a place when it came to the end in time.
        let until = (self.offset == 0).then(|| Instant::now() + time);
        let words = self.search.text.as_deref().unwrap_or_default();
        let words = Arc::new(Words::new(words));
        let mut hits = Vec::new();
        let mut upto = snapshot;
        let stopped = loop {
            let texts = store.room_search_texts(&self.search, upto, BATCH);
            let texts = texts.await.map_err(stored)?;
            let last = (texts.len() as i64) < BATCH;
            let end = texts.last().map(|(sequence, _)| *sequence);
            let words = words.clone();
            let compared = tokio::task::spawn_blocking(move || compare(&words, &texts, until));
            let (found, oldest) = compared
                .await
                .map_err(|error| HostError::state(format!("Room search stopped: {error}")))?;
            hits.extend(found);
            let Some(oldest) = oldest.filter(|oldest| !last || Some(*oldest) != end) else {
                break None;
            };
            if until.is_some_and(|until| Instant::now() >= until) {
                break Some(oldest);
            }
            upto = oldest - 1;
        };
        let next = match stopped {
            // The next page begins below this one, so what is ranked together
            // has to fit on it.
            Some(oldest) => {
                let more = hits.len() > self.limit;
                hits.truncate(self.limit);
                let shown = hits.last().filter(|_| more).map(|hit| hit.sequence);
                Some((shown.unwrap_or(oldest) - 1, 0))
            }
            None => {
                hits.retain(|hit| hit.place(snapshot) >= self.offset);
                hits.sort_unstable_by_key(|hit| hit.place(snapshot));
                let more = hits.len() > self.limit;
                hits.truncate(self.limit);
                let shown = hits.last().filter(|_| more);
                shown.map(|hit| (snapshot, hit.place(snapshot) + 1))
            }
        };
        hits.sort_unstable_by_key(|hit| std::cmp::Reverse(hit.place(snapshot)));
        let shown: Vec<i64> = hits.iter().map(|hit| hit.sequence).collect();
        let mut messages = store.room_messages_at(&shown).await.map_err(stored)?;
        for message in &mut messages {
            let found = words.find(&message.text);
            message.search_matches = found.map(|(_, ranges)| ranges).unwrap_or_default();
        }
        Ok(FoundRoomMessages {
            messages,
            // Nothing is older than the first message.
            next: next.filter(|(snapshot, _)| *snapshot > 0),
            unfinished: stopped.is_some_and(|oldest| oldest > 1),
            project: self.search.project,
        })
    }
}

impl ServerActor {
    /// False for any other search, which is answered at once.
    pub(super) async fn start_fuzzy_room_search(
        &self,
        client_id: u64,
        request_id: i64,
        request_type: &str,
        payload: &Value,
    ) -> HostResult<bool> {
        let for_phone = request_type.starts_with("mobile.");
        if for_phone {
            self.admit_mobile_management(client_id, request_type, payload)
                .await?;
        } else {
            self.require_desktop_app(client_id)?;
        }
        let Asked::Fuzzy(search) = Asked::read(payload)? else {
            return Ok(false);
        };
        let look = search.look(self.runtime_store.clone(), MAX_FUZZY_TIME);
        self.deferred_request_scheduler().schedule_typed(
            client_id,
            request_id,
            request_type,
            look,
            move |client_id, request_id, found| ServerCommand::RoomMessagesFound {
                client_id,
                request_id,
                for_phone,
                found: Box::new(found),
            },
        )?;
        Ok(true)
    }

    pub(super) async fn handle_room_messages_found(
        &self,
        client_id: u64,
        request_id: i64,
        for_phone: bool,
        found: HostResult<FoundRoomMessages>,
    ) {
        let mut answer = match found {
            Ok(found) => self.fuzzy_room_page(found).await,
            Err(error) => Err(error),
        };
        if let (true, Ok(answer)) = (for_phone, &mut answer) {
            hide_paths(answer);
        }
        self.finish_deferred_request(client_id, request_id, answer);
    }

    pub(super) async fn fuzzy_room_page(&self, found: FoundRoomMessages) -> HostResult<Value> {
        let more = found.next.is_some();
        let mut page = self
            .room_page(&found.messages, more, found.project.as_deref())
            .await?;
        page["searchLimited"] = json!(found.unfinished);
        if let Some((snapshot, offset)) = found.next {
            page["searchSnapshot"] = json!(snapshot);
            page["nextSearchOffset"] = json!(offset);
        }
        Ok(page)
    }
}

#[cfg(test)]
#[path = "room_fuzzy_search_tests.rs"]
mod tests;
