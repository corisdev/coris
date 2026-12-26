//! Writes a screenshot of the main window, rendered off screen, to compare
//! with the design. See `coris_ui::visual` for the arguments.
//!
//! ```sh
//! cargo run -p coris_ui --features visual-test --example shot -- <folder> <out.png> [files[:compact]|search[=query]|replace=<find>:<text>|results=<query>|changes|graph|chat[=plus|folders|own][:compact]|plan[=menu|tab|changes|answered|shown]|findings[=ticked|fixed|moved|again|none|many|stopped|failed|diff|review|narrow]|browser[=menu|narrow|starting|offer|choose|add|trust|untrusted|failed|stopped|ended|silent]|sessions[=picker|ask|read|rename|archive|paused|received|queue|kept|tasks|task|draft|narrow]|split[=edit|agents|problem|running|list|stopped|part|results|early|queue|denied|archive|lead|narrow]|after-turn[=passed|running|menu|dialog|several|stopped|none]|brings[=long|empty|unread|several|changed|never|bar|without|page|whole|settings]|pull[=popover|passed|comments|message|old|merged|left|closed|hint|signin|narrow|on|held|refused|went-off|ready|blocked|ask|now|now-failed|fix|narrow-ask]|diagrams[=mistakes|nested|tab|plan|preview]|new-session[=model|folders]|settings|agents|general[=user]|git[=user]|permissions|mcp|keymap|palette[=query]|quick-pick=<files|commands|recent>|welcome|dialog=<name>|toasts|banners|lsp=<file>|code-edits=<state>:<file>|lsp-panel=<file>|lsp-settings|lsp-offer=<file>|lsp-installed|terminal-find[=text]|tasks-running[=cards]|task-output[=none]|find=<file>:<text>|formatter=<ask|later|failed|on|off>:<file>|references[=word]|peek=[references:|unified:|split:]<word>|calls=<word>|tests[=<file>[:card|menu|failed]]|tabmenu=<file>|editormenu=<file>|theme-picker|appearance[=fonts|ui-font|code-font|chat-width|reduce-motion|list|missing|compact]][@<theme>]
//! ```

fn main() {
    let mut args = std::env::args().skip(1);
    let folder = args.next().unwrap_or_else(|| ".".into());
    let out = args.next().unwrap_or_else(|| "shot.png".into());
    let view = args.next().unwrap_or_else(|| "files".into());
    coris_ui::visual::screenshot(folder.as_ref(), out.as_ref(), &view);
}
