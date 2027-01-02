//! What one piece of work used: the tokens of its conversation, and its part
//! of the quota that the account lost in the same time.
use super::*;

/// How much a quota period rose around the work. The readings lie outside the
/// work, so the tokens of the same time decide which part belongs to it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct QuotaRise {
    pub(crate) from: i64,
    pub(crate) until: i64,
    pub(crate) percent: f64,
}

/// The rises of one account, by the name under which quotas are kept.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct AccountRise {
    pub(crate) account_key: String,
    pub(crate) week: Option<QuotaRise>,
    pub(crate) session: Option<QuotaRise>,
    pub(crate) week_per_session: Option<f64>,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct SessionUse {
    pub(crate) account_key: String,
    pub(crate) model: String,
    pub(crate) input: u64,
    pub(crate) cached_input: u64,
    pub(crate) cache_creation: u64,
    pub(crate) output: u64,
    pub(crate) week_percent: Option<f64>,
    pub(crate) session_percent: Option<f64>,
    pub(crate) shared: bool,
    pub(crate) ran_build_or_test: bool,
}

fn line_ran_build_or_test(line: &str) -> bool {
    let lower = line.to_ascii_lowercase();
    let has_cmd_token = [
        "cargo test",
        "cargo build",
        "cargo check",
        "flutter test",
        "flutter build",
        "make test",
    ]
    .iter()
    .any(|cmd| lower.contains(cmd));
    if !has_cmd_token {
        return false;
    }
    let Ok(val) = serde_json::from_str::<Value>(line) else {
        return false;
    };
    let is_command = |v: &Value| {
        v.as_str().is_some_and(|s| {
            let s = s.to_ascii_lowercase();
            [
                "cargo test",
                "cargo build",
                "cargo check",
                "flutter test",
                "flutter build",
                "make test",
            ]
            .iter()
            .any(|cmd| s.contains(cmd))
        })
    };
    // Only inspect structured tool-command fields, never prompt or reply prose.
    if val.get("command").is_some_and(is_command)
        || val.pointer("/input/command").is_some_and(is_command)
        || val.pointer("/payload/command").is_some_and(is_command)
        || val.pointer("/input/CommandLine").is_some_and(is_command)
    {
        return true;
    }
    val.pointer("/message/content")
        .and_then(Value::as_array)
        .is_some_and(|items| {
            items.iter().any(|item| {
                item.get("type").and_then(Value::as_str) == Some("tool_use")
                    && (item.pointer("/input/command").is_some_and(is_command)
                        || item.pointer("/input/cmd").is_some_and(is_command))
            })
        })
}

fn files_ran_build_or_test(paths: &[PathBuf]) -> bool {
    use std::io::BufRead;
    for path in paths {
        let Ok(file) = std::fs::File::open(path) else {
            continue;
        };
        for line in std::io::BufReader::new(file).lines().map_while(Result::ok) {
            if line_ran_build_or_test(&line) {
                return true;
            }
        }
    }
    false
}

/// Quotas do not count every token alike. These are the usual proportions of
/// the prices: a cached token costs a tenth, an output token five times as much.
fn fallback_weight(totals: &UsageTokenTotals) -> f64 {
    totals.uncached_input_tokens as f64
        + totals.cache_creation_tokens as f64
        + totals.cached_input_tokens as f64 * 0.1
        + totals.output_tokens as f64 * 5.0
}

/// Reads the transcripts of the Agent. None when it keeps none that can be
/// read, or when the conversation is not among them.
pub(crate) async fn read_session_use(
    agent: &str,
    claude_profiles: Value,
    session: String,
    from: i64,
    until: i64,
    rises: Vec<AccountRise>,
) -> Option<SessionUse> {
    let provider = [
        UsageProvider::Claude,
        UsageProvider::Codex,
        UsageProvider::Grok,
    ]
    .into_iter()
    .find(|provider| provider.as_str() == agent)?;
    let request = UsageRequest {
        since_day: String::new(),
        until_day: String::new(),
        include_grok: provider == UsageProvider::Grok,
        grok_executable_path: None,
        claude_default_enabled: true,
        claude_profiles: serde_json::from_value(claude_profiles).unwrap_or_default(),
    };
    let mut sources = resolve_sources(&request).await.ok()?;
    sources.retain(|source| source.provider == provider);
    let (rates, _) = pricing::load_rates().await;
    tokio::task::spawn_blocking(move || {
        sources
            .iter()
            .find_map(|source| session_use(source, &session, from, until, &rises, &rates))
    })
    .await
    .ok()?
}

