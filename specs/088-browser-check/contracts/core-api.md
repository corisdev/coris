# Contract: core

## `coris_agent::pictures`

```rust
pub struct ToolPicture { pub mime, pub bytes, pub size, pub at, pub data, pub left_out }
pub enum LeftOut { TooLarge, Broken, Kind, TooMany, Old }
impl ToolPicture {
    pub fn read(mime: &str, base64: &str, at: u64) -> Self;   // checks length, kind and head; decodes no pixels
    pub fn line(&self) -> Option<String>;                     // "Picture not shown: image/tiff, 2.1 MB. Coris cannot draw this kind."
    pub fn name(&self, tool: &str, time: &str) -> String;     // for screen readers and for the exported text
}
pub fn first_frame(data: &[u8]) -> Option<image::RgbaImage>;   // slow: off the interface's thread
```

`ToolCall::lost_picture()`: the call finished, its tool is a screenshot tool, and it has no picture.

## `coris_agent::mcp::browser`

```rust
pub const NAME: &str = "browser";
pub const COMMAND: &str = "npx -y @playwright/mcp@latest --isolated";
pub fn request(port: u16) -> String;
pub fn to_add(draft: &str, port: u16) -> Option<String>;       // to the end of the draft: on a new line; not twice
pub fn requested(text: &str) -> Option<u16>;
pub fn warning(entry: &ServerEntry, browser: bool) -> Option<&'static str>;
pub fn caution(entry: &ServerEntry, browser: bool) -> Option<&'static str>; // the warning, or the line every browser gets
pub fn usable(server: &Server, tools: Option<&[Tool]>) -> bool; // on, whole, with a tool left on
pub enum Offer { NoServers, Missing, NotTrusted(String), Failed { name, reason }, Ready }
pub fn offer(takes_servers: bool, browser: Option<(&Server, bool)>, left_out: &[(String, String)]) -> Offer; // the table of data-model.md
pub fn looks_at(entries: &[Entry], port: u16) -> bool;         // the turn that runs
pub fn refused_port(call: &ToolCall) -> Option<u16>;
```

`AddKind::Browser` in `mcp`: `entry_from` and `default_name` treat it as `Command`.

## `coris_project::worktree_config`

```rust
pub fn port_answers(port: u16) -> bool;                        // opens and closes a connection, at most 200 ms each
impl Ports { pub fn command_of(&self, workdir: &Path, port: u16) -> Option<&str>; }
```

## `coris_workspace::StateStore`

`is_browser(key)`, `mark_browser(key)`; `forget_mcp(key)` forgets both.
