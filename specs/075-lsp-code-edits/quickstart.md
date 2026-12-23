# Quickstart: checking quick fixes, rename and format (075)

## Tests

```sh
cargo test -p coris_lsp
cargo test -p coris_project change
cargo test -p coris_project indent
cargo test -p coris_settings
cargo test -p coris_workspace menu
cargo test -p coris_ui
cargo test -p coris_ui -- --ignored rust_analyzer   # SC-002, SC-006, US4, US5; needs rust-analyzer and cargo
```

| Criterion | Where |
|---|---|
| SC-002 rename builds, Undo gives the same bytes | ignored test with rust-analyzer; bytes also in `coris_project::change` |
| SC-003 all or none | `coris_project::change`: outside, `.git`, link, changed, read-only, a write that fails; a window test for a tab changed meanwhile |
| SC-004 no change without the user | `coris_lsp` with the test server asking before, during and after a command; a window test on the disk |
| SC-005 menu within 100 ms, typing free | window tests with a server that hangs |
| SC-006 same text as `cargo fmt` | ignored test with rust-analyzer |
| FR-019 | window tests per story |

**Run with a real server** on 2026-12-23, macOS, rust-analyzer 0.3.3162: both ignored tests pass. Renaming a
function, a type and a method over several files leaves a folder where `cargo check` passes, and Undo gives the
same bytes (SC-002). Format Document gives the text of `cargo fmt` (SC-006). rust-analyzer counts a byte order
mark in a closed file, so an edit on its first line is refused (research R1). A third ignored test accepts a
completion with its import, goes through its arguments with Tab and reads the parameter hints (US4, US5).

**Walked by hand** on 2026-12-23, on macOS, by the user: "By hand" below, with a real server; it works.

**Not checked**:

- Anything on Linux: the walk, the tests and the screenshots were on macOS only.
- What VoiceOver and Orca speak: not reported from the walk. The tests read the names and roles.
- Servers other than rust-analyzer in the ignored tests, and two real servers for one file.

## By hand

Use a scratch folder, never a real project:

```sh
d=$(mktemp -d) && cd "$d" && cargo init --name scratch -q && git add -A
cat > src/pay.rs <<'RS'
pub fn refund(id: u32, cents: u32) -> u32 { id + cents }
RS
cat > src/main.rs <<'RS'
mod pay;
fn main() {
    let m: HashMap<u32, u32> = Default::default();
      println!("{} {}", pay::refund(1, 2), m.len());
}
RS
```

Open it in Coris, trust it, turn on language servers, and wait for the error on `HashMap`.

1. **Quick fix.** Put the cursor on the error: the bulb shows and no text moves. Press Quick Fix, choose the
   import, Enter. The error goes; one Undo takes the line back. Do the same from the hover and from
   PROBLEMS. On an empty line the key gives "No quick fixes here".
2. **Rename.** Open `main.rs` and type a space at its end without saving. Rename `refund` in `pay.rs` to
   `pay_back`. The message counts the places and names `main.rs` as left unsaved. Save it; `cargo check`
   passes. Undo from the message.
3. **Rename refused.** `chmod 444 src/main.rs`, close its tab, rename again: nothing changes, and the message
   names the file. Then try a keyword, a type of `std`, the name `1x`, and the module `pay`.
4. **An agent meanwhile.** Start a rename and write to `src/main.rs` from a terminal before Enter's answer,
   in a project large enough to be slow: "The file changed; try again".
5. **Format.** Format Document fixes the indent, leaves the file unsaved, and keeps cursor and scroll. Turn on
   Format on save: Save formats, auto save does not, Save without Formatting does not.
6. **Indentation.** In a TypeScript project with 4 spaces, and in one with tabs, formatting keeps the style
   and Tab types it.
7. **Completion** (US4). Accept an item that needs an import: the import is added, the line does not jump,
   Tab goes through the arguments, one Undo removes all of it.
8. **Parameter hints** (US5). Type `pay::refund(`, then `1,`, then `2)`.
9. **Without a server**, in a folder with servers off: every command is disabled, and nothing starts.
10. All keys on macOS and on Linux; F2 in the Explorer still renames a file. With VoiceOver, open the menu, the
    rename field and the popover.

Compare with the design, `screens/CodeEdits.dc.html`:

```sh
cargo run -p coris_ui --features visual-test --example shot -- <folder> /tmp/fixes.png <view>
```

The views for this feature are listed at the top of `crates/coris_ui/examples/shot.rs` as `code-edits=<state>:<file>`.