fn session_use(
    source: &UsageSourceConfig,
    session: &str,
    from: i64,
    until: i64,
    rises: &[AccountRise],
    rates: &pricing::RateTable,
) -> Option<SessionUse> {
    // A short text would be found in the paths of others.
    if session.len() < 8 || !source.directory.is_dir() {
        return None;
    }
    let account_key = crate::agent_quota::history_account(&source.account_id)
        .unwrap_or_else(|| "default".to_string());
    let rise = rises.iter().find(|rise| rise.account_key == account_key);
    let [week, five_hours] = [
        rise.and_then(|rise| rise.week),
        rise.and_then(|rise| rise.session),
    ];
    let earliest = [week, five_hours]
        .into_iter()
        .flatten()
        .map(|rise| rise.from)
        .fold(from, i64::min);
    let (files, _) = list_transcript_files(&source.directory, earliest, source.provider);
    // Subagents write files of their own below the name of the conversation.
    let is_own = |path: &Path| {
        path.strip_prefix(&source.directory)
            .is_ok_and(|path| path.to_string_lossy().contains(session))
    };
    if !files.iter().any(|path| is_own(path)) {
        return None;
    }
    let mut seen = HashSet::new();
    let mut own = UsageTokenTotals::default();
    let mut models: HashMap<String, f64> = HashMap::new();
    let (mut week_all, mut five_hours_all, mut own_weight) = (0.0, 0.0, 0.0);
    // The files of the work first, so that a line that was copied into another
    // conversation counts for the work.
    let (own_files, others): (Vec<_>, Vec<_>) = files.into_iter().partition(|path| is_own(path));
    let own_count = own_files.len();
    for (index, path) in own_files.iter().chain(&others).enumerate() {
        let Some(records) = read_file_records(path, source.provider) else {
            if index < own_count {
                return None;
            }
            continue;
        };
        for record in records {
            if record
                .dedupe_key
                .as_ref()
                .is_some_and(|key| !seen.insert(key.clone()))
            {
                continue;
            }
            let at = record.timestamp_ms;
            let counts = pricing::quota_weight(rates, &record)
                .unwrap_or_else(|| fallback_weight(&record.totals));
            for (rise, all) in [(week, &mut week_all), (five_hours, &mut five_hours_all)] {
                if rise.is_some_and(|rise| (rise.from..=rise.until).contains(&at)) {
                    *all += counts;
                }
            }
            if index < own_count && (from..=until).contains(&at) {
                own.add(&record.totals);
                own_weight += counts;
                *models.entry(record.model).or_default() += counts;
            }
        }
    }
    if own_weight <= 0.0 {
        return None;
    }
    let part =
        |rise: Option<QuotaRise>, all: f64| Some(rise?.percent * own_weight / all.max(own_weight));
    let (model, _) = models
        .into_iter()
        .max_by(|(_, left), (_, right)| left.total_cmp(right))?;
    let session_percent = part(five_hours, five_hours_all);
    let week_percent = session_percent
        .filter(|value| *value > 0.0)
        .zip(rise.and_then(|rise| rise.week_per_session))
        .map(|(session, per_session)| session * per_session / 100.0)
        .or_else(|| part(week, week_all));
    let ran_build_or_test = files_ran_build_or_test(&own_files);
    Some(SessionUse {
        account_key,
        model,
        input: own.uncached_input_tokens,
        cached_input: own.cached_input_tokens,
        cache_creation: own.cache_creation_tokens,
        output: own.output_tokens,
        week_percent,
        session_percent,
        shared: week_all.max(five_hours_all) > own_weight * 1.001,
        ran_build_or_test,
    })
}

/// Byte cap shared across all files read in one turn-usage scan. Exceeding it
/// returns `TooLarge` (no data) instead of emitting partial token counts.
pub(crate) const MAX_TAIL_SCAN_BYTES: u64 = 128 * 1024 * 1024;
const TAIL_CHUNK_BYTES: usize = 64 * 1024;
const MTIME_SKEW_MS: i64 = 60_000;

/// Token usage for one turn window `[from_ms..=until_ms]`, computed statelessly
/// from the tail of main and subagent transcript files.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct TurnTokens {
    pub(crate) account_key: String,
    pub(crate) model: String,
    pub(crate) input: u64,
    pub(crate) cached_input: u64,
    pub(crate) cache_creation: u64,
    pub(crate) output: u64,
    pub(crate) weight: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum TurnReadResult {
    Tokens(TurnTokens),
    TooLarge,
    NoData,
}

