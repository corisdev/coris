# Quickstart: Settings, Permissions page

## 1. Gates

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

While iterating:

```sh
cargo test -p coris_agent permissions      # SC-004: decisions, merge, splitter
cargo test -p coris_agent --test process   # driver answers by policy (SC-005)
cargo test -p coris_settings layer_value
cargo test -p coris_ui permissions_view    # SC-003 window tests
```

## 2. Screenshot against the design

```sh
cargo run -p coris_ui --features visual-test --example shot -- <folder> /tmp/coris-shot/permissions.png permissions
```

Compare with `../shoal-design/coris/screens/SettingsPermissions.dc.html` at 1440×900. Check row heights 42/38/34/36 and the 340-wide right column (SC-002).

## 3. By hand

Open a workspace with two folders.

1. **Mode and actions**: Settings › Permissions, scope User.
   - Pick Accept edits: the hint changes.
   - Set "Push to a remote" to Deny: Deny turns red, the preview shows `"git_push": "deny"`, and `~/.config/coris/settings.json` holds it.
   - Switch to the Workspace scope: looser options than the user's are disabled, with the tooltip.
2. **Rules**: type `rm -rf *`, press "+ Deny"; type `cargo test *`, press "+ Allow"; press "+ Allow" again with the same text: one rule only. Remove one: it leaves the file.
3. **Trust**:
   - Switch a folder to Trusted: the label and description change.
   - In the Source Control panel, a write in that folder no longer asks for trust.
   - Nothing changed inside the folder (`git status` clean).
4. **Decisions** (any ACP agent, e.g. the fake agent or Claude Code), in a trusted folder:
   - Ask the agent to run `rm -rf build`: refused at once, with "Refused by rule `rm -rf *`" in the chat and no card.
   - Ask it to run `cargo test`: runs, with "Allowed by rule …".
   - Ask it to run `cargo test && echo hi`: a card appears (echo has no rule).
   - Press "Always allow" on a `npm run lint` card: `npm run *` for that folder appears in COMMAND RULES.
   - Set "Run terminal commands" to Deny while the session runs: the next command is refused without a restart.
5. **Restricted folder**: switch the folder back to Restricted. An edit request is refused with "<folder> is restricted. Trust it in Settings › Permissions", even in Auto.
