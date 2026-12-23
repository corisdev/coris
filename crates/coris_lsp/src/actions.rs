//! What a server offers at a place in a file: quick fixes, refactorings and
//! the rest (`075` R7).

use std::sync::Arc;

use crate::ServerKey;
use crate::change::{Change, Raw, Snapshot};

/// The menu's groups, in its order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Group {
    QuickFix,
    Refactor,
    More,
}

impl Group {
    /// By the server's name for the kind: `quickfix`, `refactor.extract`, ….
    pub(crate) fn of(kind: Option<&str>) -> Self {
        match kind.and_then(|k| k.split('.').next()) {
            Some("quickfix") => Self::QuickFix,
            Some("refactor") => Self::Refactor,
            _ => Self::More,
        }
    }
}

/// One entry of the menu.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Action {
    pub title: String,
    pub group: Group,
    pub preferred: bool,
    /// Why it is not possible now.
    pub disabled: Option<String>,
    /// Who offered it, and who resolves and runs it.
    pub server: ServerKey,
    pub(crate) raw: Raw,
    /// The texts it was offered for.
    pub(crate) asked: Arc<Snapshot>,
}

/// What an entry turned into: the change is made first, then the command
/// is run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Picked {
    pub change: Option<Change>,
    pub command: Option<Raw>,
}

/// The answers of several servers, which are in serving order, as the menu
/// lists them: by group, in Quick Fix the preferred ones first.
pub fn merge(answers: Vec<Vec<Action>>) -> Vec<Action> {
    let mut all: Vec<Action> = answers.into_iter().flatten().collect();
    all.sort_by_key(|a| (a.group, a.group == Group::QuickFix && !a.preferred));
    all
}

#[cfg(test)]
mod tests {
    use super::*;

    fn action(title: &str, kind: Option<&str>, preferred: bool) -> Action {
        Action {
            title: title.into(),
            group: Group::of(kind),
            preferred,
            disabled: None,
            server: ServerKey {
                project_root: "/api".into(),
                server: "ra".into(),
            },
            raw: Raw(serde_json::Value::Null),
            asked: Arc::new(Snapshot {
                versions: Default::default(),
                at: std::time::SystemTime::UNIX_EPOCH,
            }),
        }
    }

    #[test]
    fn kinds_have_their_groups() {
        assert_eq!(Group::of(Some("quickfix")), Group::QuickFix);
        assert_eq!(Group::of(Some("quickfix.import")), Group::QuickFix);
        assert_eq!(
            Group::of(Some("refactor.extract.function")),
            Group::Refactor
        );
        assert_eq!(Group::of(Some("source.organizeImports")), Group::More);
        assert_eq!(Group::of(Some("refactoring")), Group::More);
        assert_eq!(Group::of(Some("")), Group::More);
        assert_eq!(Group::of(None), Group::More);
    }

    #[test]
    fn groups_come_in_order_and_preferred_fixes_first() {
        let merged = merge(vec![
            vec![
                action("a command", None, false),
                action("extract", Some("refactor.extract"), true),
                action("fix 1", Some("quickfix"), false),
            ],
            vec![
                action("inline", Some("refactor.inline"), false),
                action("fix 2", Some("quickfix"), false),
                action("fix 3", Some("quickfix"), true),
                action("sort", Some("source"), true),
            ],
        ]);
        let titles: Vec<_> = merged.iter().map(|a| a.title.as_str()).collect();
        assert_eq!(
            titles,
            [
                "fix 3",
                "fix 1",
                "fix 2",
                "extract",
                "inline",
                "a command",
                "sort"
            ]
        );
    }
}