/// Reads complete newline-terminated lines from the end of `path` moving
/// backward in `TAIL_CHUNK_BYTES` chunks, charging every byte read against
/// `budget`. Returns `Err(())` when `budget` would be exceeded.
fn for_each_line_backward(
    path: &Path,
    budget: &mut u64,
    mut on_line: impl FnMut(&str) -> bool,
) -> Result<bool, ()> {
    use std::io::{Read, Seek, SeekFrom};
    let mut file = std::fs::File::open(path).map_err(|_| ())?;
    let file_len = file.metadata().map_err(|_| ())?.len();
    let mut pos = file_len;
    let mut remainder: Vec<u8> = Vec::new();
    let mut reached_start = file_len == 0;
    while pos > 0 {
        let to_read = pos.min(TAIL_CHUNK_BYTES as u64);
        if to_read > *budget {
            return Err(());
        }
        *budget -= to_read;
        pos -= to_read;
        file.seek(SeekFrom::Start(pos)).map_err(|_| ())?;
        let mut chunk = vec![0u8; to_read as usize];
        file.read_exact(&mut chunk).map_err(|_| ())?;
        if !remainder.is_empty() {
            chunk.extend_from_slice(&remainder);
            remainder.clear();
        }
        let mut lines = chunk.rsplit(|&b| b == b'\n');
        // `rsplit` walks from right to left, so `next_back()` pulls the leftmost
        // fragment that may be split across the preceding chunk boundary.
        let first_segment = if pos > 0 { lines.next_back() } else { None };
        let mut stop = false;
        for raw in lines {
            if raw.is_empty() {
                continue;
            }
            let Ok(text) = std::str::from_utf8(raw) else {
                continue;
            };
            let line = text.trim_end_matches('\r');
            if !line.is_empty() && !on_line(line) {
                stop = true;
                break;
            }
        }
        if stop {
            return Ok(false);
        }
        if let Some(frag) = first_segment {
            remainder.extend_from_slice(frag);
        }
        if pos == 0 {
            reached_start = true;
            if !remainder.is_empty() {
                if let Ok(text) = std::str::from_utf8(&remainder) {
                    let line = text.trim_end_matches('\r');
                    if !line.is_empty() {
                        let _ = on_line(line);
                    }
                }
            }
        }
    }
    Ok(reached_start)
}

fn parse_codex_total_usage(line: &str) -> Option<(i64, UsageTokenTotals)> {
    let record: Value = serde_json::from_str(line).ok()?;
    if record.get("type").and_then(Value::as_str) != Some("event_msg") {
        return None;
    }
    let payload = record.get("payload")?;
    if payload.get("type").and_then(Value::as_str) != Some("token_count") {
        return None;
    }
    let total = payload.get("info")?.get("total_token_usage")?;
    let ts = chrono::DateTime::parse_from_rfc3339(record.get("timestamp")?.as_str()?)
        .ok()?
        .timestamp_millis();
    let input = total
        .get("input_tokens")
        .and_then(Value::as_u64)
        .unwrap_or_default();
    let cached = total
        .get("cached_input_tokens")
        .and_then(Value::as_u64)
        .unwrap_or_default();
    let cache_creation = total
        .get("cache_write_input_tokens")
        .and_then(Value::as_u64)
        .unwrap_or_default();
    let output = total
        .get("output_tokens")
        .and_then(Value::as_u64)
        .unwrap_or_default();
    Some((
        ts,
        UsageTokenTotals {
            uncached_input_tokens: input.saturating_sub(cached.saturating_add(cache_creation)),
            cached_input_tokens: cached,
            cache_creation_tokens: cache_creation,
            output_tokens: output,
            reasoning_tokens: total
                .get("reasoning_output_tokens")
                .and_then(Value::as_u64)
                .unwrap_or_default()
                .min(output),
        },
    ))
}

