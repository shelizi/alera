async fn fetch_tui_provider(
    provider: &str,
    display_name: &str,
    command: &str,
    slash_command: &str,
) -> QuotaSnapshot {
    let completion = if provider == "agy" {
        TuiCompletion::Agy
    } else {
        TuiCompletion::Generic
    };
    match run_tui_command(command, &[], slash_command, BTreeMap::new(), completion).await {
        Ok(output) => parse_tui_snapshot(provider, "default", display_name, &output),
        Err(error) => command_error_snapshot(provider, "default", display_name, error),
    }
}

fn command_error_snapshot(
    provider: &str,
    account_id: &str,
    display_name: &str,
    error: anyhow::Error,
) -> QuotaSnapshot {
    let message = redact_error(&error.to_string());
    if message.to_lowercase().contains("not found") {
        QuotaSnapshot::unavailable(provider, account_id, display_name, message)
    } else {
        QuotaSnapshot::error(provider, account_id, display_name, message)
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum TuiCompletion {
    Generic,
    Agy,
}

/// How long to wait for the TUI's prompt before sending the slash command.
/// Cold starts can spend seconds in an automatic sign-in refresh or a folder
/// trust prompt before the input line exists.
const TUI_STARTUP_TIMEOUT: Duration = Duration::from_secs(20);

/// Folder-trust prompts ("Do you trust the contents of this project?") gate
/// the main input and swallow Enter as their own confirmation, which eats a
/// slash command sent while they are open.
fn tui_requests_folder_trust(output: &str) -> bool {
    let lower = output.to_lowercase();
    lower.contains("trust this folder") || lower.contains("trust the contents")
}

/// Replies to cursor-position queries (ESC[6n) embedded in PTY output.
///
/// A freshly attached ConPTY client emits the query and parks until the
/// terminal answers; without a reply the process eventually exits without
/// producing output. POSIX TUIs issue the same query during startup, so this
/// is unconditional. `carry` retains a short tail so a query split across
/// reads is still detected.
fn answer_cursor_queries(chunk: &[u8], carry: &mut Vec<u8>, writer: &mut dyn Write) {
    let mut window = std::mem::take(carry);
    window.extend_from_slice(chunk);
    if window.windows(4).any(|slice| slice == b"\x1b[6n") {
        let _ = writer.write_all(b"\x1b[1;1R");
        let _ = writer.flush();
    }
    carry.extend_from_slice(&window[window.len().saturating_sub(3)..]);
}

/// Environment for a quota CLI, or `None` when the shell could not be probed
/// and the inherited environment has to stand in.
///
/// The CLI is exec'd directly rather than through a shell, so unlike a terminal
/// tab nothing re-sources the user's rc files for it. Without this it would run
/// with whatever launchd handed the app, missing both the PATH that resolves
/// the binary and the exports the CLI reads its own configuration from.
fn tui_command_environment(
    login_shell_environment: Option<BTreeMap<String, String>>,
    overrides: BTreeMap<String, String>,
) -> Option<BTreeMap<String, String>> {
    let mut environment = login_shell_environment?;
    environment.extend(overrides);
    environment.insert("TERM".to_string(), "xterm-256color".to_string());
    Some(environment)
}

async fn run_tui_command(
    command: &str,
    arguments: &[&str],
    slash_command: &str,
    environment: BTreeMap<String, String>,
    completion: TuiCompletion,
) -> Result<String> {
    let command = command.to_string();
    let arguments = arguments
        .iter()
        .map(|argument| (*argument).to_string())
        .collect::<Vec<_>>();
    let slash_command = slash_command.to_string();
    let resolved = tui_command_environment(
        crate::login_shell_environment::login_shell_command_environment().await,
        environment.clone(),
    );
    tokio::task::spawn_blocking(move || -> Result<String> {
        #[cfg(windows)]
        let process_job =
            crate::terminal_host::session::windows_process_job::WindowsProcessJob::create()
                .map_err(|error| anyhow!(error.to_string()))?;
        let pty_system = native_pty_system();
        let pair = pty_system.openpty(PtySize {
            rows: 46,
            cols: 150,
            pixel_width: 0,
            pixel_height: 0,
        })?;
        #[cfg(windows)]
        let builder = windows_tui_command_builder(
            &process_job,
            &command,
            &arguments,
            resolved,
            environment,
        )?;
        #[cfg(not(windows))]
        let mut builder = CommandBuilder::new(&command);
        #[cfg(not(windows))]
        for argument in &arguments {
            builder.arg(argument);
        }
        #[cfg(not(windows))]
        match resolved {
            // `CommandBuilder` seeds itself from this process, so clearing is
            // what makes the resolved environment authoritative.
            Some(resolved) => {
                builder.env_clear();
                for (key, value) in resolved {
                    builder.env(key, value);
                }
            }
            None => {
                for (key, value) in environment {
                    builder.env(key, value);
                }
                builder.env("TERM", "xterm-256color");
            }
        }
        let mut child = pair
            .slave
            .spawn_command(builder)
            .with_context(|| format!("{command} CLI not found or could not start"))?;
        drop(pair.slave);
        #[cfg(windows)]
        process_job
            .assign_and_release(child.as_ref())
            .map_err(|error| anyhow!(error.to_string()))?;
        let mut killer = child.clone_killer();
        let mut reader = pair.master.try_clone_reader()?;
        let mut writer = pair.master.take_writer()?;
        let (tx, rx) = mpsc::channel::<Vec<u8>>();
        std::thread::spawn(move || {
            let mut buffer = [0_u8; 8192];
            loop {
                match reader.read(&mut buffer) {
                    Ok(0) | Err(_) => break,
                    Ok(count) => {
                        if tx.send(buffer[..count].to_vec()).is_err() {
                            break;
                        }
                    }
                }
            }
        });

        let startup_started = Instant::now();
        let mut startup_output = Vec::new();
        let mut trust_confirmed = false;
        let mut dsr_carry = Vec::new();
        while startup_started.elapsed() < TUI_STARTUP_TIMEOUT {
            match rx.recv_timeout(Duration::from_millis(250)) {
                Ok(chunk) => {
                    answer_cursor_queries(&chunk, &mut dsr_carry, writer.as_mut());
                    startup_output.extend_from_slice(&chunk);
                    let clean = strip_terminal_sequences(&String::from_utf8_lossy(&startup_output));
                    if !trust_confirmed && tui_requests_folder_trust(&clean) {
                        // Default selection is "Yes, I trust this folder".
                        let _ = writer.write_all(b"\r");
                        let _ = writer.flush();
                        trust_confirmed = true;
                        startup_output.clear();
                        continue;
                    }
                    if clean.contains("? for shortcuts")
                        || clean.contains("Type a request")
                        || clean.contains("What can I help you")
                    {
                        break;
                    }
                }
                Err(mpsc::RecvTimeoutError::Disconnected) => break,
                Err(mpsc::RecvTimeoutError::Timeout) => {}
            }
        }
        writer.write_all(format!("{slash_command}\r").as_bytes())?;
        writer.flush()?;
        let started = Instant::now();
        let mut output = Vec::new();
        let mut last_data = Instant::now();
        while started.elapsed() < PTY_TIMEOUT {
            match rx.recv_timeout(Duration::from_millis(250)) {
                Ok(chunk) => {
                    answer_cursor_queries(&chunk, &mut dsr_carry, writer.as_mut());
                    output.extend_from_slice(&chunk);
                    if output.len() > 200_000 {
                        output.drain(..output.len() - 200_000);
                    }
                    if !trust_confirmed {
                        let clean = strip_terminal_sequences(&String::from_utf8_lossy(&output));
                        if tui_requests_folder_trust(&clean) {
                            let _ = writer.write_all(b"\r");
                            let _ = writer.flush();
                            std::thread::sleep(Duration::from_millis(500));
                            let _ = writer.write_all(format!("{slash_command}\r").as_bytes());
                            let _ = writer.flush();
                            trust_confirmed = true;
                            output.clear();
                        }
                    }
                    last_data = Instant::now();
                }
                Err(mpsc::RecvTimeoutError::Timeout) => {
                    let settled = match completion {
                        TuiCompletion::Agy => {
                            // The separate Argon pool was retired. Wait only
                            // for the four current quotas and their reset text.
                            last_data.elapsed() > Duration::from_millis(900)
                                && agy_usage_complete(&String::from_utf8_lossy(&output))
                        }
                        TuiCompletion::Generic => {
                            started.elapsed() > Duration::from_secs(4)
                                && output.len() > 100
                                && String::from_utf8_lossy(&output).contains('%')
                                && last_data.elapsed() > Duration::from_millis(900)
                        }
                    };
                    if settled {
                        break;
                    }
                }
                Err(mpsc::RecvTimeoutError::Disconnected) => break,
            }
        }
        let _ = killer.kill();
        #[cfg(windows)]
        drop(process_job);
        let _ = child.wait();
        Ok(String::from_utf8_lossy(&output).to_string())
    })
    .await
    .context("Quota PTY task failed")?
}

#[cfg(windows)]
fn windows_tui_command_builder(
    process_job: &crate::terminal_host::session::windows_process_job::WindowsProcessJob,
    command: &str,
    arguments: &[String],
    resolved: Option<BTreeMap<String, String>>,
    overrides: BTreeMap<String, String>,
) -> Result<CommandBuilder> {
    let environment = match resolved {
        Some(environment) => environment,
        None => {
            let mut environment = std::env::vars().collect::<BTreeMap<_, _>>();
            environment.extend(overrides);
            environment.insert("TERM".to_string(), "xterm-256color".to_string());
            environment
        }
    };
    // A background command of Alera, unlike the terminals of the user.
    let mut environment = environment;
    environment
        .entry(alera_core::executable_search::NO_CURRENT_DIRECTORY.to_string())
        .or_insert_with(|| "1".to_string());
    let working_directory = std::env::current_dir()
        .context("Could not determine quota TUI working directory")?
        .to_string_lossy()
        .into_owned();
    process_job
        .bootstrap_command(
            command,
            arguments,
            &working_directory,
            &environment,
        )
        .map_err(|error| anyhow!(error.to_string()))
}

#[cfg(all(test, windows))]
#[test]
fn windows_tui_launches_through_alera_bootstrap_instead_of_cmd() {
    let process_job =
        crate::terminal_host::session::windows_process_job::WindowsProcessJob::create()
            .expect("quota PTY process job");
    let builder = windows_tui_command_builder(&process_job, "agy", &[], None, BTreeMap::new())
        .expect("quota TUI command builder");
    assert!(builder
        .get_env(alera_core::executable_search::NO_CURRENT_DIRECTORY)
        .is_some());
    let argv = builder.get_argv();

    assert_eq!(
        std::path::Path::new(&argv[0]),
        std::env::current_exe().expect("current executable")
    );
    assert_eq!(
        argv[1],
        std::ffi::OsString::from(crate::pty_job_bootstrap::BOOTSTRAP_ARGUMENT)
    );
    assert_ne!(argv[0].to_string_lossy().to_lowercase(), "cmd.exe");
}

fn agy_usage_complete(output: &str) -> bool {
    parse_tui_snapshot("agy", "default", "Antigravity", output).status == "ok"
}

fn parse_tui_snapshot(
    provider: &str,
    account_id: &str,
    display_name: &str,
    output: &str,
) -> QuotaSnapshot {
    let clean = strip_terminal_sequences(output);
    if provider == "agy" {
        return parse_agy_tui_snapshot(account_id, display_name, &clean);
    }
    let percent_re = Regex::new(r"(?i)(\d{1,3}(?:\.\d+)?)\s*%\s*(used|left|remaining)?").unwrap();
    let mut windows = Vec::new();
    let mut buckets: Vec<QuotaBucket> = Vec::new();
    let mut current_label: Option<String> = None;
    let mut current_group: Option<String> = None;
    let mut last_bucket_name: Option<String> = None;
    for raw_line in clean.lines() {
        let line = raw_line.split_whitespace().collect::<Vec<_>>().join(" ");
        if line.len() < 3 {
            continue;
        }
        let lower = line.to_lowercase();
        if lower.contains("five hour limit") || lower.contains("5 hour limit") {
            current_label = Some("5 Hour".to_string());
        } else if lower.contains("weekly limit") {
            current_label = Some("Weekly".to_string());
        }
        if provider == "agy" {
            if lower.contains("gemini 4 argon weekly limit") {
                // Some CLI versions put group and quota on one line.
                current_group = Some("Gemini 4 Argon".to_string());
            }
            if let Some(group) = agy_group_name(&line) {
                current_group = Some(group);
                current_label = None;
                last_bucket_name = None;
                continue;
            }
        }
        let Some(captures) = percent_re.captures(&line) else {
            if provider == "agy" {
                if let (Some(name), Some(description)) = (
                    last_bucket_name.as_deref(),
                    extract_reset_description(&line),
                ) {
                    if let Some(bucket) = buckets.iter_mut().find(|bucket| bucket.name == name) {
                        bucket.reset_description = Some(description);
                    }
                }
            }
            continue;
        };
        let raw_percent = captures
            .get(1)
            .and_then(|value| value.as_str().parse::<f64>().ok())
            .unwrap_or(0.0);
        let suffix = captures
            .get(2)
            .map(|value| value.as_str().to_lowercase())
            .unwrap_or_default();
        let used_percent = if suffix == "used" {
            raw_percent
        } else if suffix == "left" || suffix == "remaining" || provider == "agy" {
            100.0 - raw_percent
        } else {
            raw_percent
        }
        .clamp(0.0, 100.0);
        let window_minutes = if current_label.as_deref() == Some("5 Hour")
            || lower.contains("5h")
            || lower.contains("5 hour")
            || lower.contains("session")
        {
            Some(SESSION_WINDOW_MINUTES)
        } else if current_label.as_deref() == Some("Weekly")
            || lower.contains("week")
            || lower.contains("7 day")
        {
            Some(WEEKLY_WINDOW_MINUTES)
        } else {
            None
        };
        let reset_description = extract_reset_description(&line);
        if provider == "agy" {
            let label = current_label.clone().unwrap_or_else(|| "Quota".to_string());
            let name = current_group
                .as_ref()
                .map(|group| format!("{group} - {label}"))
                .unwrap_or(label);
            buckets.retain(|bucket: &QuotaBucket| bucket.name != name);
            last_bucket_name = Some(name.clone());
            buckets.push(QuotaBucket {
                name,
                used_percent,
                window_minutes,
                resets_at: None,
                reset_description,
            });
        } else if window_minutes.is_none() {
            buckets.push(QuotaBucket {
                name: line
                    .replace(captures.get(0).unwrap().as_str(), "")
                    .trim_matches(|value: char| {
                        value == '-' || value == ':' || value.is_whitespace()
                    })
                    .to_string(),
                used_percent,
                window_minutes,
                resets_at: None,
                reset_description,
            });
        } else {
            windows.push(QuotaWindow {
                label: if window_minutes == Some(SESSION_WINDOW_MINUTES) {
                    "5 Hour".to_string()
                } else {
                    "Weekly".to_string()
                },
                used_percent,
                window_minutes,
                resets_at: None,
                reset_description,
            });
        }
    }
    deduplicate_windows(&mut windows);
    if windows.is_empty() && buckets.is_empty() {
        return QuotaSnapshot::error(
            provider,
            account_id,
            display_name,
            "Usage output did not include recognizable quota percentages",
        );
    }
    QuotaSnapshot::ok(provider, account_id, display_name, windows, buckets)
}

/// AGY 1.5 renders multiple quota fields on the same terminal line.
/// PTY screen redraws can even concatenate a percentage with the next
/// heading (e.g. "100.00%Quota availableCLAUDE AND GPT MODELS").
/// Parse the full text as ordered quota/group tokens rather than assuming
/// that each field occupies a separate line.
fn parse_agy_tui_snapshot(account_id: &str, display_name: &str, clean: &str) -> QuotaSnapshot {
    const REQUIRED_BUCKETS: [&str; 4] = [
        "Gemini Models - Weekly",
        "Gemini Models - 5 Hour",
        "Claude And GPT Models - Weekly",
        "Claude And GPT Models - 5 Hour",
    ];
    let token_re = Regex::new(
        r"(?i)(?:models\s+within\s+this\s+group\s*:|(?:(?:five|5)\s+hour\s+limit|weekly\s+limit|claude\s+(?:and\s+)?gpt\s+models|gemini\s+models|gemini\s+4\s+argon)\b)",
    )
    .unwrap();
    let percent_re = Regex::new(r"(?i)(\d{1,3}(?:\.\d+)?)\s*%\s*(used|left|remaining)?").unwrap();
    let tokens = token_re.find_iter(clean).collect::<Vec<_>>();
    let mut group: Option<&str> = None;
    let mut model_list_start: Option<usize> = None;
    let mut buckets: Vec<QuotaBucket> = Vec::new();

    for (index, token) in tokens.iter().enumerate() {
        let word = token.as_str().split_whitespace().collect::<Vec<_>>().join(" ").to_ascii_lowercase();
        if word.starts_with("models within this group") {
            model_list_start = Some(token.end());
            continue;
        }
        if word == "gemini models" {
            group = Some("Gemini Models");
            model_list_start = None;
            continue;
        }
        if word == "claude and gpt models" || word == "claude gpt models" {
            group = Some("Claude And GPT Models");
            model_list_start = None;
            continue;
        }
        // Argon is now listed among the shared Gemini models. Only an
        // actual legacy heading (not a model-list entry) ends that pool.
        if word == "gemini 4 argon" {
            let listed_model = model_list_start.is_some_and(|start| {
                let before = &clean[start..token.start()];
                let after = &clean[token.end()..];
                !before.contains(['\r', '\n'])
                    || before.trim_end().ends_with(',')
                    || after.trim_start().starts_with(',')
            });
            if !listed_model {
                group = None;
                model_list_start = None;
            }
            continue;
        }

        model_list_start = None;
        let Some(quota_group) = group else {
            continue;
        };
        let quota_window = if word.contains("weekly") {
            "Weekly"
        } else {
            "5 Hour"
        };
        let next = tokens
            .get(index + 1)
            .map(|match_| match_.start())
            .unwrap_or(clean.len());
        let section = &clean[token.end()..next];
        let Some(percent) = percent_re.captures(section) else {
            continue;
        };
        let raw_percent = percent
            .get(1)
            .and_then(|value| value.as_str().parse::<f64>().ok())
            .unwrap_or(0.0);
        let used_percent = if percent
            .get(2)
            .is_some_and(|value| value.as_str().eq_ignore_ascii_case("used"))
        {
            raw_percent
        } else {
            100.0 - raw_percent
        }
        .clamp(0.0, 100.0);
        let name = format!("{quota_group} - {quota_window}");
        let window_minutes = if quota_window == "Weekly" {
            Some(WEEKLY_WINDOW_MINUTES)
        } else {
            Some(SESSION_WINDOW_MINUTES)
        };
        let after_percent = &section[percent.get(0).unwrap().end()..];
        let reset_description = after_percent
            .lines()
            .find_map(extract_reset_description)
            .map(|value| {
                value
                    .split("Quota available")
                    .next()
                    .unwrap_or(&value)
                    .trim()
                    .to_string()
            });
        buckets.retain(|bucket| bucket.name != name);
        buckets.push(QuotaBucket {
            name,
            used_percent,
            window_minutes,
            resets_at: None,
            reset_description,
        });
    }

    let missing = REQUIRED_BUCKETS
        .iter()
        .filter(|expected| !buckets.iter().any(|bucket| bucket.name == **expected))
        .copied()
        .collect::<Vec<_>>();
    if !missing.is_empty() {
        QuotaSnapshot::error(
            "agy",
            account_id,
            display_name,
            format!("Incomplete Antigravity quota output; missing: {}", missing.join(", ")),
        )
    } else {
        QuotaSnapshot::ok("agy", account_id, display_name, Vec::new(), buckets)
    }
}

fn agy_group_name(line: &str) -> Option<String> {
    let words = line
        .split(|value: char| !value.is_ascii_alphanumeric())
        .filter(|value| !value.is_empty())
        .collect::<Vec<_>>();
    let normalized = words.join(" ");
    let lower = normalized.to_lowercase();
    if lower == "gemini models"
        || lower == "claude and gpt models"
        || lower == "claude gpt models"
        || lower == "gemini 4 argon"
    {
        return Some(title_case_words(&normalized));
    }
    None
}

fn deduplicate_windows(windows: &mut Vec<QuotaWindow>) {
    let mut unique = BTreeMap::<Option<i64>, QuotaWindow>::new();
    for window in windows.drain(..) {
        unique.insert(window.window_minutes, window);
    }
    windows.extend(unique.into_values());
}

fn extract_reset_description(line: &str) -> Option<String> {
    let lower = line.to_lowercase();
    let index = lower.find("reset").or_else(|| lower.find("refresh"))?;
    Some(line[index..].trim().to_string())
}

fn title_case_words(value: &str) -> String {
    value
        .split_whitespace()
        .map(|part| {
            let lower = part.to_lowercase();
            if lower == "gpt" {
                return "GPT".to_string();
            }
            let mut chars = lower.chars();
            match chars.next() {
                Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
                None => String::new(),
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

#[cfg(all(test, windows))]
#[test]
fn a_terminal_gets_no_protection_that_alera_added() {
    use alera_core::executable_search::{ADDED_BY_ALERA, NO_CURRENT_DIRECTORY};
    let job = crate::terminal_host::session::windows_process_job::WindowsProcessJob::create()
        .expect("terminal process job");
    let mut environment = BTreeMap::new();
    for key in [NO_CURRENT_DIRECTORY, ADDED_BY_ALERA] {
        environment.insert(key.to_string(), "1".to_string());
    }
    let builder = job
        .bootstrap_command("cmd.exe", &[], r"C:\", &environment)
        .expect("terminal command");
    assert!(builder.get_env(NO_CURRENT_DIRECTORY).is_none());
    assert!(builder.get_env(ADDED_BY_ALERA).is_none());
}
