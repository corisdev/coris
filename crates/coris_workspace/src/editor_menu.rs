//! What the context menu of a file's text holds (`084`): which commands show
//! for the place clicked, in which order, under which names, and whether each
//! can act. The menu bar's table is in [`crate::menu`].

/// What the menu depends on, read when it opens.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Place {
    /// A running server of the file answers these.
    pub definition: bool,
    pub type_definition: bool,
    pub implementation: bool,
    pub references: bool,
    /// It lists the callers of a function (`078`).
    pub calls: bool,
    pub code_action: bool,
    /// The cursor's line has a problem, which the agent can be asked about
    /// (`078`).
    pub problem: bool,
    pub rename: bool,
    pub format: bool,
    pub format_selection: bool,
    /// Some text is selected.
    pub selection: bool,
    pub read_only: bool,
    /// The file is in a git repository.
    pub repository: bool,
    /// The file has tests (`077`).
    pub tests: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub label: &'static str,
    /// The action's registered name; none of a submenu.
    pub action: &'static str,
    pub enabled: bool,
    /// The items of a submenu.
    pub children: Vec<Entry>,
    /// Why it cannot act, shown under its name.
    pub reason: Option<String>,
}

/// What the menu of a diff's code depends on (`078`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DiffPlace {
    /// A removed line, or the old side of a split diff.
    pub old_side: bool,
    /// The new side is the file as it is now.
    pub current: bool,
    /// Why no server can answer for the file.
    pub unserved: Option<String>,
    /// The first server that is ready.
    pub server: String,
    /// It answers these.
    pub definition: bool,
    pub references: bool,
    pub calls: bool,
}

/// The menu of a diff's code: every command, with its reason when it cannot
/// act. Of several reasons the first holds.
pub fn diff_entries(place: &DiffPlace) -> Vec<Entry> {
    let for_all = match place.old_side || !place.current {
        true => Some("Only the file as it is now can be looked up".to_owned()),
        false => place.unserved.clone(),
    };
    let not_offered = || "The language server does not offer this".to_owned();
    let no_calls = || format!("{} cannot list callers", place.server);
    let item = |label, action, offered: bool, why: &dyn Fn() -> String| {
        let reason = for_all.clone().or_else(|| (!offered).then(why));
        Entry {
            label,
            action,
            enabled: reason.is_none(),
            children: Vec::new(),
            reason,
        }
    };
    vec![
        item(
            "Peek Definition",
            "menu::PeekDefinition",
            place.definition,
            &not_offered,
        ),
        item(
            "Peek References",
            "menu::PeekReferences",
            place.references,
            &not_offered,
        ),
        item(
            "Show Call Hierarchy",
            "menu::ShowCallHierarchy",
            place.calls,
            &no_calls,
        ),
    ]
}