fn read_codex_file_backward(
    path: &Path,
    from_ms: i64,
    until_ms: i64,
    budget: &mut u64,
) -> Result<Option<(UsageTokenTotals, String)>, ()> {
    let mut latest: Option<UsageTokenTotals> = None;
    let mut baseline: Option<UsageTokenTotals> = None;
    let mut model = String::new();
    let reached_start = for_each_line_backward(path, budget, |line| {
        if !might_carry_usage(line, UsageProvider::Codex) {
            return true;
        }
        if line.contains("\"turn_context\"") && model.is_empty() {
            if let Ok(record) = serde_json::from_str::<Value>(line) {
                if let Some(m) = record.pointer("/payload/model").and_then(Value::as_str) {
                    model = m.to_string();
                }
            }
            return true;
        }
        if let Some((ts, total)) = parse_codex_total_usage(line) {
            if ts > until_ms {
                return true;
            }
            if ts >= from_ms {
                if latest.is_none() {
                    latest = Some(total);
                }
                return true;
            }
            // First record strictly before `from_ms` while scanning backward is
            // the baseline immediately preceding this turn.
            baseline = Some(total);
            return false;
        }
        true
    })?;
    let Some(latest) = latest else {
        return Ok(None);
    };
    let base = match baseline {
        Some(base) => base,
        None if reached_start => UsageTokenTotals::default(),
        // Without a baseline and without reaching start of file we cannot compute
        // an exact cumulative delta.
        None => return Ok(None),
    };
    Ok(Some((
        UsageTokenTotals {
            uncached_input_tokens: latest
                .uncached_input_tokens
                .saturating_sub(base.uncached_input_tokens),
            cached_input_tokens: latest
                .cached_input_tokens
                .saturating_sub(base.cached_input_tokens),
            cache_creation_tokens: latest
                .cache_creation_tokens
                .saturating_sub(base.cache_creation_tokens),
            output_tokens: latest.output_tokens.saturating_sub(base.output_tokens),
            reasoning_tokens: latest
                .reasoning_tokens
                .saturating_sub(base.reasoning_tokens),
        },
        model,
    )))
}

fn read_turn_tokens_in_sources(
    sources: &[UsageSourceConfig],
    provider: UsageProvider,
    session: &str,
    from_ms: i64,
    until_ms: i64,
    rates: &pricing::RateTable,
    max_bytes: u64,
) -> TurnReadResult {
    if session.len() < 8 {
        return TurnReadResult::NoData;
    }
    let mut budget = max_bytes;
    let mut seen: HashSet<String> = HashSet::new();
    let mtime_cutoff = from_ms.saturating_sub(MTIME_SKEW_MS);
    for source in sources {
        if !source.directory.is_dir() {
            continue;
        }
        let (files, _) = list_transcript_files(&source.directory, mtime_cutoff, provider);
        let own_files: Vec<PathBuf> = files
            .into_iter()
            .filter(|path| {
                path.strip_prefix(&source.directory)
                    .is_ok_and(|rel| rel.to_string_lossy().contains(session))
            })
            .collect();
        if own_files.is_empty() {
            continue;
        }
        let account_key = crate::agent_quota::history_account(&source.account_id)
            .unwrap_or_else(|| "default".to_string());
        let mut totals = UsageTokenTotals::default();
        let mut weight = 0.0;
        let mut models: HashMap<String, f64> = HashMap::new();
        for path in &own_files {
            if provider == UsageProvider::Codex {
                match read_codex_file_backward(path, from_ms, until_ms, &mut budget) {
                    Ok(Some((delta, model))) => {
                        let w = fallback_weight(&delta);
                        totals.add(&delta);
                        weight += w;
                        if !model.is_empty() {
                            *models.entry(model).or_default() += w.max(1.0);
                        }
                    }
                    Ok(None) => {}
                    Err(()) => return TurnReadResult::TooLarge,
                }
                continue;
            }
            let scan = for_each_line_backward(path, &mut budget, |line| {
                if !might_carry_usage(line, provider) {
                    return true;
                }
                let records = match provider {
                    UsageProvider::Claude => parse_claude_line(line).into_iter().collect(),
                    UsageProvider::Grok => parse_grok_line(line),
                    UsageProvider::Codex => Vec::new(),
                };
                for record in records {
                    if record.timestamp_ms < from_ms {
                        return false;
                    }
                    if record.timestamp_ms > until_ms {
                        continue;
                    }
                    if record
                        .dedupe_key
                        .as_ref()
                        .is_some_and(|key| !seen.insert(key.clone()))
                    {
                        continue;
                    }
                    let w = pricing::quota_weight(rates, &record)
                        .unwrap_or_else(|| fallback_weight(&record.totals));
                    totals.add(&record.totals);
                    weight += w;
                    if !record.model.is_empty() {
                        *models.entry(record.model).or_default() += w.max(1.0);
                    }
                }
                true
            });
            if scan.is_err() {
                return TurnReadResult::TooLarge;
            }
        }
        if totals.total() == 0 {
            return TurnReadResult::NoData;
        }
        let model = models
            .into_iter()
            .max_by(|(_, a), (_, b)| a.total_cmp(b))
            .map(|(m, _)| m)
            .unwrap_or_default();
        return TurnReadResult::Tokens(TurnTokens {
            account_key,
            model,
            input: totals.uncached_input_tokens,
            cached_input: totals.cached_input_tokens,
            cache_creation: totals.cache_creation_tokens,
            output: totals.output_tokens,
            weight,
        });
    }
    TurnReadResult::NoData
}

