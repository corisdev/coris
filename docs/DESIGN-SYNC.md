# Keeping specs in step with the design

The interface is designed in a separate repository, `shoaldev/shoal-design`, expected as a sibling
checkout at `../shoal-design`. It holds the design of every Shoal app; Coris is its `coris/` folder. Specs that implement a screen record which design commit they were
written against, in a **Design reference** block near the top of `spec.md`:

    **Design reference**: `shoaldev/shoal-design` @ `<commit>`
    **Screens**: `coris/screens/Main.dc.html`, `coris/screens/Tokens.dc.html`

Specs written before 2026-12-23 name the repository `corisdev/coris-design` and the screens without
`coris/`. It is the same repository under its old name, and the commits they record are still valid.

## When the design changes

1. `git -C ../shoal-design pull`
2. Read `../shoal-design/coris/CHANGELOG.md` from the top down to the commit recorded in the spec.
3. For each entry that names a screen listed in the spec's **Screens**, look at what changed:
   `git -C ../shoal-design diff <recorded commit>..HEAD -- coris/screens/<Screen>.dc.html`
   For a commit from before the move, name both paths:
   `git -C ../shoal-design diff <recorded commit>:screens/<Screen>.dc.html HEAD:coris/screens/<Screen>.dc.html`
4. Update the spec first: acceptance scenarios, requirements, sizes. Then update the code to match
   the spec. Then set the spec's Design reference to the new commit.
5. If a design change affects no existing spec (a new screen, for example), write a new spec for it.

A spec whose Design reference is behind `../shoal-design` HEAD, with changelog entries touching its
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
