use super::*;
use std::path::{Path, PathBuf};

fn samples() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tool/context_saving/terminal_samples")
}

fn sample(name: &str) -> String {
    std::fs::read_to_string(samples().join(format!("{name}.ansi"))).unwrap()
}

fn text(raw: &str) -> String {
    clean(raw, Some((80, 24))).text
}

fn page(raw: &str) -> Value {
    json!({"kind":"terminalOutput","text":raw,"cursor":7,"cols":80,"rows":24})
}

#[test]
fn nothing_that_needs_a_decision_is_lost() {
    for (name, needed) in [
        (
            "cargo-test",
            &[
                "rejects_a_foreign_key ... FAILED",
                "panicked at src/store.rs:88:9",
                "left: 3",
                "right: 2",
                "159 passed; 1 failed",
                "error: test failed",
                "lines left out",
            ][..],
        ),
        (
            "agent-relative",
            &[
                "Do you want to proceed?",
                "❯ 1. Yes",
                "3. No, and tell",
                "Update(src/store.rs)",
                "cargo test --lib store",
            ],
        ),
        (
            "agent-absolute",
            &[
                "Do you want to proceed?",
                "❯ 1. Yes",
                "3. No, and tell",
                "Update(src/store.rs)",
                "cargo test --lib store",
            ],
        ),
        (
            "quota",
            &[
                "hit your weekly limit · resets Jan 4, 9am",
                "2. Upgrade your plan",
                "reason=Weekly limit reached",
            ],
        ),
        (
            "retries",
            &[
                "[Repeated 119 more times]",
                "connection refused",
                "exit code 7",
            ],
        ),
        ("download", &["100%", "added 412 packages"]),
    ] {
        let raw = sample(name);
        let cleaned = text(&raw);
        for needed in needed {
            assert!(cleaned.contains(needed), "{name} lost {needed}:\n{cleaned}");
        }
        assert!(!cleaned.contains('\x1b'), "{name}");
        assert!(cleaned.len() * 2 < raw.len(), "{name}: {}", cleaned.len());
        // Reading in pages cuts anywhere, also within a sequence.
        for start in (1..raw.len()).step_by(211) {
            let end = raw.len().min(start + 1500);
            let part = String::from_utf8_lossy(&raw.as_bytes()[start..end]);
            assert!(!text(&part).contains('\x1b'));
        }
    }
}

#[test]
fn a_screen_shows_each_line_once_and_only_the_last_state_of_a_spinner() {
    for name in ["agent-relative", "agent-absolute"] {
        let cleaned = text(&sample(name));
        assert_eq!(
            cleaned.matches("Read(src/store.rs)").count(),
            1,
            "{cleaned}"
        );
        assert!(cleaned.matches("Sorting…").count() <= 1, "{cleaned}");
    }
}

#[test]
fn an_error_stays_after_it_was_drawn_over() {
    let over = "\x1b[1;1Herror: disk full\x1b[1;1H\x1b[2KReady\x1b[2;1H> ";
    assert!(text(over).contains("error: disk full"));
    assert!(text("error: disk full\rReady           \n").contains("error: disk full"));
    // Failures that differ only in a number are different failures.
    let several = "test[1] FAILED [ 50%]\ntest[2] FAILED [100%]\n";
    assert_eq!(text(several), several.trim_end());
}

#[test]
fn every_failure_of_a_long_output_is_listed() {
    let mut raw = String::new();
    for index in 0..600 {
        raw.push_str(&format!("step {index} of the plan went well\n"));
        if index % 40 == 0 {
            raw.push_str(&format!("error[E{index:04}]: broken\n"));
        }
    }
    let cleaned = clean(&raw, None);
    for index in (0..600).step_by(40) {
        assert!(cleaned.text.contains(&format!("error[E{index:04}]")));
    }
    assert!(
        cleaned.text.starts_with("step 0 ")
            && cleaned.text.ends_with("step 599 of the plan went well")
    );
    let shown = cleaned
        .text
        .lines()
        .filter(|line| !line.starts_with("[..."))
        .count();
    assert_eq!(shown + cleaned.left_out, raw.lines().count());
}