/// Statelessly computes token usage for `[from_ms..=until_ms]` across main and
/// subagent files of one conversation by reading backward from EOF.
pub(crate) async fn read_turn_tokens(
    agent: &str,
    claude_profiles: Value,
    session: String,
    from_ms: i64,
    until_ms: i64,
) -> TurnReadResult {
    let Some(provider) = [
        UsageProvider::Claude,
        UsageProvider::Codex,
        UsageProvider::Grok,
    ]
    .into_iter()
    .find(|provider| provider.as_str() == agent) else {
        return TurnReadResult::NoData;
    };
    let request = UsageRequest {
        since_day: String::new(),
        until_day: String::new(),
        include_grok: provider == UsageProvider::Grok,
        grok_executable_path: None,
        claude_default_enabled: true,
        claude_profiles: serde_json::from_value(claude_profiles).unwrap_or_default(),
    };
    let Ok(mut sources) = resolve_sources(&request).await else {
        return TurnReadResult::NoData;
    };
    sources.retain(|source| source.provider == provider);
    let (rates, _) = pricing::cached_rates_for_native_usage().await;
    tokio::task::spawn_blocking(move || {
        read_turn_tokens_in_sources(
            &sources,
            provider,
            &session,
            from_ms,
            until_ms,
            &rates,
            MAX_TAIL_SCAN_BYTES,
        )
    })
    .await
    .unwrap_or(TurnReadResult::NoData)
}

#[cfg(test)]
mod work_usage_tests {
    use super::*;

    const OWN: &str = "2807512d-f440-4f4d-a575-f5763d2e0bfc";
    const OTHER: &str = "91c2b34e-1111-4f4d-a575-f5763d2e0bfc";

    fn line(session: &str, message: &str, at: i64, output: u64) -> String {
        let time = Utc.timestamp_millis_opt(at).unwrap().to_rfc3339();
        json!({
            "type": "assistant",
            "timestamp": time,
            "sessionId": session,
            "requestId": "request",
            "message": {
                "id": message,
                "model": "claude-opus-5",
                "usage": {"input_tokens": 0, "output_tokens": output}
            }
        })
        .to_string()
    }

    fn source(directory: &Path) -> UsageSourceConfig {
        UsageSourceConfig {
            provider: UsageProvider::Claude,
            account_id: "default".into(),
            display_name: "Default".into(),
            directory: directory.to_path_buf(),
        }
    }

    #[test]
    fn work_at_the_same_time_shares_the_quota_by_tokens() {
        let dir = tempfile::tempdir().unwrap();
        let project = dir.path().join("project");
        let subagents = project.join(OWN).join("subagents");
        std::fs::create_dir_all(&subagents).unwrap();
        // Files are kept with a clock that may lag a little.
        let start = now_millis() - 60_000;
        let write =
            |path: PathBuf, lines: &[String]| std::fs::write(path, lines.join("\n")).unwrap();
        write(
            project.join(format!("{OWN}.jsonl")),
            &[
                line(OWN, "before", start - 5_000, 900),
                line(OWN, "one", start, 100),
                // Written twice while it was streamed.
                line(OWN, "one", start, 100),
            ],
        );
        write(
            subagents.join("agent-1.jsonl"),
            &[line(OWN, "two", start + 10, 200)],
        );
        write(
            project.join(format!("{OTHER}.jsonl")),
            &[line(OTHER, "three", start + 20, 300)],
        );
        let rise = |from| QuotaRise {
            from,
            until: start + 1_000,
            percent: 6.0,
        };
        let rises = [AccountRise {
            account_key: "default".into(),
            week: Some(rise(start)),
            // This reading is older, so the earlier message counts too.
            session: Some(rise(start - 10_000)),
            week_per_session: None,
        }];
        let used = session_use(
            &source(dir.path()),
            OWN,
            start,
            start + 100,
            &rises,
            &Default::default(),
        )
        .unwrap();
        assert_eq!(used.output, 300);
        assert_eq!(used.model, "claude-opus-5");
        assert!(used.shared);
        assert!((used.week_percent.unwrap() - 3.0).abs() < 1e-9);
        assert!((used.session_percent.unwrap() - 1.2).abs() < 1e-9);

        // Another account lost this quota, or nobody read it.
        let none = session_use(
            &source(dir.path()),
            OWN,
            start,
            start + 100,
            &[],
            &Default::default(),
        )
        .unwrap();
        assert_eq!((none.week_percent, none.shared), (None, false));
    }

