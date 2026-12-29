//! What a further turn of an Agent is called: the first line of what it was
//! asked that says something.

/// Narrower than this, as in "go on", it does not say what the work is.
const TELLING: usize = 12;
/// Lines looked at. What follows is rarely about the whole.
const LINES: usize = 40;

/// What stands before the words themselves when a Bot passes them on.
fn is_label(text: &str) -> bool {
    let text = text
        .trim_matches(|c: char| !c.is_alphanumeric())
        .to_lowercase();
    const WHOLE: [&str; 13] = [
        "彙總",
        "汇总",
        "總結",
        "总结",
        "摘要",
        "任務",
        "任务",
        "要約",
        "まとめ",
        "summary",
        "in short",
        "task",
        "request",
    ];
    const PARTS: [&str; 7] = ["使用者", "用户", "用戶", "原話", "原话", "ユーザー", "user"];
    WHOLE.contains(&text.as_str())
        || text.chars().count() <= 40 && PARTS.iter().any(|part| text.contains(part))
}

fn is_agreement(text: &str) -> bool {
    let text = text.to_lowercase();
    let first = text
        .split(|c: char| !c.is_alphanumeric())
        .next()
        .unwrap_or_default();
    [
        "好", "好的", "嗯", "可以", "對", "对", "はい", "ok", "okay", "yes",
    ]
    .contains(&first)
}

/// Columns, so that a Chinese character counts twice.
fn width(text: &str) -> usize {
    text.chars().map(|c| 1 + usize::from(c >= '\u{1100}')).sum()
}

fn words(line: &str) -> &str {
    const QUOTES: &[char] = &['「', '」', '『', '』', '"', '“', '”', '`', '*'];
    let mut line = line.trim().trim_start_matches(['#', '>', '-', '*', ' ']);
    let digits = line.trim_start_matches(|c: char| c.is_ascii_digit());
    if let Some(rest) = digits
        .strip_prefix(". ")
        .filter(|_| digits.len() < line.len())
    {
        line = rest;
    }
    if let Some((before, after)) = line.split_once(['：', ':']) {
        if is_label(before) {
            line = after;
        }
    }
    let line = line.trim().trim_matches(QUOTES).trim();
    // One sentence is enough when it says something.
    let ends = line.char_indices().filter_map(|(at, c)| {
        let rest = &line[at + c.len_utf8()..];
        let end = matches!(c, '。' | '！' | '？') || c == '.' && rest.starts_with(' ');
        end.then_some(&line[..at])
    });
    let sentence = ends.into_iter().find(|sentence| width(sentence) >= TELLING);
    sentence.unwrap_or(line).trim_matches(QUOTES).trim()
}

/// None when nothing in it would tell the user what the work is.
pub(super) fn continued_title(asked: &str) -> Option<String> {
    let lines = asked.lines().map(str::trim).take(LINES);
    // Tags and notes of Alera are around the words, not part of them.
    let lines = lines.filter(|line| !line.starts_with(['<', '[']) && !line.starts_with("```"));
    let telling: Vec<&str> = lines
        .map(words)
        .filter(|line| width(line) >= TELLING)
        .collect();
    let says = telling.iter().find(|line| !is_agreement(line));
    says.or(telling.first()).map(|line| (*line).to_owned())
}

#[cfg(test)]
mod tests {
    use super::continued_title;

    #[test]
    fn a_title_says_what_was_asked_this_time() {
        for (asked, title) in [
            (
                "使用者原話：「拖曳外部檔案時直接開啟」\n\n彙總：做這個。",
                Some("拖曳外部檔案時直接開啟"),
            ),
            (
                "使用者原話：\n「拖曳外部檔案時直接開啟」",
                Some("拖曳外部檔案時直接開啟"),
            ),
            (
                "使用者原話：「好，照你建議的方式開始做」\n\n彙總：讓卡片顯示新標題。其他不變。",
                Some("讓卡片顯示新標題"),
            ),
            (
                "使用者原話：「好，派 Claude 做聊天室大綱」",
                Some("好，派 Claude 做聊天室大綱"),
            ),
            (
                "The user's exact words: \"Open dropped files\"\nSummary: do it",
                Some("Open dropped files"),
            ),
            (
                "[Alera] A note.\n<context>\n## 1. Fix the login page. Then test it.",
                Some("Fix the login page"),
            ),
            (
                "Fix lib/main.dart: it crashes",
                Some("Fix lib/main.dart: it crashes"),
            ),
            ("繼續", None),
            ("使用者原話：「好」", None),
            ("Go on", None),
            ("", None),
        ] {
            assert_eq!(continued_title(asked).as_deref(), title, "{asked}");
        }
    }
}
