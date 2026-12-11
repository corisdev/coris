# Quickstart: verify the rename

Run from the repository root, on the pinned toolchain.

## 1. Quality gates (SC-001)

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

Expected: all three succeed. The test output includes the `coris_workspace` test that pins the
`coris-workspace` extension.

## 2. Crates and binary (FR-001, FR-002, User Story 1 scenario 1)

```sh
ls crates
cargo metadata --format-version 1 --no-deps --offline \
  | python3 -c 'import json,sys; m=json.load(sys.stdin); print(sorted((p["name"], [t["name"] for t in p["targets"] if "bin" in t["kind"]]) for p in m["packages"]))'
```

Expected: nine directories named `coris` and `coris_*`. Nine packages with the same names. The
only binary target is `coris`; nothing is named `ade`.

## 3. Window title (SC-002, User Story 1 scenario 2)

```sh
cargo run -p coris
```

Expected: a window titled "Coris" that also shows "Coris" in its body.

## 4. On-disk names (User Story 2)

The extension is checked by the unit test in step 1. For the settings paths, read
`crates/coris_settings/src/lib.rs` and `docs/ARCHITECTURE.md`. Both name
`~/.config/coris/settings.toml` and `<project>/.coris/settings.toml`. Reading and writing the files
arrives with M1; this feature fixes the names only.

## 5. Brand assets (User Story 3, FR-006)

```sh
ls assets/brand | wc -l        # 8
for f in assets/brand/*.svg; do
  cmp "$f" <(git -C ../coris-design show "0a29a70:brand/$(basename "$f")") || echo "DIFF $f"
done
```

Expected: `8` and no `DIFF` lines.

## 6. Nothing missed (SC-003)

```sh
git grep -nPi '(?<![a-z])ade(?![a-z])'
```

Expected: every match appears in the spec's "Kept on purpose" section, with a reason.

## 7. Versions unchanged (FR-007)

```sh
git diff main -- rust-toolchain.toml
git diff main -- Cargo.lock | grep '^[-+]version' || echo "no version changes"
```

Expected: no diff for the toolchain; "no version changes" for the lock file.