    #[test]
    fn modeled_cache_prices_and_five_hour_weight_drive_the_week() {
        let dir = tempfile::tempdir().unwrap();
        let start = now_millis() - 30_000;
        let transcript = |id: &str, model: &str, long: u64| {
            let mut row: Value = serde_json::from_str(&line(id, id, start, 1)).unwrap();
            row["message"]["model"] = json!(model);
            row["message"]["usage"] = json!({
                "input_tokens": 10, "cache_read_input_tokens": 100, "output_tokens": 10,
                "cache_creation_input_tokens": 50, "cache_creation": {
                    "ephemeral_5m_input_tokens": 50 - long, "ephemeral_1h_input_tokens": long
                }
            });
            std::fs::write(dir.path().join(format!("{id}.jsonl")), row.to_string()).unwrap();
        };
        let rates = pricing::parse_rate_table(&json!({
            "claude-opus-test": {"input_cost_per_token": 0.000005, "output_cost_per_token": 0.000025,
                                 "cache_read_input_token_cost": 0.0000005},
            "claude-sonnet-test": {"input_cost_per_token": 0.000001, "output_cost_per_token": 0.000004,
                                   "cache_read_input_token_cost": 0.0000002}
        }));
        transcript(OWN, "claude-opus-test", 50);
        transcript(OTHER, "claude-sonnet-test", 0);
        let measured = QuotaRise {
            from: start,
            until: start + 100,
            percent: 10.0,
        };
        let rises = [AccountRise {
            account_key: "default".to_string(),
            week: Some(QuotaRise {
                percent: 0.0,
                ..measured
            }),
            session: Some(measured),
            week_per_session: Some(12.0),
        }];
        let used =
            session_use(&source(dir.path()), OWN, start, start + 100, &rises, &rates).unwrap();
        let share = 10.0 * 850.0 / (850.0 + 132.5);
        assert!((used.session_percent.unwrap() - share).abs() < 1e-9);
        assert!((used.week_percent.unwrap() - share * 0.12).abs() < 1e-9);
    }

    #[test]
    fn a_conversation_that_cannot_be_read_has_no_data() {
        let dir = tempfile::tempdir().unwrap();
        let read = |session: &str| {
            session_use(
                &source(dir.path()),
                session,
                0,
                i64::MAX,
                &[],
                &Default::default(),
            )
        };
        assert_eq!(read(OWN), None);
        std::fs::write(dir.path().join(format!("{OWN}.jsonl")), "{}").unwrap();
        assert_eq!(read(OWN), None);
        assert_eq!(read("2807"), None);
    }

    #[test]
    fn tail_backward_reads_window_includes_subagents_dedupes_and_enforces_byte_cap() {
        let dir = tempfile::tempdir().unwrap();
        let project = dir.path().join("project");
        let subagents = project.join(OWN).join("subagents");
        std::fs::create_dir_all(&subagents).unwrap();
        let start = now_millis() - 30_000;
        let main_file = project.join(format!("{OWN}.jsonl"));
        let sub_file = subagents.join("agent-1.jsonl");
        std::fs::write(
            &main_file,
            [
                line(OWN, "before", start - 5_000, 999),
                line(OWN, "m1", start + 1_000, 100),
                // Duplicate record key in main file must be counted once.
                line(OWN, "m1", start + 1_000, 100),
                line(OWN, "after", start + 20_000, 888),
            ]
            .join("\n")
                + "\n",
        )
        .unwrap();
        std::fs::write(
            &sub_file,
            format!("{}\n", line(OWN, "s1", start + 2_000, 250)),
        )
        .unwrap();
        let sources = [source(dir.path())];
        let result = read_turn_tokens_in_sources(
            &sources,
            UsageProvider::Claude,
            OWN,
            start,
            start + 10_000,
            &Default::default(),
            MAX_TAIL_SCAN_BYTES,
        );
        match result {
            TurnReadResult::Tokens(t) => assert_eq!(t.output, 350),
            other => panic!("expected Tokens, got {other:?}"),
        }
        // Exceeding byte cap must return TooLarge (no partial numbers).
        let capped = read_turn_tokens_in_sources(
            &sources,
            UsageProvider::Claude,
            OWN,
            start,
            start + 10_000,
            &Default::default(),
            16,
        );
        assert_eq!(capped, TurnReadResult::TooLarge);
    }

