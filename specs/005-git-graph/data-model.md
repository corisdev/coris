# Data model: Git Graph and commit actions

## Core (`coris_git`)

### `CommitInfo`

| Field | Type | Rule |
|---|---|---|
| `id` | `CommitId` | full hash |
| `short_id` | `String` | 7 characters |
| `parents` | `Vec<CommitId>` | first parent first |
| `summary` | `String` | first line of the message |
| `author` | `String` | author name |
| `author_kind` | `AuthorKind` | `You` when the author email is the repository's `user.email`, else `Other` |
| `time` | `i64` | author time, seconds since the epoch |

### `RefLabel`

`name: String` (`main`, `origin/main`, `v1.4.0`, `HEAD`), `kind: RefLabelKind` (`Head`, `Branch`, `Remote`, `Tag`). Order on a commit: `Head`, `Branch`, `Remote`, `Tag`.

### `GraphRow`

| Field | Type | Rule |
|---|---|---|
| `commit` | `CommitInfo` | |
| `refs` | `Vec<RefLabel>` | |
| `lane` | `usize` | the dot's column |
| `color` | `u8` | the dot's color index (0 to 3) |
| `segments` | `Vec<LaneSegment>` | what to draw in the cell |

### `LaneSegment`

`from: usize`, `to: usize`, `kind: SegmentKind`, `color: u8`.

| Kind | Meaning |
|---|---|
| `Through` | a vertical line in lane `from` over the whole row (`from == to`) |
| `Join` | from the top of lane `from` to the dot in lane `to` |
| `Leave` | from the dot in lane `from` to the bottom of lane `to` |

A first parent in the same lane is a `Leave` with `from == to`; a fork or merge gives a `Join` or `Leave` between two lanes (drawn as a curve).

### `LaneState`

`lanes: Vec<Option<Slot>>` with `Slot { waiting_for: CommitId, color: u8 }`, `next_color: u8`. `push(&mut self, id, parents, is_head) -> (lane, color, segments)` is the pure function of R2. It never holds more lanes than open branches.

### `GraphWalker`

Holds the repository path, the ids in order, the cursor, `LaneState`, the label map and the identity. `new(path, filter)`, `next_page(limit) -> Vec<GraphRow>`, `shown()`, `total()`, `done()`. `Send`, not `Sync`; the UI keeps it in a `Mutex`.

### `CommitDiffs`

`files: Vec<FileDiff>` (at most 300, in path order) and `total_files: usize`.

### `DiffSide::Commit`

Third value: old side is the first parent (empty tree for a root commit), new side the commit. No hunk operations.

## UI (`coris_ui`)

### `Graph` (state of the tab)

| Field | Rule |
|---|---|
| `repo: RepoId` | the repository shown |
| `filter: Option<String>` | the branch, `None` for all branches |
| `rows: Vec<GraphRow>` | loaded so far |
| `walker: Arc<Mutex<GraphWalker>>` | |
| `total: usize` | commits in the walk |
| `loading: bool` | a page is being read |
| `selected: Option<usize>` | index into `rows` |
| `diff: Option<DiffId>` | hidden `DiffKey::Commit` tab of the selection |
| `menu: Option<GraphMenu>` | `Repo` or `Filter` open |
| `error: Option<String>` | the walk failed (the empty state says why) |

### `DiffKey::Commit { root, id }`

A diff tab key with no tab in the bar: `Diffs` marks it `hidden`; the graph reads it through the same `DiffTab.data`.
