# Quickstart: checking the Tasks view

## Automated

```sh
cargo test -p coris_project tasks
cargo test -p coris_terminal
cargo test -p coris_workspace state
cargo test -p coris_agent task_
cargo test -p coris_ui tasks
```

then the three quality gates of `CLAUDE.md`.

## A workspace to walk through

```sh
mkdir -p /tmp/tasks-demo/api/src/bin /tmp/tasks-demo/api/.cargo /tmp/tasks-demo/web
cd /tmp/tasks-demo/api && git init -q
printf '[package]\nname = "api"\nversion = "0.1.0"\nedition = "2024"\n' > Cargo.toml
printf 'fn main() {}\n' > src/main.rs
printf 'fn main() {}\n' > src/bin/seed.rs
printf '[alias]\nci = "test --all"\n' > .cargo/config.toml
printf 'migrate:\n    echo migrate\n_private:\n    echo no\nfail:\n    exit 101\nslow:\n    sleep 30\n' > justfile
cd ../web && git init -q
printf '{ "scripts": { "dev": "sleep 3", "lint": "echo ok" } }\n' > package.json
printf 'build:\n\techo build\n.PHONY: build\n%%.o: %%.c\n\techo no\n' > Makefile
cargo run -p coris -- /tmp/tasks-demo/api /tmp/tasks-demo/web
```

| Step | Expect | Spec |
|---|---|---|
| Open the workspace, select the play-in-a-square icon after Source Control | "Tasks" with Filter, Refresh, Collapse All; `api Rust` › `Cargo Cargo.toml` (build, test, clippy, run api, run seed, ci "alias · test --all"), `justfile` (migrate, fail, slow; no `_private`); `web` › `npm scripts` (dev, lint, dimmed install), `Makefile` (build only); the footer line. `ps` shows no new process | US1 1–6, 9, 10; SC-002 |
| Hover a task | Run in terminal, Run and send failures, More on the right | US1 7 |
| Press Run on `migrate` (first run in the folder) | "Trust and continue" dialog; Cancel runs nothing; accept → a terminal opens in `api`, prints `migrate` and "Task finished in 0s", stays open; RUNNING AND RECENT shows "migrate api · echo migrate ✓ 0s" | FR-007; US1 8; US2 1, 5, 7 |
| Run `slow`, then Stop | spinner and elapsed time each second; after Stop the row says "stopped" within 5 s | US2 2, 3 |
| Run `fail` | "exit 101" in red and "Send to agent" | US2 4 |
| Click the `fail` row; close its terminal; look at the row | the terminal is shown; after closing, the row offers Run again only | US2 6 |
| Start a session on `api`, press "Run and send failures" on `fail` | one user message "`just fail` failed with exit code 101 in api:" with the output; on `migrate` nothing is sent | US3 1, 3 |
| While the session is in a turn, "Run and send failures" on `fail` | the message is a row of the session's queue | US3 4 |
| Type a draft in the composer, press "Send to agent" on the failed row | the Chat tab shows the session; the message follows the draft; nothing is sent | US3 2 |
| Select a session of `web`, hover a task of `api` with no `api` session | both send actions disabled, tooltip "No session for api" | US3 5 |
| Start a session on `api` in a worktree, "Run and send failures" on `fail` | the terminal's directory is the worktree; the row names its branch | US3 6 |
| Edit `justfile` (add a recipe) | the recipe appears within 2 s | US5 2 |
| Break `package.json` (remove a brace) | "Could not read package.json" on that source; `Makefile` still lists | Edge Cases |
| Filter "test"; Escape | only matching tasks with their parents; Escape restores | US5 1 |
| Collapse All; restart | folders collapsed, and still collapsed after the restart | US5 3 |
| More on `build`: Copy command, Open definition, Pin | clipboard `cargo build`; `Cargo.toml` opens; `build` listed on top until Unpin, also after a restart | US5 4, 5 |
| Terminal › Run Task…, Run Last Task, Show Running Tasks…, Stop Task… | the picker lists "api › Cargo › test" …; items are disabled with nothing to act on | US5 6 |

## Other sources (P3)

Add to `web`: `Taskfile.yml`, `compose.yaml` with two services, `deno.json`, `composer.json`, `pyproject.toml` with `[project.scripts]`, `envs/dev/main.tf`, `build.gradle`.

| Step | Expect | Spec |
|---|---|---|
| Open the view | every source lists at once except Gradle: "Press Refresh to list" | US4 1–3, 5 |
| Run Terraform `apply` | a confirmation names `terraform apply` and `envs/dev`; nothing runs before Confirm | US4 4 |
| Refresh in a folder that is not trusted | the warning says listing runs the project's build scripts; Cancel lists the parsed sources only | US4 7 |
| Refresh after trusting, with Gradle installed | Gradle's tasks; Compose shows "0 of 2 up"; restart → Gradle's tasks are there and `ps` shows no Gradle; touch `build.gradle` → "May be out of date" | US4 2, 6 |
| Refresh with `PATH` lacking `gradle` and no wrapper | "gradle not found"; cached tasks stay | Edge Cases |

## Visual check

```sh
cargo run -p coris_ui --features visual-test --example shot -- /tmp/tasks-demo/api /tmp/tasks.png tasks
```

Compare with `../shoal-design/coris/screens/Tasks.dc.html` @ `adafc19`: row heights, indents, the section label, the spinner, "exit 101", "✓ 8s", the "Send to agent" button, the icon in the bottom bar.
