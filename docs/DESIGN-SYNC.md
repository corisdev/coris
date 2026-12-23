# Keeping specs in step with the design

The interface is designed in a separate repository, `shoaldev/coris-design`, expected as a sibling
checkout at `../coris-design`. Specs that implement a screen record which design commit they were
written against, in a **Design reference** block near the top of `spec.md`:

    **Design reference**: `shoaldev/coris-design` @ `0a29a70`
    **Screens**: `screens/Main.dc.html`, `screens/Tokens.dc.html`

## When the design changes

1. `git -C ../coris-design pull`
2. Read `../coris-design/CHANGELOG.md` from the top down to the commit recorded in the spec.
3. For each entry that names a screen listed in the spec's **Screens**, look at what changed:
   `git -C ../coris-design diff <recorded commit>..HEAD -- screens/<Screen>.dc.html`
4. Update the spec first: acceptance scenarios, requirements, sizes. Then update the code to match
   the spec. Then set the spec's Design reference to the new commit.
5. If a design change affects no existing spec (a new screen, for example), write a new spec for it.

A spec whose Design reference is behind `../coris-design` HEAD, with changelog entries touching its
screens in between, is out of date.

## What the design decides and what it does not

The design decides layout, sizes, colors, type, wording of labels, and which interactions exist.
It does not decide data models, crate boundaries or behavior under failure; those come from the
spec and `docs/ARCHITECTURE.md`. Sample data in the screens (repository names, branch names,
messages) is illustrative and is not a requirement.

## Comparing the window with the design

`crates/coris_ui/examples/shot.rs` renders the real main window off screen (macOS, Metal) and writes
a PNG, so a view can be put next to its design screen without screen-recording permissions:

    cargo run -p coris_ui --features visual-test --example shot -- <folder> <out.png> [files|search[=query]|changes]