    #[test]
    fn codex_backward_subtracts_baseline_before_turn_start() {
        let dir = tempfile::tempdir().unwrap();
        let start = now_millis() - 30_000;
        let event = |at: i64, input: u64, output: u64| {
            let time = Utc.timestamp_millis_opt(at).unwrap().to_rfc3339();
            json!({
                "type": "event_msg",
                "timestamp": time,
                "payload": {
                    "type": "token_count",
                    "info": {
                        "total_token_usage": {
                            "input_tokens": input,
                            "cached_input_tokens": 0,
                            "output_tokens": output
                        }
                    }
                }
            })
            .to_string()
        };
        let path = dir.path().join(format!("{OWN}.jsonl"));
        std::fs::write(
            &path,
            [
                event(start - 5_000, 1000, 200),
                json!({"type": "turn_context", "timestamp": Utc.timestamp_millis_opt(start).unwrap().to_rfc3339(), "payload": {"model": "gpt-5"}}).to_string(),
                event(start + 1_000, 1500, 260),
                event(start + 2_000, 1800, 310),
            ]
            .join("\n")
                + "\n",
        )
        .unwrap();
        let mut budget = MAX_TAIL_SCAN_BYTES;
        let (delta, model) = read_codex_file_backward(&path, start, start + 5_000, &mut budget)
            .unwrap()
            .unwrap();
        assert_eq!(model, "gpt-5");
        assert_eq!(delta.uncached_input_tokens, 800);
        assert_eq!(delta.output_tokens, 110);
    }

    #[test]
    fn tail_backward_scans_across_chunks_and_respects_raised_cap() {
        assert_eq!(MAX_TAIL_SCAN_BYTES, 128 * 1024 * 1024);
        let dir = tempfile::tempdir().unwrap();
        let start = now_millis() - 30_000;
        let path = dir.path().join(format!("{OWN}.jsonl"));
        // Pad with filler records (> 2x TAIL_CHUNK_BYTES) so the turn start sits
        // multiple 64 KiB chunks back without creating a multi-megabyte test file.
        let filler = json!({
            "type": "progress",
            "timestamp": Utc.timestamp_millis_opt(start + 2_000).unwrap().to_rfc3339(),
            "text": "x".repeat(4096)
        })
        .to_string();
        let mut rows = vec![
            line(OWN, "before", start - 5_000, 999),
            line(OWN, "start-msg", start + 500, 123),
        ];
        rows.extend(std::iter::repeat_n(filler, 40));
        rows.push(line(OWN, "end-msg", start + 5_000, 456));
        let content = rows.join("\n") + "\n";
        let file_len = content.len() as u64;
        assert!(file_len > 2 * TAIL_CHUNK_BYTES as u64);
        std::fs::write(&path, content).unwrap();

        let sources = [source(dir.path())];
        // Tight cap below file size (simulating a turn larger than the old cap) fails closed.
        let too_small_cap = file_len / 2;
        assert_eq!(
            read_turn_tokens_in_sources(
                &sources,
                UsageProvider::Claude,
                OWN,
                start,
                start + 10_000,
                &Default::default(),
                too_small_cap,
            ),
            TurnReadResult::TooLarge
        );
        // Raised cap scans backward across all chunks and finds the turn start cleanly.
        match read_turn_tokens_in_sources(
            &sources,
            UsageProvider::Claude,
            OWN,
            start,
            start + 10_000,
            &Default::default(),
            file_len + TAIL_CHUNK_BYTES as u64,
        ) {
            TurnReadResult::Tokens(t) => assert_eq!(t.output, 579),
            other => panic!("expected Tokens across chunks, got {other:?}"),
        }
    }
}
