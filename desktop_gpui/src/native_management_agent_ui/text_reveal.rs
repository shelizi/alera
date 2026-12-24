//! Shows the growing answer in small even steps instead of the chunks it
//! arrives in. A slow timer paces it, so no frame is requested per vsync.
use super::*;

/// Steps a new backlog is spread over.
const STEPS: usize = 7;

#[derive(Default)]
pub(super) struct TextReveal {
    /// The answer that may still grow.
    key: Option<String>,
    shown: usize,
    known: usize,
    step: usize,
    /// Whether this chat was already on screen; what is loaded on open is not
    /// news and appears at once.
    loaded: bool,
}

impl TextReveal {
    pub fn reset(&mut self) {
        *self = Self::default();
    }

    /// Takes the newest projection.
    pub fn observe(&mut self, messages: &[ManagementMessage]) {
        let answer = messages
            .iter()
            .rev()
            .find(|message| message.kind != "Status")
            .filter(|message| message.kind == "Agent");
        match answer {
            None => self.key = None,
            Some(answer) => {
                let length = answer.text.len();
                if self.key.as_deref() != Some(answer.key.as_str()) {
                    self.key = Some(answer.key.clone());
                    self.shown = if self.loaded { 0 } else { length };
                    self.known = self.shown;
                }
                self.shown = floor_boundary(&answer.text, self.shown);
                if length != self.known {
                    self.known = length;
                    self.step = length.saturating_sub(self.shown).div_ceil(STEPS).max(1);
                }
            }
        }
        self.loaded |= !messages.is_empty();
    }

    pub fn behind(&self) -> bool {
        self.key.is_some() && self.shown < self.known
    }

    pub fn advance(&mut self, text: &str) {
        let mut next = self.shown.saturating_add(self.step).min(text.len());
        while !text.is_char_boundary(next) {
            next += 1;
        }
        self.shown = next;
    }

    pub fn finish(&mut self) {
        self.shown = self.known;
    }

    /// The visible length of `key` while it is still catching up.
    pub fn partial(&self, key: &str) -> Option<usize> {
        (self.behind() && self.key.as_deref() == Some(key)).then_some(self.shown)
    }

    pub fn is_growing(&self, key: &str) -> bool {
        self.key.as_deref() == Some(key)
    }

    /// Long Markdown costs more to lay out, so it moves in fewer steps.
    fn interval(&self) -> Duration {
        Duration::from_millis(match self.known {
            0..8_000 => 50,
            8_000..24_000 => 100,
            _ => 200,
        })
    }
}

fn floor_boundary(text: &str, mut at: usize) -> usize {
    at = at.min(text.len());
    while !text.is_char_boundary(at) {
        at -= 1;
    }
    at
}

impl NativeManagementPanel {
    pub(super) fn observe_reveal(&mut self, cx: &mut Context<Self>) {
        let Some(local) = self.selected.as_ref().and_then(|id| self.local.get_mut(id)) else {
            return;
        };
        local.chat.reveal.observe(&self.messages);
        self.refresh_partial();
        self.run_reveal(cx);
    }

    /// Lays out only what is shown so far.
    fn refresh_partial(&mut self) {
        self.partial_answer = None;
        let Some(local) = self.selected.as_ref().and_then(|id| self.local.get(id)) else {
            return;
        };
        let reveal = &local.chat.reveal;
        let Some(answer) = self
            .messages
            .iter()
            .rev()
            .find(|message| message.kind == "Agent" && reveal.is_growing(&message.key))
        else {
            return;
        };
        if let Some(shown) = reveal.partial(&answer.key) {
            let blocks = management_markdown::parse_unhighlighted(&answer.text[..shown]);
            self.partial_answer = Some((answer.key.clone(), blocks));
        }
    }

    fn run_reveal(&mut self, cx: &mut Context<Self>) {
        let Some(local) = self.selected.as_ref().and_then(|id| self.local.get(id)) else {
            return;
        };
        if self.revealing || !local.chat.reveal.behind() {
            return;
        }
        self.revealing = true;
        let wait = local.chat.reveal.interval();
        cx.spawn(async move |owner, cx| {
            cx.background_executor().timer(wait).await;
            let _ = owner.update(cx, |panel, cx| {
                panel.revealing = false;
                panel.reveal_step();
                cx.notify();
                panel.run_reveal(cx);
            });
        })
        .detach();
    }

    fn reveal_step(&mut self) {
        let visible = self.open && self.mode == Mode::Chat;
        let Some(local) = self.selected.as_ref().and_then(|id| self.local.get_mut(id)) else {
            return;
        };
        let answer = self
            .messages
            .iter()
            .rev()
            .find(|message| local.chat.reveal.is_growing(&message.key));
        match answer {
            Some(answer) if visible => {
                local.chat.reveal.advance(&answer.text);
                local.dirty_code(&answer.text);
            }
            _ => local.chat.reveal.finish(),
        }
        self.refresh_partial();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn answer(key: &str, text: &str) -> ManagementMessage {
        ManagementMessage {
            key: key.into(),
            kind: "Agent",
            text: text.into(),
            tool: None,
            ..Default::default()
        }
    }

    #[test]
    fn management_bot_chat_reveal_catches_up_without_splitting_characters() {
        let mut reveal = TextReveal::default();
        reveal.observe(&[]);
        reveal.observe(&[answer("a", "loaded history")]);
        assert!(!reveal.behind(), "history appears at once");

        let text = "工作中🙂é".repeat(40);
        reveal.observe(&[answer("a", "loaded history"), answer("b", &text)]);
        assert_eq!(reveal.partial("b"), Some(0));
        let mut steps = 0;
        while reveal.behind() {
            let before = reveal.partial("b").unwrap();
            reveal.advance(&text);
            assert!(reveal.partial("b").is_none_or(|at| at > before));
            assert!(text.is_char_boundary(reveal.shown));
            steps += 1;
        }
        assert!((5..=8).contains(&steps), "cleared in {steps} steps of 50ms");

        // The end of the turn does not cut the last chunk short.
        let longer = format!("{text} and more");
        let mut end = answer("c", "Turn: end_turn");
        end.kind = "Status";
        reveal.observe(&[answer("b", &longer), end]);
        assert_eq!(reveal.partial("b"), Some(text.len()));
        reveal.finish();
        assert!(!reveal.behind());
        reveal.reset();
        reveal.observe(&[answer("z", "reopened")]);
        assert!(!reveal.behind());
    }
}
