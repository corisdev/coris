# Quickstart: verify the main window shell

Run from the repository root, on the pinned toolchain, with `../shoal-design` checked out.

## 1. Quality gates and window tests (SC-001, SC-002, US1 s4, US3 s3, US4 s1)

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

Expected: all pass. `coris_ui` runs five window tests: `regions_have_the_designed_sizes`,
`sidebars_keep_their_width_in_a_narrower_window`, `center_tabs_switch_the_center_column`,
`right_tabs_switch_the_right_sidebar`, `show_changes_opens_the_changes_tab`. They need no display.

## 2. Tokens and literals (FR-001, FR-002, FR-003)

```sh
grep -nE '0x[0-9a-fA-F]{6}|rgba?\(|hsla\(' crates/coris_ui/src/*.rs | grep -v theme.rs
grep -nE 'px\([0-9.]+\)' crates/coris_ui/src/*.rs | grep -v theme.rs
git -C ../shoal-design show 0a29a70:README.md | grep -oE '`#[0-9a-f]{6}`' | tr -d '`#' \
  | while read h; do grep -qi "0x$h" crates/coris_ui/src/theme.rs || echo "MISSING $h"; done
```

Expected: no output from any of the three (research R1, R3).

## 3. Dependencies (FR-005, FR-008)

```sh
grep -rn 'gpui' crates/*/Cargo.toml
git diff main -- Cargo.toml
cargo tree -p coris -e normal --depth 1
```

Expected: `gpui` appears only in `crates/coris_ui/Cargo.toml` (normal and dev-dependency) and,
through `coris_ui`, the binary. The workspace `Cargo.toml` has no new dependency.

## 4. Run it (US1–US4, SC-003)

```sh
cargo run -p coris
```

At 1440 × 900, side by side with `../shoal-design/coris/screens/Main.dc.html` in a browser:

- Title bar with the mark and `shop-platform`; sessions in three folder groups; chat column
  centered, at most 760 wide; composer controls in the order of US3 scenario 2.
- Click Chat / Terminal / `orders.rs`, then Files / Changes / Search: content and active tab change.
- Resize the window narrower (to about 1200): sidebars keep their width.
- Every visible difference is in the spec's "Deviations from the design" table.
- Nothing starts: no child processes (`pgrep -P $(pgrep -n coris)` is empty).
