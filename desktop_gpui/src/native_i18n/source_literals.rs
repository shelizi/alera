//! A small Rust lexer for the translation check: every string literal of a
//! source file outside its tests, with the calls and blocks around it.

pub(super) struct Literal {
    pub line: usize,
    pub value: String,
    /// Innermost first, methods with their dot. `{` is a block, `[` a list, `[]` an index, and an
    /// empty name a plain parenthesis or tuple.
    pub around: Vec<String>,
    /// A match pattern or one side of a comparison, so never shown.
    pub compared: bool,
}

impl Literal {
    /// The call this text is an argument of, through blocks and parentheses.
    pub fn call(&self) -> (&str, usize) {
        let at = self.around.iter().position(|name| !matches!(name.as_str(), "{" | ""));
        at.map_or(("", 0), |at| (self.around[at].as_str(), at))
    }
}

pub(super) fn literals(source: &str) -> Vec<Literal> {
    let chars: Vec<char> = source.replace("\r\n", "\n").chars().collect();
    let mut found = Vec::new();
    // Comments and literals become spaces and quotes, so the text before a
    // bracket names its call.
    let mut code = String::with_capacity(chars.len());
    let mut around: Vec<String> = Vec::new();
    let mut skip: Option<usize> = None;
    let (mut at, mut line) = (0, 1);
    while at < chars.len() {
        let ch = chars[at];
        let next = chars.get(at + 1).copied().unwrap_or(' ');
        if ch == '/' && next == '/' {
            while at < chars.len() && chars[at] != '\n' {
                at += 1;
            }
            continue;
        }
        if ch == '/' && next == '*' {
            at += 2;
            while at < chars.len() && !(chars[at] == '*' && chars.get(at + 1) == Some(&'/')) {
                line += usize::from(chars[at] == '\n');
                at += 1;
            }
            at += 2;
            continue;
        }
        if let Some((value, end)) = string_at(&chars, at, &code) {
            let after: String = chars[end..].iter().take(200).collect();
            let after = after.trim_start();
            let before = code.trim_end();
            if skip.is_none() {
                found.push(Literal {
                    line,
                    value,
                    around: around.iter().rev().take(8).cloned().collect(),
                    compared: ["=>", "| \"", "==", "!=", "if "].iter().any(|next| after.starts_with(next))
                        || before.ends_with("==") || before.ends_with("!="),
                });
            }
            line += chars[at..end].iter().filter(|ch| **ch == '\n').count();
            code.push('"');
            at = end;
            continue;
        }
        if ch == '\'' {
            // A character, not a lifetime.
            let end = match next {
                '\\' => chars[at + 2..].iter().skip(1).position(|ch| *ch == '\'').map(|n| at + n + 4),
                _ => (chars.get(at + 2) == Some(&'\'')).then_some(at + 3),
            };
            if let Some(end) = end {
                code.push(' ');
                at = end;
                continue;
            }
        }
        match ch {
            '#' if skip.is_none() && next == '[' && starts_test(&chars[at..]) => {
                skip = Some(around.len());
                // The attribute itself closes a bracket at this depth.
                while chars[at] != '\n' && chars[at] != ']' {
                    at += 1;
                }
                at += 1;
                continue;
            }
            '(' => around.push(call_before(&code)),
            '[' => around.push(match code.chars().last() {
                Some('!') => call_before(&code),
                Some(last) if last.is_alphanumeric() || "_)]\"?".contains(last) => "[]".into(),
                _ => "[".into(),
            }),
            '{' => around.push("{".into()),
            ')' | ']' | '}' => {
                around.pop();
                if skip.is_some_and(|depth| around.len() < depth || (around.len() == depth && ch == '}')) {
                    skip = None;
                }
            }
            ';' | ',' if skip == Some(around.len()) => skip = None,
            _ => {}
        }
        line += usize::from(ch == '\n');
        code.push(ch);
        at += 1;
    }
    found
}

/// Tests, fixtures and smoke builds are never shown to a user.
fn starts_test(rest: &[char]) -> bool {
    let attribute: String = rest.iter().take_while(|ch| **ch != '\n').collect();
    let attribute = attribute.split_once(']').map_or(attribute.as_str(), |(own, _)| own);
    attribute == "#[test"
        || attribute.starts_with("#[cfg(")
            && !attribute.contains("not(")
            && ["test", "smoke", "fixture"].iter().any(|word| attribute.contains(word))
}

fn call_before(code: &str) -> String {
    let code = code.trim_end();
    let start = code
        .rfind(|ch: char| !(ch.is_alphanumeric() || "_:!.".contains(ch)))
        .map_or(0, |at| at + code[at..].chars().next().map_or(1, char::len_utf8));
    let path = &code[start..];
    let name = path.rsplit(['.', ':']).next().unwrap_or_default();
    if name == "new" && (path == "Regex::new" || path.ends_with("::Regex::new")) {
        return "Regex::new".into();
    }
    // `.label(` draws, while `label(` may be a closure that translates.
    if path.len() > name.len() && path.as_bytes()[path.len() - name.len() - 1] == b'.' {
        return format!(".{name}");
    }
    name.to_owned()
}

/// The value of the literal that starts here, and where it ends.
fn string_at(chars: &[char], at: usize, code: &str) -> Option<(String, usize)> {
    if chars[at] == '"' {
        let (mut value, mut end) = (String::new(), at + 1);
        while end < chars.len() && chars[end] != '"' {
            if chars[end] != '\\' {
                value.push(chars[end]);
                end += 1;
                continue;
            }
            match chars[end + 1] {
                'n' => value.push('\n'),
                't' => value.push('\t'),
                'u' => {
                    let hex: String = chars[end + 3..].iter().take_while(|ch| **ch != '}').collect();
                    value.extend(u32::from_str_radix(&hex, 16).ok().and_then(char::from_u32));
                    end += hex.len() + 4;
                    continue;
                }
                '\n' => {
                    end += 2;
                    while chars.get(end).is_some_and(|ch| ch.is_whitespace()) {
                        end += 1;
                    }
                    continue;
                }
                other => value.push(other),
            }
            end += 2;
        }
        return Some((value, end + 1));
    }
    let named = code.chars().last().is_some_and(|ch| ch.is_alphanumeric() && ch != 'b' || ch == '_');
    if chars[at] != 'r' || named {
        return None;
    }
    let hashes = chars[at + 1..].iter().take_while(|ch| **ch == '#').count();
    let start = at + 2 + hashes;
    if chars.get(start - 1) != Some(&'"') {
        return None;
    }
    let closes = |end: usize| {
        chars[end] == '"' && (1..=hashes).all(|offset| chars.get(end + offset) == Some(&'#'))
    };
    let end = (start..chars.len()).find(|end| closes(*end))?;
    Some((chars[start..end].iter().collect(), end + 1 + hashes))
}
