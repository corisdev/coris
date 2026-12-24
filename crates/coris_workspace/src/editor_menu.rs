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
    pub code_action: bool,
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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Entry {
    pub label: &'static str,
    /// The action's registered name.
    pub action: &'static str,
    pub enabled: bool,
}

/// The menu's groups in order; none is empty. The items of `078` have
/// their places in the spec's FR-002.
pub fn groups(place: &Place) -> Vec<Vec<Entry>> {
    let item = |shown: bool, label, action, enabled| {
        shown.then_some(Entry {
            label,
            action,
            enabled,
        })
    };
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
                place.code_action,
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
        code_action: true,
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
                    .map(|e| format!("{}{}", if e.enabled { "" } else { "-" }, e.label))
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
            "Go to Definition, Go to Type Definition, Go to Implementations | \
             Find All References, Find All Implementations | \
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
            "Go to Definition, Go to Implementations | Find All Implementations | Add"
        ));
        let part = shown(Place {
            definition: false,
            type_definition: false,
            implementation: false,
            ..ALL
        });
        assert!(part.starts_with("Find All References | Add"));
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
}
