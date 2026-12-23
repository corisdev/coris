# Research: Language servers panel and scrollbars (083)

Sources: this repository at `0bd3e3b`, `gpui-component` / `gpui-base` 0.13.0, `gpui-fast` 0.1.22,
`coris-design` @ `f1d61ac`. Built on `main` at `37b36ce`, which added the theme picker (`016`).

## R0. What happens today

- `lsp_menu.rs` draws the status bar item, a 380-wide menu anchored to it and a submenu per server.
  `Shell` holds the state. Escape is caught on `Shell`; every action closes the menu.
- Folding is a set of paths on `Shell` (`lsp_collapsed`), lost with the window.
- The quick pick is 4 from the top of the *window*, over the title bar. The spec said "content
  area"; corrected.
- The quick pick and the branch picker scroll with no scrollbar. The branch picker has no scroll
  handle, so its highlight can leave the visible part.

## R1. Where the panel is drawn

**Decision.** `Shell::lsp_panel_overlay`, next to `palette_overlay`: a transparent layer that closes
on a press outside and blocks what is under it, and the panel centred at `QUICK_PICK_TOP`,
`QUICK_PICK_WIDTH` wide. The state stays on `Shell`.

**Why.** The panel reads servers, workspace and settings, which `Shell` owns. A separate entity, as
the quick pick is, would need copies of them kept in step while the panel is open.

**One at a time.** Opening any of the four closes the others *before* it reads the focus to give
back; otherwise it would remember a field that no longer exists. The branch picker opens after its
branches are loaded, so it closes the others then, not when asked. It does not remember the focus;
when another list replaces it, that list gives the focus back to the window.

## R2. Keyboard

**Decision.** The focus stays in the search field. The panel holds a highlight: a row, or a button of
the highlighted row, of the header or of the footer. `capture_key_down` moves it, except ←, →, Tab and Shift
Tab: the field binds those to actions, which GPUI runs before key events, so they are caught with
`capture_action`, as the composer does. Keys are in
[contracts/ui.md](./contracts/ui.md). The highlight names a folder path and server, not an index, so
it survives a state change; when its row is gone it goes to the nearest row.

**Why.** It is how the quick pick works, and typing keeps filtering from any row. The buttons show
for a row that is hovered or highlighted, which is the design's `:hover` and `:focus-within`.

**Weighed.** A focus handle per row and button: it needs handles created and dropped as rows change,
and typing on a row would do nothing.

## R3. Staying open

**Decision.** Stop, Start and Restart no longer close the panel. It closes first when the action
shows something else: turning on a folder that is not trusted (the dialog), or an install offer.
`lsp_offer_missing` returns whether it showed one.

A panel that stays open would show an old "Running · 4 min", so it redraws once a minute while open.
The task is dropped with the panel.

## R4. Saving collapsed folders

**Decision.** `SettingsStore::write(Scope::Workspace, "lsp.collapsed_folders", list)`. It already
keeps other keys, writes atomically, refuses a read-only or broken file and names it in the error.
Reading uses `layer_value(Scope::Workspace, …)`, so the user's and a folder's settings are never
looked at (FR-008).

The key does not become a field of `LspSettings`: that struct is merged over all layers, and a value
of the wrong type there would spoil the merged settings instead of counting as an empty list.

**When it is read.** Only when a workspace opens in the window. `set_workspace` also runs when a
workspace becomes Untitled and on Save As; reading there could drop what the window shows.

**Errors.** Only the toast, not `after_general_write`: that re-plans every folder's servers, and
folding changes no server.

**No file.** `file(Scope::Workspace)` is `None`: nothing is written and no error is shown.

## R5. Paths

**Decision.** `coris_workspace` owns the rule already used for `folders`: relative under the file's
folder, else absolute. Collapsed folders use the same function. Reading joins each entry with the
file's folder and compares canonical paths, so `./infra` works too.

**Save As.** It copies `settings` as they are on disk. A relative `infra` would point to another
place from a new folder, so `save_as` reads the list with the old base and writes it with the new
one. A value that is not a list is copied as it is.

