//! The next message the agent suggests after a turn (`059`).
//!
//! One per session, in memory only: it is never saved, copied into the
//! transcript or logged (FR-010). Whether it shows is decided here, from the
//! session's state, the composer and the setting (FR-007); the view only
//! draws what [`NextMessage::shown`] returns.

/// The suggestion a session holds, and whether the user dismissed it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct NextMessage {
    text: Option<String>,
    dismissed: bool,
}

/// What decides whether a held suggestion shows now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Moment {
    /// The composer has no text; attachments do not count.
    pub composer_empty: bool,
    /// A turn runs.
    pub live_turn: bool,
    /// Messages wait in the queue.
    pub queued: bool,
    /// A permission request or a question waits for the user.
    pub waiting: bool,
    /// `chat.suggest_next`.
    pub enabled: bool,
}

impl NextMessage {
    /// The agent sent a suggestion (`Some`) or withdrew it (`None`). A text
    /// that arrives while messages are queued is dropped: the queue sends
    /// the next one as soon as the turn ends.
    pub fn arrive(&mut self, text: Option<String>, queued: bool) {
        match text {
            Some(text) if !queued => {
                self.text = Some(text);
                self.dismissed = false;
            }
            Some(_) => {}
            None => self.text = None,
        }
    }

    /// A message was sent, a turn started, the conversation was cleared or
    /// the setting turned off: the suggestion ends and does not come back.
    pub fn spend(&mut self) {
        self.text = None;
        self.dismissed = false;
    }

    /// Esc: hidden until the agent sends the next one.
    pub fn dismiss(&mut self) {
        self.dismissed = true;
    }

    /// The whole text, line breaks included, for Tab.
    pub fn text(&self) -> Option<&str> {
        self.text.as_deref()
    }

    /// The text to show now, if any (FR-001).
    pub fn shown(&self, now: &Moment) -> Option<&str> {
        let fits = now.composer_empty
            && !now.live_turn
            && !now.queued
            && !now.waiting
            && now.enabled
            && !self.dismissed;
        self.text.as_deref().filter(|_| fits)
    }
}

/// The suggestion on one line: each line break becomes a space.
pub fn one_line(text: &str) -> String {
    text.replace("\r\n", " ").replace(['\n', '\r'], " ")
}

#[cfg(test)]
mod tests {
    use super::*;

    const FREE: Moment = Moment {
        composer_empty: true,
        live_turn: false,
        queued: false,
        waiting: false,
        enabled: true,
    };

    fn held(text: &str) -> NextMessage {
        let mut s = NextMessage::default();
        s.arrive(Some(text.into()), false);
        s
    }

    #[test]
    fn shows_only_when_every_condition_holds() {
        for bits in 0..(1u8 << 7) {
            let bit = |i: u8| bits & (1 << i) != 0;
            let now = Moment {
                composer_empty: bit(0),
                live_turn: bit(1),
                queued: bit(2),
                waiting: bit(3),
                enabled: bit(4),
            };
            let (has_text, dismissed) = (bit(5), bit(6));
            let expected = now == FREE && has_text && !dismissed;
            let mut s = if has_text {
                held("Add a test")
            } else {
                NextMessage::default()
            };
            if dismissed {
                s.dismiss();
            }
            assert_eq!(
                s.shown(&now).is_some(),
                expected,
                "{now:?} {has_text} {dismissed}"
            );
        }
        assert_eq!(held("Add a test").shown(&FREE), Some("Add a test"));
    }

    #[test]
    fn a_new_text_replaces_the_old_and_lifts_a_dismissal() {
        let mut s = held("first");
        s.dismiss();
        assert_eq!(s.shown(&FREE), None);
        s.arrive(Some("second".into()), false);
        assert_eq!(s.shown(&FREE), Some("second"));
    }

    #[test]
    fn a_text_arriving_while_messages_are_queued_is_dropped() {
        let mut s = NextMessage::default();
        s.arrive(Some("late".into()), true);
        assert_eq!(s.text(), None);
        let mut s = held("kept");
        s.arrive(Some("late".into()), true);
        assert_eq!(s.text(), Some("kept"));
    }

    #[test]
    fn a_withdrawal_and_spending_end_it() {
        let mut s = held("x");
        s.arrive(None, false);
        assert_eq!(s.text(), None);
        let mut s = held("x");
        s.dismiss();
        s.spend();
        assert_eq!(s.text(), None);
        s.arrive(Some("y".into()), false);
        assert_eq!(s.shown(&FREE), Some("y"));
    }

    #[test]
    fn typing_only_hides_it() {
        let s = held("x");
        let typing = Moment {
            composer_empty: false,
            ..FREE
        };
        assert_eq!(s.shown(&typing), None);
        assert_eq!(s.shown(&FREE), Some("x"));
    }

    #[test]
    fn one_line_turns_line_breaks_into_spaces() {
        assert_eq!(one_line("a\nb\r\nc\rd"), "a b c d");
        assert_eq!(one_line("  keep  this "), "  keep  this ");
        let s = held("a\nb");
        assert_eq!(s.text(), Some("a\nb"));
    }
}
