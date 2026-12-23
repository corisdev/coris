# Contract: commands

Order and groups are the spec's FR-002. "Text": a file tab in front that shows its text.

| Item in the menu | Action | Shown when | Enabled when |
|---|---|---|---|
| Go to Definition | `menu::GoToDefinition` | server offers it | always |
| Go to Type Definition | `menu::GoToTypeDefinition` (new) | server offers it | always |
| Go to Implementations | `menu::GoToImplementations` (new) | server offers it | always |
| Find All References | `menu::GoToReferences` | server offers it | always |
| Find All Implementations | `menu::FindAllImplementations` (new) | server offers implementations | always |
| Add File to Chat | `agent::AddFileToChat` (new) | nothing selected | always |
| Add Selection to Chat | `agent::AddSelectionToChat` (new) | text selected | always |
| Explain | `agent::ExplainSelection` (new) | always | text selected |
| Change All Occurrences | `menu::SelectAllOccurrences` | always | not read-only |
| Toggle File Blame | `editor::ToggleFileBlame` | file in a repository | always |
| Copy Remote URL + Line | `editor::CopyRemoteUrl` | file in a repository | always |
| Cut | the editor's own | always | text selected, not read-only |
| Copy | the editor's own | always | text selected |
| Paste | the editor's own | always | not read-only |
| Select All | the editor's own | always | always |
| Command Palette… | `palette::OpenCommands` | always | always |

From the menu bar, the palette or a key, the three `Go to` / `Find All` commands need a file tab in
front, and the chat commands Text; Add Selection to Chat and Explain also need a selection.

## Names elsewhere

| Action | Menu bar | Palette | Keymap (group Editor) | Also found by |
|---|---|---|---|---|
| `menu::GoToDefinition` | Go to Definition | Go: Go to Definition | Go to Definition | |
| `menu::GoToTypeDefinition` | Go to Type Definition | Go: Go to Type Definition | Go to Type Definition | |
| `menu::GoToImplementations` | Go to Implementations | Go: Go to Implementations | Go to Implementations | |
| `menu::GoToReferences` | Find All References | Go: Find All References | Find All References | Go to References |
| `menu::FindAllImplementations` | | Go: Find All Implementations | Find All Implementations | |
| `agent::AddFileToChat` | | Chat: Add File to Chat | Add File to Chat | |
| `agent::AddSelectionToChat` | | Chat: Add Selection to Chat | Add Selection to Chat | |
| `agent::ExplainSelection` | | Chat: Explain | Explain | |
| `menu::SelectAllOccurrences` | Select All Occurrences | Selection: Select All Occurrences | Select All Occurrences | Change All Occurrences |
| `editor::ToggleFileBlame` | File Blame | View: File Blame | Toggle File Blame | Toggle File Blame |

Go menu, second block: Go to Definition, Go to Type Definition, Go to Implementations, Find All
References, Go to Line…, Go to Bracket.

## Keys

| Action | Linux | macOS | Key context |
|---|---|---|---|
| `menu::GoToImplementations` | `ctrl-f12` | `cmd-f12` | `Shell` |
| `menu::GoToReferences` | `shift-alt-f12`, then `shift-f12` | the same | `Shell` |
| `menu::SelectAllOccurrences` | `ctrl-f2`, then `ctrl-shift-l` | `cmd-f2`, then `cmd-shift-l` | the text |

The last key bound is the one shown.

## Notices

| When | Text |
|---|---|
| Nothing found | No definition / type definition / implementations / references found for `<name>` |
| A server runs but does not offer it | The language server does not offer this |