/// The menu's groups in order; none is empty. The items of `078` have
/// their places in the spec's FR-002.
pub fn groups(place: &Place) -> Vec<Vec<Entry>> {
    let item = |shown: bool, label, action, enabled| {
        shown.then_some(Entry {
            label,
            action,
            enabled,
            children: Vec::new(),
            reason: None,
        })
    };
    let peek = [
        item(
            place.definition,
            "Peek Definition",
            "menu::PeekDefinition",
            true,
        ),
        item(
            place.references,
            "Peek References",
            "menu::PeekReferences",
            true,
        ),
    ];
    let peek: Vec<Entry> = peek.into_iter().flatten().collect();
    let peek = (!peek.is_empty()).then_some(Entry {
        label: "Peek",
        action: "",
        enabled: true,
        children: peek,
        reason: None,
    });
    let (selection, editable) = (place.selection, !place.read_only);
    let groups = [
        vec![
            item(
                place.definition,
                "Go to Definition",
                "menu::GoToDefinition",
                true,
            ),
            item(
                place.type_definition,
                "Go to Type Definition",
                "menu::GoToTypeDefinition",
                true,
            ),
            item(
                place.implementation,
                "Go to Implementations",
                "menu::GoToImplementations",
                true,
            ),
            peek,
        ],
        vec![
            item(
                place.references,
                "Find All References",
                "menu::GoToReferences",
                true,
            ),
            item(
                place.implementation,
                "Find All Implementations",
                "menu::FindAllImplementations",
                true,
            ),
            item(
                place.calls,
                "Show Call Hierarchy",
                "menu::ShowCallHierarchy",
                true,
            ),
        ],
        vec![
            item(!selection, "Add File to Chat", "agent::AddFileToChat", true),
            item(
                selection,
                "Add Selection to Chat",
                "agent::AddSelectionToChat",
                true,
            ),
            item(true, "Explain", "agent::ExplainSelection", selection),
        ],
        vec![
            item(
                place.code_action || (place.problem && editable),
                "Quick Fix\u{2026}",
                "editor::QuickFix",
                editable,
            ),
            item(
                place.rename,
                "Rename Symbol",
                "editor::RenameSymbol",
                editable,
            ),
            item(
                true,
                "Change All Occurrences",
                "menu::SelectAllOccurrences",
                editable,
            ),
            item(
                place.format,
                "Format Document",
                "menu::FormatDocument",
                editable,
            ),
            item(
                place.format_selection,
                "Format Selection",
                "menu::FormatSelection",
                selection && editable,
            ),
            item(
                place.code_action,
                "Refactor\u{2026}",
                "editor::Refactor",
                editable,
            ),
        ],
        vec![
            item(
                place.repository,
                "Toggle File Blame",
                "editor::ToggleFileBlame",
                true,
            ),
            item(
                place.repository,
                "Copy Remote URL + Line",
                "editor::CopyRemoteUrl",
                true,
            ),
        ],
        vec![
            item(true, "Cut", "input::Cut", selection && editable),
            item(true, "Copy", "input::Copy", selection),
            item(true, "Paste", "input::Paste", editable),
            item(true, "Select All", "input::SelectAll", true),
        ],
        vec![
            item(
                place.tests,
                "Run Test at Cursor",
                "tests::RunTestAtCursor",
                true,
            ),
            item(
                place.tests,
                "Run Tests in File",
                "tests::RunTestsInFile",
                true,
            ),
        ],
        vec![item(
            true,
            "Command Palette\u{2026}",
            "palette::OpenCommands",
            true,
        )],
    ];
    groups
        .into_iter()
        .map(|group| group.into_iter().flatten().collect::<Vec<_>>())
        .filter(|group| !group.is_empty())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALL: Place = Place {
        definition: true,
        type_definition: true,
        implementation: true,
        references: true,
        calls: true,
        code_action: true,
        problem: true,
        rename: true,
        format: true,
        format_selection: true,
        selection: true,
        read_only: false,
        repository: true,
        tests: true,
    };

    /// The labels, "|" between groups and "-" before a disabled one.
    fn shown(place: Place) -> String {
        groups(&place)
            .iter()
            .map(|group| {
                let labels: Vec<String> = group
                    .iter()
                    .map(|e| {
                        let children: Vec<&str> = e.children.iter().map(|c| c.label).collect();
                        match children.is_empty() {
                            true => format!("{}{}", if e.enabled { "" } else { "-" }, e.label),
                            false => format!("{} \u{203a} ({})", e.label, children.join("; ")),
                        }
                    })
                    .collect();
                labels.join(", ")
            })
            .collect::<Vec<_>>()
            .join(" | ")
    }

    #[test]
    fn everything_in_the_order_of_the_spec() {
        assert_eq!(
            shown(ALL),
            "Go to Definition, Go to Type Definition, Go to Implementations, \
             Peek \u{203a} (Peek Definition; Peek References) | \
             Find All References, Find All Implementations, Show Call Hierarchy | \
             Add Selection to Chat, Explain | \
             Quick Fix\u{2026}, Rename Symbol, Change All Occurrences, \
             Format Document, Format Selection, Refactor\u{2026} | \
             Toggle File Blame, Copy Remote URL + Line | \
             Cut, Copy, Paste, Select All | \
             Run Test at Cursor, Run Tests in File | Command Palette\u{2026}"
        );
    }

    #[test]
    fn without_a_server_or_a_repository_their_groups_are_gone() {
        assert_eq!(
            shown(Place::default()),
            "Add File to Chat, -Explain | Change All Occurrences | \
             -Cut, -Copy, Paste, Select All | Command Palette\u{2026}"
        );
    }

    #[test]
    fn a_server_that_offers_part_shows_part() {
        let part = shown(Place {
            type_definition: false,
            references: false,
            ..ALL
        });
        assert!(part.starts_with(
            "Go to Definition, Go to Implementations, Peek \u{203a} (Peek Definition) | \
             Find All Implementations, Show Call Hierarchy | Add"
        ));
        let part = shown(Place {
            definition: false,
            type_definition: false,
            implementation: false,
            calls: false,
            ..ALL
        });
        assert!(part.starts_with("Peek \u{203a} (Peek References) | Find All References | Add"));
    }

    #[test]
    fn a_problem_brings_quick_fix_without_a_server() {
        let problem = Place {
            problem: true,
            ..Place::default()
        };
        let menu = shown(problem);
        assert!(menu.contains("| Quick Fix\u{2026}, Change All Occurrences |"));
        assert!(!menu.contains("Refactor"));
        let read_only = shown(Place {
            read_only: true,
            ..problem
        });
        assert!(!read_only.contains("Quick Fix"));
    }

    #[test]
    fn a_read_only_file_keeps_what_does_not_change_it() {
        let read_only = shown(Place {
            read_only: true,
            ..ALL
        });
        assert!(read_only.contains(
            "| -Quick Fix\u{2026}, -Rename Symbol, -Change All Occurrences, \
             -Format Document, -Format Selection, -Refactor\u{2026} |"
        ));
        let cursor = shown(Place {
            selection: false,
            ..ALL
        });
        assert!(cursor.contains("Format Document, -Format Selection, Refactor"));
        assert!(read_only.contains("| -Cut, Copy, -Paste, Select All |"));
    }

    #[test]
    fn a_diff_says_why_a_command_cannot_act() {
        let all = DiffPlace {
            current: true,
            server: "gopls".into(),
            definition: true,
            references: true,
            calls: true,
            ..DiffPlace::default()
        };
        let menu = |place: DiffPlace| -> Vec<(&str, Option<String>)> {
            let entries = diff_entries(&place).into_iter();
            entries
                .inspect(|e| assert_eq!(e.enabled, e.reason.is_none()))
                .map(|e| (e.label, e.reason))
                .collect()
        };
        let names = ["Peek Definition", "Peek References", "Show Call Hierarchy"];
        assert_eq!(menu(all.clone()), names.map(|n| (n, None)));
        let every = |place: DiffPlace, why: &str| {
            assert_eq!(menu(place), names.map(|n| (n, Some(why.to_owned()))));
        };
        // Not the file as it is now comes before what the server cannot do.
        let off = "Language servers are off for shop";
        let old = "Only the file as it is now can be looked up";
        let unserved = Some(off.to_owned());
        every(
            DiffPlace {
                old_side: true,
                unserved: unserved.clone(),
                ..all.clone()
            },
            old,
        );
        every(
            DiffPlace {
                current: false,
                calls: false,
                ..all.clone()
            },
            old,
        );
        every(
            DiffPlace {
                unserved,
                definition: false,
                ..all.clone()
            },
            off,
        );
        let part = menu(DiffPlace {
            definition: false,
            calls: false,
            ..all.clone()
        });
        let why = part.into_iter().map(|(_, why)| why.unwrap_or_default());
        let not_offered = "The language server does not offer this";
        assert_eq!(
            why.collect::<Vec<_>>(),
            [not_offered, "", "gopls cannot list callers"]
        );
        let part = menu(DiffPlace {
            references: false,
            ..all
        });
        assert_eq!(part[1].1.as_deref(), Some(not_offered));
    }
}