#[test]
fn broken_sequences_never_hide_the_lines_after_them() {
    assert_eq!(text("a\x1b]0;no end\nb"), "a\nb");
    assert_eq!(text("a\x1b[3\nb"), "a\nb");
    assert_eq!(text("5;12mgreen\x1b"), "green");
    assert_eq!(text("[INFO] ready"), "[INFO] ready");
    assert_eq!(text("a\r\r\nb\r\n"), "a\nb");
}

#[test]
fn a_page_says_what_is_missing_and_the_original_can_be_asked_for() {
    let tool = "alera.read_terminal_output";
    let raw = sample("retries");
    let cleaned = finish(tool, false, page(&raw));
    assert_eq!(cleaned["cleaned"], true);
    assert!(cleaned["note"]
        .as_str()
        .unwrap()
        .contains("raw=true with cursor 7"));
    let original = finish(tool, true, page(&raw));
    assert_eq!(original["text"], raw);
    for page in [&cleaned, &original] {
        assert!(page.get("cols").is_none() && page.get("rows").is_none());
    }
    // What gains nothing is left as it was.
    let plain = sample("distinct-log");
    let same = finish(tool, false, page(&plain));
    assert_eq!(same["text"], plain);
    assert!(same.get("cleaned").is_none());

    let tab = json!({"source":"retainedTerminalOutput","output":page(&raw)});
    let tab = finish("alera.read_tab", false, tab);
    assert_eq!(tab["output"]["cleaned"], true);
    let editor = json!({"source":"editor","page":{"text":raw}});
    assert_eq!(finish("alera.read_tab", false, editor.clone()), editor);

    let mut args = json!({"handle":"h","raw":true});
    assert_eq!(take_raw("alera.read_agent_output", &mut args), Ok(true));
    assert_eq!(args, json!({"handle":"h"}));
    assert!(take_raw(tool, &mut json!({"raw":"yes"})).is_err());
}

/// Prints sizes before and after for the samples, and for every file of
/// `ALERA_TERMINAL_SAMPLES`. Run it with `--ignored --nocapture`.
#[test]
#[ignore]
fn measure() {
    let mut folders = vec![samples()];
    folders.extend(std::env::var_os("ALERA_TERMINAL_SAMPLES").map(PathBuf::from));
    println!(
        "sample,window,pages,jsonBefore,jsonAfter,textBefore,textAfter,savedPercent,slowestMs"
    );
    for folder in folders {
        let mut files: Vec<_> = std::fs::read_dir(folder)
            .unwrap()
            .map(|entry| entry.unwrap().path())
            .filter(|path| {
                path.extension()
                    .is_some_and(|kind| kind == "ansi" || kind == "log")
            })
            .collect();
        files.sort();
        for path in files {
            let raw = std::fs::read(&path).unwrap();
            for window in [4096, 32_768] {
                let (mut before, mut after, mut plain, mut short) = (0, 0, 0, 0);
                let mut slowest = std::time::Duration::ZERO;
                let pages: Vec<_> = raw.chunks(window).take(20).collect();
                for part in &pages {
                    let part = String::from_utf8_lossy(part);
                    let original = finish("alera.read_terminal_output", true, page(&part));
                    let began = std::time::Instant::now();
                    let cleaned = finish("alera.read_terminal_output", false, page(&part));
                    slowest = slowest.max(began.elapsed());
                    before += original.to_string().len();
                    after += cleaned.to_string().len();
                    plain += part.len();
                    short += cleaned["text"].as_str().unwrap().len();
                }
                let saved = 100.0 - after as f64 * 100.0 / before.max(1) as f64;
                let name = path.file_name().unwrap().to_string_lossy();
                println!(
                    "{name},{window},{},{before},{after},{plain},{short},{saved:.0},{}",
                    pages.len(),
                    slowest.as_millis()
                );
            }
        }
    }
}
