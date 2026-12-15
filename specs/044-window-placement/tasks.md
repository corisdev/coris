# Tasks: Window placement and the Linux desktop entry

**Input**: `specs/044-window-placement/spec.md`

- [X] T001 `WindowPlacement`, `Layout::window`, `last_window` table, schema version 5 (`crates/coris_workspace/src/lib.rs`, `state.rs`); tests `a_placement_fits_a_display_that_holds_its_centre_and_its_size`, `the_last_window_round_trips_and_a_version_4_database_gains_it`
- [X] T002 Track, save and restore the placement (`crates/coris_ui/src/lib.rs`, `workspace_actions.rs`, `editing.rs`, `windows.rs`); test `a_window_opens_where_it_was_closed`
- [X] T003 Application id on the window; desktop entry and icon in the Linux archive; macOS package fails without the icon (`crates/coris_ui/src/lib.rs`, `assets/linux/`, `.github/workflows/release.yml`, `scripts/package-macos.sh`, `README.md`)
- [X] T004 `docs/ARCHITECTURE.md`: the state database's tables; `036` spec note