Folders that left the workspace are filtered out when the list is written.

## R6. The scrollbar element

**Decision.** `scrollbars::top_dropdown(handle)`: an absolute layer with the component's `Scrollbar`,
its viewport taken from its layout, and the mode of R7. It sits on a wrapper that does not scroll, as
in `graph_view.rs`. The list keeps its own scroll handle.

Read in the component's source:

- it draws nothing and adds no hit area when the content fits (US2.1);
- while hidden it takes no presses, so the row under it can be clicked;
- a press on it stops there, so no row is chosen, no focus moves and the dropdown stays (US2.4);
- the thumb is up to 8 wide, 4 from the edge. The default track is 16 wide and would cover 4 px of
  the panel's row buttons, which end 12 from the edge. The helper sets the track to 12.

`vertical_scrollbar`, used by the chat, takes no mode, so it cannot be used here.

**Branch picker.** It gets a scroll handle and scrolls to the highlight as the quick pick does,
counting the "branches" and "remote branches" headings. US2.2 needs it.

## R7. The mode on each system

| System | Setting | Mode |
|---|---|---|
| macOS | any | `Scrolling`, also with "Show scroll bars: Always" (spec Clarifications) |
| Linux, GNOME, overlay scrolling on | `org.gnome.desktop.interface overlay-scrolling` = `true` | `Hover`: while scrolling, or with the pointer on it |
| Linux, GNOME, off; other desktops; no answer | | `Always` |
| Windows | | the component's own (`Hover` or `Always`, from the system) |

**Found.** GPUI's `should_auto_hide_scrollbars` reads the real setting on macOS, but on Linux it is
a field set to `false` and never changed. The component then maps `false` outside Windows to
`Hover`, so a Linux desktop with permanent scrollbars would show none until hovered. Neither is what
the spec asks, so the helper decides itself.

**Decision.** On Linux, when `XDG_CURRENT_DESKTOP` contains `GNOME`, run
`gsettings get org.gnome.desktop.interface overlay-scrolling` once at start, off the UI thread, and
keep the answer in a global. Until it arrives, and on any error, the scrollbar is permanent: the
visible choice is the safe one. The decision is a function of (system, desktop, answer), tested on
every platform.

**Weighed.** The XDG settings portal through `ashpd`, in the lock file through GPUI: a direct
dependency and an async client for one value. Changing the mode for the whole app: it would change
the chat and the Git Graph, which are out of scope.

**Not verified.** GNOME's key and behaviour are from general knowledge, not tried or looked up here; the quickstart
has the check on a real desktop.

## R8. Most urgent state

**Decision.** `coris_lsp::Urgency`, ordered `Stopped < Running < Waiting < Failed`, and
`ServerState::urgency()`. A folder's dot is the maximum over its servers. Both the server dot and the
folder dot take their colour from it. `Waiting` is starting or not installed. A running server that
reports progress is `Waiting` too, which keeps today's yellow dot.

The grey "not installed" rows of `053` are not servers of the folder and do not count.

## R9. Marking the match

**Decision.** `coris_project::search::Query` with the trimmed text; its `ranges(name)` both filters
and marks (first range only, as the design). It ignores case correctly outside ASCII, where
lower-casing first can shift byte positions. Colour: `theme::MATCH_HIGHLIGHT`, the design's `#5c4a2a`.

## R10. View Logs icon

`debug-restart`, `debug-stop`, `play`, `collapse-all` and `expand-all` are embedded. The View Logs
glyph is not. It is `output.svg` of `microsoft/vscode-codicons`, from its `main` branch: the npm
version named in `assets/icons/README.md` could not be downloaded. Its path is the design's.

## R11. Speed (SC-005)

A debug build, in a window test, 50 folders of 4 servers with 250 rows shown: 25 ms to open the
panel, 15 to 23 ms for a key press, 5 ms a frame. All under 100 ms, so the rows are drawn all at once.
