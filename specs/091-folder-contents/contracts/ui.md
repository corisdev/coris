# Contract: texts and places (091)

Drawn in `screens/FolderContents.dc.html` (the cards are named below) and `screens/SettingsPermissions.dc.html`. What
differs from the drawing on purpose stands in `spec.md`, "Design reference".

## In every question about trust (cards 1 to 3, 6, 11)

Under the text of today, a box with a heading per group and a row per entry: name, then command in the code font.

| Group | Heading, row |
|---|---|
| Cannot be read | First, in yellow: ".claude/settings.json. It cannot be read. Coris cannot tell what it brings." |
| Hooks | "1 hook" · SessionStart `node .claude/hooks/start.js` |
| Servers | "1 MCP server" · docs `npx -y docs-mcp` |
| Programs and settings | "1 program or setting" · statusLine `./status.sh` |
| Allowed | "2 commands allowed without asking" · `Bash(npm run *)`; with other rules "3 rules that let agents do more" |
| Read only | "Also gives agents 4 skills and 2 instruction files"; alone "Coris found nothing that runs. It gives agents 4 skills" |
| Nothing | "Coris found no hooks, servers or rules for agents in this folder." |

- At most three entries per group, then "and 5 more". "Show All" on the left of the footer opens the page, unless the
  list is empty. Cancel is the default.
- A row is a link: it opens the file at its line, and the question stays. File and line show while it is pointed at
  or focused; ↑ and ↓ go from row to row. A long command is cut in the middle; the tooltip has it whole.
- Hidden characters show as `⟨U+200B⟩` in yellow, with "1 character that cannot be seen" under the row.
- For several folders at once (listing tasks), a block for each with counts only; a click opens its page.

## The question after a change (cards 4 and 5)

| Part | Text |
|---|---|
| Title | web brings something new for agents |
| Title, never reviewed | web brings something that agents run |
| In a worktree | Worktree on `agent/cart-test` |
| Text | Hooks and servers run with your access as soon as an agent starts. |
| Entries | New, Changed (with "before …", or "Changed since you allowed it"), Gone (struck through). None when never reviewed |
| Buttons | Cancel, Start Without Them, Allow Changes ("Allow", when never reviewed) |

It opens by itself when the user pressed Send or Start in this session.

## The bar and the sidebar (cards 7 and 8)

- Waiting: the title of the question with "Review…". The session has the chip "Review" and counts in "need you" while
  something of it is held back. After Cancel the bar stays, but the session no longer counts.
- After "Start Without Them": "Works without what web brings: 1 hook, 1 server" with "Review…"; in the sidebar "works
  without 1 hook, 1 server". It does not count.
- Side chats have no bar.

## The page "What web brings" (cards 9 and 10)

A center tab, one for each folder and worktree. A card per group with every entry: name, text, agent, file and line; a
click opens the file at that line. What is only read comes last, one row for each skill and file.

| State on top | Text | Button |
|---|---|---|
| Allowed on 26 December | Agents run what is listed here | |
| Nothing to allow | Agents run nothing from this folder that Coris knows of | |
| Not reviewed | You have not seen this list since you trusted the folder | Allow |
| Changed | 2 new, 1 changed since you allowed it on 26 December | Allow Changes |
| Restricted | Nothing listed here runs | |

While a question is open for this folder, its buttons stand there instead. Under it, when a limit was reached: "This list
is not whole. The folder has more files than Coris reads."

At the end "What this list cannot know": what a listed script or server starts in turn; skills in folders that git
ignores; agents other than Claude Code and Codex, and sessions in a terminal.

## Settings › Permissions › TRUSTED FOLDERS (card 10)

"Its code may run · 2 hooks, 1 server" or "Nothing from it runs · 1 hook". The end is a link to the page. A trusted folder
shows "Changed" or "Not reviewed" there when that is so; one with nothing that runs "Nothing for agents".

## Commands

| Command | Where |
|---|---|
| Agent: Show What This Folder Brings… | The palette. With several folders it asks which |
| Show What This Folder Brings | The menu of a folder in the file tree |
