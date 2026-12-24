# Changelog

All notable changes to Coris are listed here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/) and the project uses
[Semantic Versioning](https://semver.org/). Entries are generated from commit
messages by [git-cliff](https://git-cliff.org); see CONTRIBUTING.md.

## [0.1.0-alpha.24] - 2026-12-24

### Features

- **agent:** Tag remote control in the composer (040) ([`7c4d201`](https://github.com/shoaldev/coris/commit/7c4d201f9ad7baf7dd5d673e76cf0ccbc528064c))
- **ui:** Replace in files with preview and undo (072) ([`95fdb53`](https://github.com/shoaldev/coris/commit/95fdb533f34f553c416c58ef619e72620346463d))
- **ui:** Mark changed lines beside the line numbers (068) ([`d14a7ad`](https://github.com/shoaldev/coris/commit/d14a7ada09291d009218e04e965c52acc2d84d4f))
- **ui:** Quick fixes, rename, format and completion edits (075) ([`7bcc89c`](https://github.com/shoaldev/coris/commit/7bcc89c12c36df652cc69aa9148f3db3ff2e58ec))

### Bug fixes

- **ui:** No progress bar when git status is read on focus (042) ([`551e7c7`](https://github.com/shoaldev/coris/commit/551e7c7a78d55d19bbedcf786dc06148f453f94a))
- **agent:** Count a subagent's steps and render its answer (049) ([`da31090`](https://github.com/shoaldev/coris/commit/da31090b2077e79476be534038c326f30a3149ee))

### Specifications

- **spec:** Plan and tasks for replace in files (072) ([`82fbca8`](https://github.com/shoaldev/coris/commit/82fbca8fecdb636b65da2715b1001b46efe0b9d5))
- **spec:** Plan and tasks for lsp code edits (075) ([`1671cce`](https://github.com/shoaldev/coris/commit/1671ccedbdf1863c47fd0fb2b504a46559300ccd))

### Documentation

- **design:** Point at shoal-design, the design of every app ([`fe06b79`](https://github.com/shoaldev/coris/commit/fe06b79f2647f660320c51adae62d432f4cec43b))

### Miscellaneous

- Follow the organization's new name, shoaldev ([`be63b8c`](https://github.com/shoaldev/coris/commit/be63b8cc5001671c035c8a2f0c1dca3295b21cf2))
- Rename the app id to dev.shoal.Coris ([`b0b6c13`](https://github.com/shoaldev/coris/commit/b0b6c13b8470cc6fc84129de9cc7955f479259b4))
## [0.1.0-alpha.23] - 2026-12-23

### Features

- **ui:** Terminal links, find, split and menu commands (071) ([`ab2ee2a`](https://github.com/shoaldev/coris/commit/ab2ee2af88a63e7866497d00b8eeb88c71bf6358))
- **ui:** Read, comment on and approve the agent's plan (069) ([`61c3241`](https://github.com/shoaldev/coris/commit/61c3241f678930f520226545caec385457d073c3))
- **ui:** Remote delete, pull, archive in the graph branch menu (038) ([`c68cbac`](https://github.com/shoaldev/coris/commit/c68cbac10b0df4d1fcef37ec2ce113511c694b05))
- **ui:** Search and fold the folders of the LSP menu (019) ([`9090d98`](https://github.com/shoaldev/coris/commit/9090d989a90e5ce522eee9b02f84887e35ca8102))
- **ui:** Find and replace in a file as in VS Code (010) ([`57d69d3`](https://github.com/shoaldev/coris/commit/57d69d3ac1769057415068a4f71be1182cedea7e))
- **ui:** Code colours of One Dark Pro Mix as in VS Code (018) ([`fdf39a0`](https://github.com/shoaldev/coris/commit/fdf39a0ace5bcf5226a381b6976fd992eb9782ea))
- **ui:** Open search results in a preview tab as in VS Code (010) ([`0bd3e3b`](https://github.com/shoaldev/coris/commit/0bd3e3b725a7e12037891a77cd2b2f4008d006bb))
- **ui:** Colour themes and the Appearance page (016) ([`37b36ce`](https://github.com/shoaldev/coris/commit/37b36ced56d122fdbc489b8a1238d2122f4c26a9))
- **ui:** Language servers panel and top list scrollbars (083) ([`ffb8f46`](https://github.com/shoaldev/coris/commit/ffb8f467f34b1bd771134ca629c6369859cbae0c))
- **ui:** List references in a tab of their own (019) ([`be68d96`](https://github.com/shoaldev/coris/commit/be68d9679308764962c7d7d82734e49c1f417975))
- **ui:** Editor context menu with vs code names (084) ([`0912f80`](https://github.com/shoaldev/coris/commit/0912f801d020e2672dd5be1df96cd4a332c6b732))
- **agent:** See, read and stop background tasks (073) ([`bb1d95d`](https://github.com/shoaldev/coris/commit/bb1d95d8fa2bdccaebd09b83e11015798247c293))
- **ui:** Check for updates from the menu without settings (045) ([`3a6f135`](https://github.com/shoaldev/coris/commit/3a6f135f5ffe94e0bc923fee55934073a023a07e))
- **workspace:** Follow the renamed release list (045) ([`7821964`](https://github.com/shoaldev/coris/commit/7821964209edc027d609121a3dc1bdf6ec811dbd))

### Bug fixes

- **ui:** Resize the diff list when its data changes ([`d2ce868`](https://github.com/shoaldev/coris/commit/d2ce8681ae9f49747d669c9348fad697855e9a0f))
- **agent:** Keep the last log lines of a stopped mcp probe (051) ([`231124d`](https://github.com/shoaldev/coris/commit/231124d621bb074aca0f5e0b07933e741473c1e9))

### Specifications

- **spec:** Plan and tasks for terminal links, find and split (071) ([`c802fbe`](https://github.com/shoaldev/coris/commit/c802fbe30fb9d8022d8d215660582795a193fcc3))
- **spec:** Plan and tasks for plan review (069) ([`a742d20`](https://github.com/shoaldev/coris/commit/a742d203227acd2ea7220c61992b1c171a636ba1))
- **spec:** Editor context menu with vs code names (084) ([`491395b`](https://github.com/shoaldev/coris/commit/491395bc820fd540311cfb381d5527db65f40b04))
- **spec:** Plan and tasks for background tasks (073) ([`f507d0f`](https://github.com/shoaldev/coris/commit/f507d0fac27b25f92f9d551009c135c6203c52e7))

### Tests

- **ui:** Wait for terminal output on dash and slow machines (071) ([`9fc4a5f`](https://github.com/shoaldev/coris/commit/9fc4a5fa734a2df8d9c93a4dce256b3ec668a6e7))
## [0.1.0-alpha.22] - 2026-12-23

### Features

- **ui:** Cut whole lines and wrap selections in quotes (018) ([`87f8f3e`](https://github.com/shoaldev/coris/commit/87f8f3e154260e5c353d438afdca901bbf02e11a))
- **ui:** Editor commands of the menus (068) ([`f79369a`](https://github.com/shoaldev/coris/commit/f79369a42e643f2543ad09dfe3e733d115533bac))

### Bug fixes

- **ui:** Give history titles room with icon actions (028) ([`2323c6d`](https://github.com/shoaldev/coris/commit/2323c6dc9e48bace4b17aaa5fcff09461c86e804))
- **ui:** Crop tall pasted images to their thumbnail (043) ([`4afdef1`](https://github.com/shoaldev/coris/commit/4afdef18489e9f6e743a05c36cddb3569b3ff6ee))
- **ui:** Keep worktree mark and tally in session rows (027) ([`f96938a`](https://github.com/shoaldev/coris/commit/f96938a2998cc592686a4bde2d121f2c648a0e36))

### Performance

- **agent:** Save only what changed, in the background (070) ([`6b0a202`](https://github.com/shoaldev/coris/commit/6b0a2020a2f480ee300a04e4cf874d58edc0f90b))

### Specifications

- **spec:** Specify the editor commands of the menus (068) ([`61de240`](https://github.com/shoaldev/coris/commit/61de240fde8cbcf8441e3895d68d90b702fa99fa))
- **spec:** Review the agent's plan before it starts (069) ([`a225e24`](https://github.com/shoaldev/coris/commit/a225e249f354cdbc82fd335b50c79ecf5029f47c))
- **spec:** Save sessions without blocking the interface (070) ([`c0cd904`](https://github.com/shoaldev/coris/commit/c0cd904daa977b113f500ce84c671f92a0b9e5db))
- **spec:** Specify terminal links, find and split (071) ([`56a7c79`](https://github.com/shoaldev/coris/commit/56a7c79c53f6842c6fa8a63a80b5a1a4f3a76292))
- **spec:** Specify replace in files (072) ([`6bc5584`](https://github.com/shoaldev/coris/commit/6bc558418a618cadad4ef233d46d0916894f5e2c))
- **spec:** Show and stop the agent's background tasks (073) ([`9727a42`](https://github.com/shoaldev/coris/commit/9727a42ab0157f9faa912231290782d5d8cda782))
- **spec:** Follow a session's pull request on github (074) ([`e53cff3`](https://github.com/shoaldev/coris/commit/e53cff34c90b0dbc232bd6925f1fbe9733e2ade5))
- **spec:** Specify quick fixes, rename and format (075) ([`c927916`](https://github.com/shoaldev/coris/commit/c9279169c168242275dde8748052eed3ba6de10d))
- **spec:** Point quick fixes and rename at their design (075) ([`314e571`](https://github.com/shoaldev/coris/commit/314e571baca47ba7b4090964a8d77cadae4cb157))
- **spec:** Share one undo command for changes in files (072) ([`2deb35a`](https://github.com/shoaldev/coris/commit/2deb35abdfe83a7f1f50fc96dd1d35227ea8653f))
- **spec:** Specify task problems and tasks.json (076) ([`5999bbf`](https://github.com/shoaldev/coris/commit/5999bbf3811effbb9dbac8d925d8dba1b434146e))
- **spec:** Specify the tests view and marks in code (077) ([`496b3d7`](https://github.com/shoaldev/coris/commit/496b3d7cc8be3f265dd52c921226eb04f3824ad4))
- **spec:** Specify peek and call hierarchy (078) ([`a921e6b`](https://github.com/shoaldev/coris/commit/a921e6bd336dc4473bdc7980e65a8b03dc74e6e8))
- **spec:** Specify diagrams in markdown (079) ([`b7bbd80`](https://github.com/shoaldev/coris/commit/b7bbd803786c3bff94136de0f420b08c1c50cdd3))
- **spec:** Point specs at their new screens (077, 078, 079) ([`ac88963`](https://github.com/shoaldev/coris/commit/ac88963e915009b2490e307f630beb09947e5d6b))
- **spec:** Follow the Tests icon in the design (077, 078, 079) ([`10a8d22`](https://github.com/shoaldev/coris/commit/10a8d223e5a6ffc46d5fe670f03965961c7bbebb))
- **spec:** Search results to the agent and in a tab (080) ([`52e981b`](https://github.com/shoaldev/coris/commit/52e981b111e3686b0640d36b7d98a0791710124d))
- **spec:** Run tests after the agent's turn (082) ([`5fca7e3`](https://github.com/shoaldev/coris/commit/5fca7e3f470c900b6db72797827b338baaf34d8b))
- **spec:** Point specs at their new screens (080, 082) ([`ec6898a`](https://github.com/shoaldev/coris/commit/ec6898a91fcc8f86f16456016879ae8fc7bdfb9f))
- **spec:** Plan and tasks for session saving (070) ([`da49cba`](https://github.com/shoaldev/coris/commit/da49cba43f30fa36fc3589c8b38f7ff21b8223ee))
- **spec:** Plan and tasks for the editor commands (068) ([`7cc6cdb`](https://github.com/shoaldev/coris/commit/7cc6cdbc563e50e1f12c5b6d6162868ada49d3fc))

### Documentation

- List the planned features in the readme ([`2a723e7`](https://github.com/shoaldev/coris/commit/2a723e7ba178bf4c26e70ff6009165bc3ecb3873))
- Add tasks, timeline and previews to the readme ([`22d143d`](https://github.com/shoaldev/coris/commit/22d143db2c5960fee1dcd1ab0ee4e7a7614c7f63))
- Add the home page and the docs site (#6) ([`7225f3f`](https://github.com/shoaldev/coris/commit/7225f3f5f08f56e0c1ed4c7d4f8a00362bc1c5de))

### CI

- Skip docs-only pushes and prune caches daily ([`3621c1d`](https://github.com/shoaldev/coris/commit/3621c1d1371273a723dcf0afb4ac8204eab3ff87))
## [0.1.0-alpha.21] - 2026-12-22

### Features

- **ui:** Folder dialog, sync count, search and terminal clear (067) ([`29c69b4`](https://github.com/shoaldev/coris/commit/29c69b4d4926bcdfc6bcf306dc934f8b3d6f99d8))

### Bug fixes

- **ui:** Show the selected session's terminal in its tab (012) ([`b1ddfeb`](https://github.com/shoaldev/coris/commit/b1ddfebd3e76b1bf0c586148431c69627eb23fec))
- **agent:** Serve every timer from one thread ([`efee6e0`](https://github.com/shoaldev/coris/commit/efee6e00f5e8c0b19391e22f974834dc4062e0b7))
- **project:** Stop all a worktree setup command started (065) ([`e3cfc38`](https://github.com/shoaldev/coris/commit/e3cfc382da0d48445fb4d230076141e1c730b45f))
- **terminal:** Tell an exit after the last output (020) ([`cfa6d03`](https://github.com/shoaldev/coris/commit/cfa6d03e48b12927577df2116735b73e25000c06))

### Documentation

- Update agent guidance after a prompt audit ([`5f0458a`](https://github.com/shoaldev/coris/commit/5f0458ad959dca55dc1d55869976ac01bb8ac93d))
- Say what coris does today in the readme ([`87e0aa2`](https://github.com/shoaldev/coris/commit/87e0aa230ea9cf5abe6fbc22dac390873698fbbb))

### Tests

- **ui:** Wait for an uninstalled server to settle (053) ([`65800d6`](https://github.com/shoaldev/coris/commit/65800d6e1c315fd507ecfadf42e70afbad6b7b77))
## [0.1.0-alpha.20] - 2026-12-22

### Features

- **ui:** Codicons everywhere (063) ([`46cbc52`](https://github.com/shoaldev/coris/commit/46cbc520dff730a90a87d0b21a799ec60aa7d168))
- **agent:** Checkpoints, rewind and fork from a message (064) ([`19c9a3d`](https://github.com/shoaldev/coris/commit/19c9a3d64881ce07c163accc479b55316c7307d7))
- **ui:** Worktree setup, run commands and archive after merge (065) ([`388038c`](https://github.com/shoaldev/coris/commit/388038ce80363329bf94abcdf94e4ee91fad9b9a))
- **ui:** Several agents on one task, compare and keep (066) ([`5f9e201`](https://github.com/shoaldev/coris/commit/5f9e201ad88387e2231105bccb0f50844efcfa28))
- **agent:** Draft commit messages and pull requests (031) ([`dffb0e0`](https://github.com/shoaldev/coris/commit/dffb0e0c400f03e551044ef50f4d17d2eea5a9f9))
- **agent:** Review diff, line comments and follow the agent (030) ([`9fb2d58`](https://github.com/shoaldev/coris/commit/9fb2d585ef2f3c76a178520c765d645c552c5b81))

### Bug fixes

- **agent:** List a resumed session's ended sub-agents once (049) ([`b1baf96`](https://github.com/shoaldev/coris/commit/b1baf964c1b1d35cea32b5ad16232df3be2557d9))

### Specifications

- **spec:** Specify codicons everywhere (063) ([`90718d4`](https://github.com/shoaldev/coris/commit/90718d4379cd73c8891b784c76434af4e96dd090))
- **spec:** Specify checkpoints, worktree setup and attempts (064-066) ([`b6f1e80`](https://github.com/shoaldev/coris/commit/b6f1e8042c116da5371c54be6fdb53fb008352f8))
- **spec:** Plan checkpoints, rewind and fork (064) ([`ae7113c`](https://github.com/shoaldev/coris/commit/ae7113c337e706e822d440bf0d288758fc8a5126))
- **spec:** Plan worktree setup, run and archive (065) ([`5facb5c`](https://github.com/shoaldev/coris/commit/5facb5c7d55d32b873341270ad311c4523f78862))
- **spec:** Plan parallel attempts and compare (066) ([`aa7ad9d`](https://github.com/shoaldev/coris/commit/aa7ad9d5e3be939e7f77e1dffdc8af7f2b77888b))
- **spec:** Plan agent drafts (031) ([`6815a75`](https://github.com/shoaldev/coris/commit/6815a75c96a16610b308340c81c6e81d05070768))
- **spec:** Plan the agent review, comments and following (030) ([`ed497cb`](https://github.com/shoaldev/coris/commit/ed497cb8cbeb37b10f74189bdc121da811bc0e48))
## [0.1.0-alpha.19] - 2026-12-22

### Features

- **agent:** Suggest the next message in the composer (059) ([`a5b6272`](https://github.com/shoaldev/coris/commit/a5b62725fc165c67c6a72c99d7bdf525e2b35e38))
- **ui:** Collapse and expand all session groups (027) ([`e8e5fb2`](https://github.com/shoaldev/coris/commit/e8e5fb2ceff655c5fd196570dbeda16ba553cd32))

### Bug fixes

- **ui:** Widen the graph column to hold every lane (005) ([`0def57c`](https://github.com/shoaldev/coris/commit/0def57ce7ca7dc7f64d9d2321175568f9317ad78))
- **ui:** Show failures in toasts and let the start banner close (014) ([`0c0ddfe`](https://github.com/shoaldev/coris/commit/0c0ddfe203ed6276ec598e0a64aa444350a81e7a))
- **ui:** Open the session cli only on request, not with the tab (012) ([`05a5917`](https://github.com/shoaldev/coris/commit/05a5917b8acf352c369088681e54517c48e5aa78))

### Specifications

- **spec:** Suggest the next message in the composer (059) ([`f9114b5`](https://github.com/shoaldev/coris/commit/f9114b5b11e07227ccd05fa10b4703dd241632ef))
- **spec:** Plan the suggested next message (059) ([`f3d69b7`](https://github.com/shoaldev/coris/commit/f3d69b7677552189cb12f6320711649d5c6083d8))

### Tests

- **project:** Write tool stubs from a child process (033) ([`6069103`](https://github.com/shoaldev/coris/commit/60691030516b611bc2a0119494d4367e66902dd1))
- **ui:** Wait for the message to go out before idle (027) ([`3529e63`](https://github.com/shoaldev/coris/commit/3529e639f24592bffa0f44707763461d4cfe01e7))
## [0.1.0-alpha.18] - 2026-12-22

### Features

- **ui:** Graph branch ticks, multi-line commit, chat fixes (057) ([`5b93d84`](https://github.com/shoaldev/coris/commit/5b93d8464f7b4565e8dcbf7a0310212eb26ac818))
- **ui:** Timeline view of a file's history (034) ([`409f65b`](https://github.com/shoaldev/coris/commit/409f65bbf55b87acddfe581be6da883edc5005ff))
- **ui:** Save the workspace as its folders change (060) ([`85c993f`](https://github.com/shoaldev/coris/commit/85c993fa7e4df24cd54bc5d208b8ee456cde7435))
- **workspace:** The coris command, its channel and its link (058) ([`80dfd9d`](https://github.com/shoaldev/coris/commit/80dfd9d2f068287b3b3cae5218b150bae8ff7ee8))
- **ui:** Open folders and files with the coris command (058) ([`03f86e7`](https://github.com/shoaldev/coris/commit/03f86e7d772fa088045e6b7cdc8d4ec5461efa4a))
- **agent:** Update the built-in agents' adapters (061) ([`ac1008c`](https://github.com/shoaldev/coris/commit/ac1008cb52bea2c9077b1a393f6c5ef229e3fb5d))
- **agent:** Chat with the installed claude code (062) ([`1113bb6`](https://github.com/shoaldev/coris/commit/1113bb6c9c96a6133a38d7737ba8689081fdb80a))

### Bug fixes

- **ui:** Count folders in the recent list as they change (060) ([`94d4c46`](https://github.com/shoaldev/coris/commit/94d4c46cf743babccc2ed4d8e431668c4c7bd6e9))
- **ui:** Keep the install command in step with its link (058) ([`737f464`](https://github.com/shoaldev/coris/commit/737f464b3aa599991a1a3e566d75fc8ea307e149))
- **ui:** Keep the coris command in step with workspace autosave (058) ([`0726518`](https://github.com/shoaldev/coris/commit/072651873c91ace3883901a09ebe74a48838114f))

### Specifications

- **spec:** Specify the workbench feedback round (057) ([`f8f55c3`](https://github.com/shoaldev/coris/commit/f8f55c3701a05016f7a9bea062aa9f59dbbc14bd))
- **spec:** Specify workspace autosave (060) ([`8d0b9ab`](https://github.com/shoaldev/coris/commit/8d0b9abb75f6e9813c1cb91aa1f34c3286cbd5b6))
- **spec:** Specify the coris command (058) ([`b1e8ea9`](https://github.com/shoaldev/coris/commit/b1e8ea9ce5c32fdfd422606bccb89f6e91246efe))
- **spec:** Plan the coris command (058) ([`3f98e08`](https://github.com/shoaldev/coris/commit/3f98e08e1fcb2db0326e30af5b55b331c773629e))
- **spec:** Limit the path reset finding to debian (058) ([`c07a1bd`](https://github.com/shoaldev/coris/commit/c07a1bd7858d731a4c64ab84a3a076b43b7a23cf))
- **spec:** List the tasks of the coris command (058) ([`b7a0fe8`](https://github.com/shoaldev/coris/commit/b7a0fe81a8adf13e3fc6be25a0215cbf00784140))
- **spec:** Close five gaps in the coris command plan (058) ([`bfdf196`](https://github.com/shoaldev/coris/commit/bfdf1967f3a677bd8fcef4ecd5498f00b01d38cf))
- **spec:** Specify adapter updates (061) ([`3def9c8`](https://github.com/shoaldev/coris/commit/3def9c8bf76758a3a306cb92e6a6f59042bd4b28))

### Documentation

- Describe the coris command and what was built (058) ([`c5bcbf9`](https://github.com/shoaldev/coris/commit/c5bcbf9b30dd06d7136147ee4cab05fb4a29ff78))

### Tests

- **ui:** Trust the folder in the adapter process test (062) ([`ac1a55c`](https://github.com/shoaldev/coris/commit/ac1a55c6c8e4ae69452289ece0b4cd58623dbaee))

### Miscellaneous

- **design:** Add the app icon and screenshot for awesome-gpui ([`0d95868`](https://github.com/shoaldev/coris/commit/0d95868e870e0b13464c0e26475e9941e6a27206))
## [0.1.0-alpha.17] - 2026-12-21

### Bug fixes

- **release:** Run the install checks where they can pass (056) ([`9e0dcd8`](https://github.com/shoaldev/coris/commit/9e0dcd8acd88f2a0cc3fd95d603dcf5e7d348adb))
## [0.1.0-alpha.16] - 2026-12-21

### Features

- **release:** [**breaking**] Install with install.sh, drop appimage deb and rpm (056) ([`4156eed`](https://github.com/shoaldev/coris/commit/4156eeda5bc515a9a49b2289434728de5f172390))

### Specifications

- **spec:** Specify the install script and linux self-update (056) ([`45c12a7`](https://github.com/shoaldev/coris/commit/45c12a789d8e71d9ec43cea82552db65d503dd63))
## [0.1.0-alpha.15] - 2026-12-21

### Bug fixes

- **ui:** Show the sign-in toast when the init comes after the read (052) ([`b6ea198`](https://github.com/shoaldev/coris/commit/b6ea198639e42d4e5168fdde6d57e4d1b48b2ea6))

### Tests

- **ui:** Let the cache clock read a full hour right after a turn (027) ([`c04aa62`](https://github.com/shoaldev/coris/commit/c04aa62df4b793918ab83f445a15d376ef16df42))
## [0.1.0-alpha.14] - 2026-12-21

### Features

- **ui:** Find in folder, search filters and results tree (055) ([`6c5109d`](https://github.com/shoaldev/coris/commit/6c5109d593426b628fb4d8c53989581937afc891))

### Bug fixes

- **project:** Match whole words that start or end with punctuation (010) ([`7317310`](https://github.com/shoaldev/coris/commit/73173102af234b0527c8038398dd25af51dda135))

### Specifications

- **spec:** Specify find in folder and find in workspace (055) ([`1d9a3bc`](https://github.com/shoaldev/coris/commit/1d9a3bcfd657de4a3cb12e51291a82e28b380fb5))
- **spec:** Add view as tree and stepwise collapse to search (010) ([`b31bfd6`](https://github.com/shoaldev/coris/commit/b31bfd624ca6e3fd72f0715b462af6ee6faadca9))
## [0.1.0-alpha.13] - 2026-12-21

### Features

- **agent:** Open a chat session in its agent's cli (012) ([`a6c7069`](https://github.com/shoaldev/coris/commit/a6c706961027c390328c6a8242a2ba7435862ed8))
- **ui:** Mark the lines the agent added in the editor (012) ([`4cdc981`](https://github.com/shoaldev/coris/commit/4cdc981411a7228a5260e383a0e801822a017b83))
- **ui:** Show the git status letter on file tabs (012) ([`099d535`](https://github.com/shoaldev/coris/commit/099d5356cba901a76705bff8a53053176720e18a))
- **ui:** Pick the agent from the composer (012) ([`d66f10e`](https://github.com/shoaldev/coris/commit/d66f10e1a9e3fc412b50606e86cfd9de094f5713))
- **ui:** Name the update command of a package install (054) ([`0e04c2a`](https://github.com/shoaldev/coris/commit/0e04c2a7737408dc3fc63aeca0e56b18aa9f03c1))

### Bug fixes

- **ui:** Offer the cli again by the spec's label and steady a test (012) ([`c848afc`](https://github.com/shoaldev/coris/commit/c848afceb0e05f40f385a0a4d35ed71b53317e78))
- **ui:** Match vs code's default keys on macos and linux ([`fe20783`](https://github.com/shoaldev/coris/commit/fe2078356568274ed6c02b19ae45941ec00c462b))
- **agent:** Keep the last stderr lines when the agent exits at start ([`f663e17`](https://github.com/shoaldev/coris/commit/f663e17d19821c3321771e1623f651e0bdb82240))
- **terminal:** Send shift paging keys to full-screen programs ([`ee678bd`](https://github.com/shoaldev/coris/commit/ee678bdf8ad5d001be22e0d69443c346dd1f1541))
- **git:** List linked worktrees by name ([`c6fab1c`](https://github.com/shoaldev/coris/commit/c6fab1cef2255d021a7d02980bb949a0919b9a05))

### Specifications

- **spec:** Update and plan the main window controls (012) ([`d9a777f`](https://github.com/shoaldev/coris/commit/d9a777f6f873ced316638dfeeacea4fa6f1da956))
- **spec:** Record the main window controls as implemented (012) ([`7b0ee3e`](https://github.com/shoaldev/coris/commit/7b0ee3e9a098b2aae56ac8fe55413c8b7873488c))
- **spec:** Record the vs code default keys on macos and linux ([`881f5f4`](https://github.com/shoaldev/coris/commit/881f5f428f60c6130e75406ee6e448a0b71ff397))
- **spec:** Specify and plan the apt and dnf repository (054) ([`8865807`](https://github.com/shoaldev/coris/commit/8865807cea1d90a8b0a8d89b1dc34b4578e4d7be))

### Tests

- **ui:** Expect the linux base keymap conflict of ctrl shift v ([`995b89f`](https://github.com/shoaldev/coris/commit/995b89f7d007b15c56fa31a84fdc40fd5180e120))
- **ui:** Count the base keymap conflicts in the filters footer ([`9e91c14`](https://github.com/shoaldev/coris/commit/9e91c14b92edbcc4ade4184495605fc7058a83a9))
- **ui:** Give the lsp speed budgets room in debug builds ([`59c57df`](https://github.com/shoaldev/coris/commit/59c57df9adf8f0e7a42e2d8199b1035daafc5ac3))
- **ui:** Show the sign-in state when the mcp toast times out ([`dd8183a`](https://github.com/shoaldev/coris/commit/dd8183ae44110536bcbf2bd1efe3d110b52fd0ad))
- **ui:** Wait for the restarted server before turning it off ([`4ccc43d`](https://github.com/shoaldev/coris/commit/4ccc43d6262a644265e406f24bf11aae3b08852d))

### CI

- **release:** Publish an apt and dnf repository on github pages (054) ([`83f1819`](https://github.com/shoaldev/coris/commit/83f181952b47814c225ba201ce257e986dd0a863))
## [0.1.0-alpha.12] - 2026-12-18

### Features

- **agent:** Mcp servers in settings, trusted and passed to agents (051) ([`6a32c7b`](https://github.com/shoaldev/coris/commit/6a32c7bd891b521797cd1c5c7f7cf7569844ab03))
- **agent:** Mcp servers in a session, sign in from /mcp (052) ([`09d5e26`](https://github.com/shoaldev/coris/commit/09d5e267ae4985fcd18f5402d3fb89bba4b6cf67))
- **lsp:** Language servers per folder, switched in user settings (019) ([`4f774cb`](https://github.com/shoaldev/coris/commit/4f774cb5171f7624de89a12804361641d33263cb))
- **lsp:** Offer to install language servers for a file (053) ([`dcae9ed`](https://github.com/shoaldev/coris/commit/dcae9edbd10ed27af90ec4179a72fb0be7fdb9e3))

### Bug fixes

- **ui:** Fold what a subagent returned with its block (049) ([`bcddaee`](https://github.com/shoaldev/coris/commit/bcddaeeff41f4c030c963453a057a60f66fa9a00))
- **agent:** Reopen notice says the cache is warm when it is (040) ([`681e0c0`](https://github.com/shoaldev/coris/commit/681e0c00e9a73bcbbe1c9152c7d6f01196ee6539))
- **ui:** Pointer cursor on every clickable button ([`945fb82`](https://github.com/shoaldev/coris/commit/945fb82eb8d1b6fcd0166618904ace23500dfbfb))

### Performance

- **ui:** Turn spinners in the scene instead of redrawing (049) ([`a51a7a8`](https://github.com/shoaldev/coris/commit/a51a7a8c0422183c7df0e217cfcfc54ecaffc7ab))

### Specifications

- **spec:** Mcp servers, with their secrets in the keychain (051) ([`3940247`](https://github.com/shoaldev/coris/commit/3940247cf43a540b83e688d8aff60e738363d537))
- **spec:** Plan and tasks for mcp servers (051) ([`c6898cb`](https://github.com/shoaldev/coris/commit/c6898cb6033f5f4ccfdfcf960202f430bb625441))
- **spec:** Mcp servers in a session, sign-in from /mcp (052) ([`bf3df75`](https://github.com/shoaldev/coris/commit/bf3df7503c7069d6d5c1ae74c8a2c6f9b7e0c8d3))
- **spec:** Plan and tasks for language servers (019) ([`f336f27`](https://github.com/shoaldev/coris/commit/f336f27a58bd0679cd118653e01554240d809101))
- **spec:** Offer to install a language server for a file (053) ([`120bfcb`](https://github.com/shoaldev/coris/commit/120bfcbd299a39f799feb2e8bc4395ccbc844bef))
- **spec:** Start a folder's servers at once, install on offer (019) ([`6a9fa08`](https://github.com/shoaldev/coris/commit/6a9fa082ae50690ee498d11a76b265174e09201e))
- **spec:** Plan and tasks for the install offer (053) ([`b54349a`](https://github.com/shoaldev/coris/commit/b54349a21c2dc69c1d532bfbd24b318d9d035fa1))

### Documentation

- **agent:** Tell how to put the agent cli on the login path (027) ([`1b72db2`](https://github.com/shoaldev/coris/commit/1b72db28b819e491b720df60f7c9ca5513981e3a))
## [0.1.0-alpha.11] - 2026-12-16

### Features

- **ui:** Dialog levels, toasts and banner places (013) ([`2494b1c`](https://github.com/shoaldev/coris/commit/2494b1c4239573a2e4b6e2ce7806a5118a9b8405))

### Tests

- **ui:** Name the author in the shared git test helper ([`eeb4aca`](https://github.com/shoaldev/coris/commit/eeb4acaf399f93dec1cec993ee75d104d8ddd7fc))
## [0.1.0-alpha.10] - 2026-12-16

### Features

- **ui:** Update button in the title bar, downloaded on demand (047) ([`8ba7ec3`](https://github.com/shoaldev/coris/commit/8ba7ec3662d712a1976429e0c0a32399ec51a85d))
- **ui:** Context popover from the ring and fitted user bubbles (048) ([`6a37464`](https://github.com/shoaldev/coris/commit/6a37464d0c359bea80d2e2a5ce3c0242a74557be))
- **agent:** Subagents as child sessions, blocks and agent map (049) ([`09059ca`](https://github.com/shoaldev/coris/commit/09059caf153be8e725afcf266c52851aec0d6d88))
- **ui:** List linked worktrees in the source control panel ([`036a9da`](https://github.com/shoaldev/coris/commit/036a9da781e84585601f57a747bf77e268de2a8f))
- **ui:** Image and svg preview, markdown preview (050) ([`4721fd4`](https://github.com/shoaldev/coris/commit/4721fd4011a94549209022dd0bc4509e0be900b3))
- **ui:** Tasks view with runs, tool listing and agent handoff (033) ([`c6b685b`](https://github.com/shoaldev/coris/commit/c6b685b73c3329b1009acf4fe373ab9ce43ea7c9))
- **ui:** List linked worktrees in the tasks view (033) ([`79a6583`](https://github.com/shoaldev/coris/commit/79a6583166f6fb76c981e2f2382dfdf081692232))
- **ui:** Restore sessions as idle and show a cache clock (027) ([`101b383`](https://github.com/shoaldev/coris/commit/101b383f2cac804e9851723039c263e351574565))
- **ui:** Restore the explorer's open folders with the layout (043) ([`e5fc708`](https://github.com/shoaldev/coris/commit/e5fc708b8fbcf81389e87161f3738df557a27f90))
- **ui:** More actions menu for each repository (004) ([`fac2d6c`](https://github.com/shoaldev/coris/commit/fac2d6cfa55801612f5e4117de317a66e1f3f0df))

### Bug fixes

- **ui:** Keep a running tool's line to the command's first line ([`2d57b42`](https://github.com/shoaldev/coris/commit/2d57b4274bc332638d2a15d68941281861f598fa))
- **ui:** Draw the interactive rebase newest first (025) ([`883e09f`](https://github.com/shoaldev/coris/commit/883e09f2d44f81561141b0149e8f6f05b1c94e9a))
- **ui:** White labels on deeper accent fills ([`c5510d7`](https://github.com/shoaldev/coris/commit/c5510d738eba5a41dad2a5fa9f8aa98a2acb6295))

### Performance

- **git:** Find published commits of a rebase plan in one walk (025) ([`1f4c502`](https://github.com/shoaldev/coris/commit/1f4c502e59c8606de5eeb16b8274f77079b25095))
## [0.1.0-alpha.9] - 2026-12-16

### Features

- **release:** Ship .deb and .rpm packages for linux (046) ([`76895c8`](https://github.com/shoaldev/coris/commit/76895c85f7169669b26b19a041c90e4a9d7d2a8a))

### Bug fixes

- **workspace:** Remove the update helper's copy after each swap (045) ([`a85f730`](https://github.com/shoaldev/coris/commit/a85f730933b859987a43085120039085d53591c7))

### CI

- Skip the release cache on version bumps ([`c7798af`](https://github.com/shoaldev/coris/commit/c7798afcb320d21c35cdfab2a179e85fe99d13ee))
## [0.1.0-alpha.8] - 2026-12-16

### Tests

- **ui:** Send the quit action where the key is not bound (036) ([`2ec0391`](https://github.com/shoaldev/coris/commit/2ec0391e7129bbd302806176eeff69b6fccd6cbb))
## [0.1.0-alpha.7] - 2026-12-16

### Features

- **workspace:** Download, verify and apply updates (045) ([`302b799`](https://github.com/shoaldev/coris/commit/302b799c4c31c9a4cb3e0ec996a7304c35891b03))
- **release:** Sign releases, ship an appimage, settings controls (045) ([`84da813`](https://github.com/shoaldev/coris/commit/84da8134e6163fdf572360c9f78252ef0248ec12))

### Bug fixes

- **ui:** Give the shell the keys back when its focus is lost (008) ([`30a1326`](https://github.com/shoaldev/coris/commit/30a13266a9e37bfcedb4bf8310612f746fa1c37d))
- **ui:** Quit from the key and always confirm it (036) ([`8efb056`](https://github.com/shoaldev/coris/commit/8efb05669773adc40e2e044ef1a7efb7cb6d5dee))

### Specifications

- **spec:** Automatic updates (045) ([`fd8be9a`](https://github.com/shoaldev/coris/commit/fd8be9aaa783605f6c97043867628d6393dfd59c))

### CI

- Cache rust builds from main so tags start warm ([`6dca092`](https://github.com/shoaldev/coris/commit/6dca0928f788ecaf3119e156829ece467bbf1f51))
## [0.1.0-alpha.5] - 2026-12-16

### Tests

- **agent:** Wait for the fork delete after closing a side chat (029) ([`1798bb9`](https://github.com/shoaldev/coris/commit/1798bb99ddf16d822a6cd826bc972cf69bbdb643))
## [0.1.0-alpha.4] - 2026-12-16

### Features

- **ui:** Full-width user messages and a status line that stays (028) ([`31b5503`](https://github.com/shoaldev/coris/commit/31b550315f591cfb1075562729248197d69d8bad))

### Bug fixes

- **ui:** Pass the window tests on linux (018) ([`f398bfb`](https://github.com/shoaldev/coris/commit/f398bfb128241e1cae375769f9e83fa6d55d9184))
- **ui:** Build the visual shots with the new session usage ([`a292758`](https://github.com/shoaldev/coris/commit/a29275860874cd6ebb8f5c712cb4bc9891de2930))

### CI

- Run on pull requests and release tags only ([`e5c179d`](https://github.com/shoaldev/coris/commit/e5c179dc18ff2ab4a0f296d4f112a72a801858e3))
## [0.1.0-alpha.3] - 2026-12-15

### Features

- **ui:** Window placement and the linux desktop entry (044) ([`2ac0e97`](https://github.com/shoaldev/coris/commit/2ac0e977de896e5b824e4be1eed0d1239c7f76e1))

### Bug fixes

- **ui:** Build on linux ([`f2ae21d`](https://github.com/shoaldev/coris/commit/f2ae21debfdc22f1f84f15f9de85bb1a242d4be1))
## [0.1.0-alpha.2] - 2026-12-15

### Features

- **git:** Add the git panel and GitRepository (004) ([`db0c300`](https://github.com/shoaldev/coris/commit/db0c3003f5601fdaeadab5d84c6f71112376c35a))
- **workspace:** Add the workspace, Files tab and layered settings (001) ([`8d34354`](https://github.com/shoaldev/coris/commit/8d343540f2d6ee9e4023c5ae9d1de6b0bbee79b2))
- **editor:** Open, edit and save files in center tabs (018) ([`e4de5c1`](https://github.com/shoaldev/coris/commit/e4de5c18cc7119afd22e2c5563e4a11eeaa148e2))
- **search:** Add the workspace search and the VS Code sidebar (010) ([`6c05466`](https://github.com/shoaldev/coris/commit/6c054662b7789d4b99366388aae57ada4284383a))
- **terminal:** Show real terminals in the Terminal tab (020) ([`62f4c53`](https://github.com/shoaldev/coris/commit/62f4c53d3629a44fafe506455d8551761950a52c))
- **git:** Show the real repositories in the Changes tab (004) ([`5b5dc95`](https://github.com/shoaldev/coris/commit/5b5dc9533e10830450c1829360948d8b9a2c866f))
- **git:** Diff view, hunk staging and branch switch/create (021) ([`f1897f7`](https://github.com/shoaldev/coris/commit/f1897f78629f1a592c7978e8040534cbdc8cf0c5))
- **git:** Commit graph and commit actions (005) ([`7e80710`](https://github.com/shoaldev/coris/commit/7e80710d8fb8b9acd0f5942d157ffb9c769bf693))
- **git:** Follow the redrawn Git Graph design (005) ([`44e843f`](https://github.com/shoaldev/coris/commit/44e843fbdf2ef68a83e436bffeda34341441fe83))
- **git:** Nest the change trees as VS Code does (005) ([`b2bfd38`](https://github.com/shoaldev/coris/commit/b2bfd38cca82d56bbb5cf0561f39170ef55b5eb1))
- **git:** Tag, merge, reset, fetch and find in the Git Graph (023) ([`78d566f`](https://github.com/shoaldev/coris/commit/78d566f378e09d44451daab3048d924b62f2f674))
- **git:** Stashes and tags in the Git Graph (024) ([`6a32cc0`](https://github.com/shoaldev/coris/commit/6a32cc0832f1ccd29fe98f39a9df7274f075f9a7))
- **git:** Ask for an optional stash message (004) ([`8492284`](https://github.com/shoaldev/coris/commit/8492284cb9798455e48eb4654a1ba0cccdd9d403))
- **git:** Interactive rebase from the Git Graph (025) ([`b10fd9d`](https://github.com/shoaldev/coris/commit/b10fd9d8f9d5b37d8fe72692cad371a4da23011b))
- **agent:** Agent sessions over ACP (027) ([`24c9062`](https://github.com/shoaldev/coris/commit/24c90625707355a42838de4b3a698d7a561f12d2))
- **ui:** Mark agent hunks in the editor and match the design (027) ([`29dc333`](https://github.com/shoaldev/coris/commit/29dc3338be21cffd80b9ed279e05a6e14b2c57c2))
- **ui:** Composer model and mode menus, apply them when reopening (027) ([`400a969`](https://github.com/shoaldev/coris/commit/400a969d20ac879bd716e286b3eb145fe80480a7))
- **ui:** Session usage, history and status line in the chat (027) ([`89bda6c`](https://github.com/shoaldev/coris/commit/89bda6c684620a1f82c86fd3d6128d3394929ec2))
- **ui:** Session titles, commands menu and turn times in chat (027) ([`9a4bbcc`](https://github.com/shoaldev/coris/commit/9a4bbccbd05c0c5a7fdd49a6061f25020b0392ac))
- **ui:** Split view with a session in each pane (011) ([`063ea27`](https://github.com/shoaldev/coris/commit/063ea27d97accd3b7970e836a95e683ab3316dc0))
- **settings:** Settings screen and json settings files (007) ([`97e2032`](https://github.com/shoaldev/coris/commit/97e20328d364d64ab225477c8864280ea0256d5f))
- **ui:** Command palette with sessions, files and commands (008) ([`15a4f62`](https://github.com/shoaldev/coris/commit/15a4f621beea05d0b90871bcb26737c2b55c6060))
- **ui:** Ask the selected session for the commit message (004) ([`a00cf69`](https://github.com/shoaldev/coris/commit/a00cf699b7c70ba88d65233e23f83775e0355eb0))
- **ui:** Keymap page with keymap.json and live bindings (017) ([`e3d1a13`](https://github.com/shoaldev/coris/commit/e3d1a135bc4731c7e34e9bffc14b4d604ffa0d12))
- **ui:** General settings page with scopes and notifications (014) ([`82d9a69`](https://github.com/shoaldev/coris/commit/82d9a69b314e2fb870fffd108ef71e5aeb9cb58a))
- **ui:** Git settings page with graph, user details and remotes (026) ([`0b8cd97`](https://github.com/shoaldev/coris/commit/0b8cd97a0f752a1b4bacb31c4cfec50986560de4))
- **agent:** Permissions page and decisions from settings (015) ([`3488107`](https://github.com/shoaldev/coris/commit/3488107de76b0b45faa05d8451d1f02c02d57d9e))
- **terminal:** Read the last lines of a terminal (028) ([`e3a7f61`](https://github.com/shoaldev/coris/commit/e3a7f61383277a7c86ab29e42c47ebe0568f2faa))
- **git:** Diff the working tree against a revision (028) ([`8642347`](https://github.com/shoaldev/coris/commit/864234745e9c95b1ccc3fe7e38c2fef3813b92a5))
- **agent:** Queue, steering, fork, clear and prompt parts (028) ([`1492d4a`](https://github.com/shoaldev/coris/commit/1492d4a791a0b97e264f786ded7bd5c2e011ad9a))
- **ui:** Chat details, mentions, session menu and compaction (028) ([`4b0ccd7`](https://github.com/shoaldev/coris/commit/4b0ccd7a4b8769e3cac97b0952b3275146b26458))
- **ui:** Quick pick, command center and back/forward (008) ([`210027a`](https://github.com/shoaldev/coris/commit/210027a131100eb037c82c97a91a0b2862b676c3))
- **ui:** Status line names the running tool call (027) ([`b04c4ed`](https://github.com/shoaldev/coris/commit/b04c4edf8014f04fa7a839b3d1a70e12a6d813fc))
- **ui:** Word wrap and markdown preview in the editor (018) ([`16f8036`](https://github.com/shoaldev/coris/commit/16f803662fb8b3babeeca46991d88363f6a92eb3))
- **ui:** Up recalls sent messages into the composer (028) ([`a6d8a65`](https://github.com/shoaldev/coris/commit/a6d8a651870c8c9e08fea3ad38f007571c4fc257))
- **ui:** Fold a folder's group in the sessions sidebar (027) ([`1a6dc77`](https://github.com/shoaldev/coris/commit/1a6dc77f73875b258482e0a4c779f60db8f0bcac))
- **ui:** Right-click menu on file tabs (018) ([`3daa6d7`](https://github.com/shoaldev/coris/commit/3daa6d79c3ce6044106e6de62a236845cec8c17b))
- **ui:** Drag the sidebars' borders to resize them (003) ([`5c52b5d`](https://github.com/shoaldev/coris/commit/5c52b5dc16efe654dd92fb849972829f4c3a18c6))
- **ui:** Title bar buttons to hide and show the sidebars (003) ([`5aedea8`](https://github.com/shoaldev/coris/commit/5aedea876a96d6644717e97fd2a9378324593932))
- **ui:** Git blame and editor groups in the center column (018, 011) ([`341417a`](https://github.com/shoaldev/coris/commit/341417a5ffeb6011addbc79fa06f343606176750))
- **ui:** Pinned tabs, done sessions, draft and alerts (018, 014, 027) ([`e95f5f3`](https://github.com/shoaldev/coris/commit/e95f5f3fedf66afcca23d16c0181f10c0817dfae))
- **ui:** Running and needs-you counts in the sessions header (027) ([`bf7b1cd`](https://github.com/shoaldev/coris/commit/bf7b1cd130512c8e6d4a30a9fd2cb0cf31472279))
- **workspace:** Application menu table (035) ([`9bb8931`](https://github.com/shoaldev/coris/commit/9bb8931b79cfa585ec942030c7a17b1b057f9d41))
- **ui:** Os menu bar with availability and palette commands (035) ([`7a4db33`](https://github.com/shoaldev/coris/commit/7a4db33658fa44bd2fa5fb306b78ecacf1690342))
- **ui:** Drop the workspace chip, add tasks and timeline icons (003) ([`6ffcabe`](https://github.com/shoaldev/coris/commit/6ffcabe0054be8b9b568318c40a3d9dbcdf5c389))
- **agent:** Side chat forks, read only, close and delete (029) ([`821d5a2`](https://github.com/shoaldev/coris/commit/821d5a2cb142bd25b765b3ff612873e9292f2269))
- **ui:** Side chat panel beside the session (029) ([`badbec1`](https://github.com/shoaldev/coris/commit/badbec19ed47ce6404298ee5c53e977dc61f0e1c))
- **git:** Merge chunks, decisions and history reads (032) ([`924dd41`](https://github.com/shoaldev/coris/commit/924dd419e7daa0fee395d70f838359d96e717088))
- **ui:** Merge editor tab (032) ([`ad81cc4`](https://github.com/shoaldev/coris/commit/ad81cc45ecaab0c670092b7d70a742533936a417))
- **git:** Stage, unstage and discard a folder of the tree view (004) ([`dec218a`](https://github.com/shoaldev/coris/commit/dec218a5ca4e290d4a24204b136e563ca0f36e3a))
- **ui:** Diff tab splits by width, wraps, copies and folds lines (021) ([`d3e4e16`](https://github.com/shoaldev/coris/commit/d3e4e16a2c5a98b4c92241b712c8c3fc78cc7924))
- **git:** Clone a repository through the git cli (009) ([`54eeec9`](https://github.com/shoaldev/coris/commit/54eeec93408fcb999aa096c1e5d11405c30f6bd0))
- **agent:** Install guides for the built-in agents (009) ([`72c6235`](https://github.com/shoaldev/coris/commit/72c6235ca11c85c4020f76600745875dd35b4e6f))
- **ui:** Welcome screen with recents, agents and clone (009) ([`aa0f943`](https://github.com/shoaldev/coris/commit/aa0f943aeaff3edf4945be7826934b00011533a5))
- **settings:** Start on the welcome screen by default (009) ([`6b5e0aa`](https://github.com/shoaldev/coris/commit/6b5e0aa4cbec2aec085470e075d5c65d6240a907))
- **ui:** Several windows, each with its own workspace (036) ([`9edd580`](https://github.com/shoaldev/coris/commit/9edd5802f62cd26a53d0802a0bd62d3be596a662))
- **ui:** Workspace polish from user feedback (037) ([`be01063`](https://github.com/shoaldev/coris/commit/be01063a9b2d23e54958b915b61790f020a8d4c7))
- **ui:** Branch menu and drop commit in the git graph (038) ([`5f2ea5b`](https://github.com/shoaldev/coris/commit/5f2ea5bac6150f0855d4a2e9231c0bed1ff8183f))
- **git:** Sync and publish branch on the commit button (039) ([`dcd5e62`](https://github.com/shoaldev/coris/commit/dcd5e62d21024e7da923dfeadb20ad456e521309))
- **agent:** Questions, remote turns and context details (040) ([`1df467f`](https://github.com/shoaldev/coris/commit/1df467f3a989f7fa7971b670dc9b2fb6ff0edaca))
- **ui:** Diff toolbar and more actions menu as vs code (041) ([`28a69a9`](https://github.com/shoaldev/coris/commit/28a69a9c4cc6f3a47ea9f28d4315d800ed18a27d))
- **git:** Loading for git calls and remote calls (042) ([`c792110`](https://github.com/shoaldev/coris/commit/c792110aa92c51e753ee2d8291cdafa382f44c1b))
- **ui:** Workbench feedback: draft, explorer, linux menus (043) ([`e74261c`](https://github.com/shoaldev/coris/commit/e74261c5b30f780aff7042c086a733c9a9f5a3b3))

### Bug fixes

- **git:** Place graph toolbar lists under their chip (005) ([`a436b83`](https://github.com/shoaldev/coris/commit/a436b8348393bf332a274baf55e1e51073f30203))
- **git:** Keep the wheel over the commit files off the table (005) ([`20ee05f`](https://github.com/shoaldev/coris/commit/20ee05f8a9409d14cb30f522b68e8cefe12e0388))
- **git:** Scrollbars for the commit table and its files (005) ([`055a731`](https://github.com/shoaldev/coris/commit/055a7319c0f5ff80ab79c32d46bdaa061d24549a))
- **git:** Drop the commit id line from the Git Graph commit menu (005) ([`afbc994`](https://github.com/shoaldev/coris/commit/afbc994e157ec48a417ac4414ba00d1d1d4786ab))
- **toml:** Disable debug information for development profile ([`646f458`](https://github.com/shoaldev/coris/commit/646f458465f8f8c942fd9107777f3eb50765ef35))
- **git:** Sync rebases when the git config asks for it (004) ([`dca0b4a`](https://github.com/shoaldev/coris/commit/dca0b4aded48966fb5bd4b0c6b4b9c68b4e57ea1))
- **ui:** Quote replies, paste files, keep /clear, pin reply time (028) ([`ffb6696`](https://github.com/shoaldev/coris/commit/ffb6696fdb9147e3ee18b87c2e9850c9fbc42109))
- **ui:** Open file and sync spinner in changes, diff gutter (004) ([`d21de6e`](https://github.com/shoaldev/coris/commit/d21de6e180ee52dadfe2406829ea9369b821575e))
- **ui:** Chat send, copy and collapse feedback (028) ([`d32b19c`](https://github.com/shoaldev/coris/commit/d32b19c304324ab4b990af3da18d660815d20d05))
- **ui:** Show remove crosses, open selection menu on release (028) ([`c2b5325`](https://github.com/shoaldev/coris/commit/c2b5325add04d30ca234a7045ff5c49238e3f55b))
- **ui:** Split diff halves span the view (021) ([`f41c66b`](https://github.com/shoaldev/coris/commit/f41c66bc03a2013460f712e3a9793b5a6c4b2b9f))
- **ui:** History lists an agent that starts while open (027) ([`643fafe`](https://github.com/shoaldev/coris/commit/643fafe37cf5f0bf0e8181ad752c15734657a13e))
- **ui:** Status line shows a verb that changes per tool call (027) ([`5acda36`](https://github.com/shoaldev/coris/commit/5acda36ca144e7cfb73fed18a905debb7c072b40))
- **ui:** Status line draws from the full spinner verb list (027) ([`ab3b3a7`](https://github.com/shoaldev/coris/commit/ab3b3a7c1502ac4db812571ff2553bdf518221ac))
- **ui:** Window tests no longer post system notifications (014) ([`4496f10`](https://github.com/shoaldev/coris/commit/4496f102eced9286ac1e5e95f7c6618295ea0167))
- **ui:** Typing moves the quick pick highlight to the best match (008) ([`cdba060`](https://github.com/shoaldev/coris/commit/cdba060c3a322e5d498fe2dc00f461b857123e90))
- **ui:** A slash in the new session draft lists the agent's skills (027) ([`c9be47c`](https://github.com/shoaldev/coris/commit/c9be47cc46ef28edd915ed71716434d7b5ad64b3))
- **ui:** Restore sessions and confirm when opening a workspace (027) ([`5b9951e`](https://github.com/shoaldev/coris/commit/5b9951ee607eb16c87398b9a25c61656be0a2552))
- **ui:** Merge editor scrolling, codicons and cmd-w closing (032) ([`0ca8e71`](https://github.com/shoaldev/coris/commit/0ca8e715526b08610c5a75f9b42861f694f16791))

### Refactoring

- **ui:** Drop agent commit attribution from the graph (005) ([`c5b482d`](https://github.com/shoaldev/coris/commit/c5b482d2adb5a4753710d6932c41ccb6ad1ad3a8))

### Specifications

- **spec:** Specify the git panel (004) ([`7ab0ca0`](https://github.com/shoaldev/coris/commit/7ab0ca0ac157690507a3433db88ea788e920d923))
- **spec:** Specify the git graph, diff and merge views (005) ([`5481b44`](https://github.com/shoaldev/coris/commit/5481b4490565b0f29dfa981d815a9399708b1320))
- **spec:** Specify the new session dialog (006) ([`d823a5c`](https://github.com/shoaldev/coris/commit/d823a5ca16c7a0f4e75bed863657f89686a83757))
- **spec:** Specify the settings screen (007) ([`55ad8c2`](https://github.com/shoaldev/coris/commit/55ad8c209a33d720a2f77b10dfca42df7c6a91b1))
- **spec:** Specify the command palette (008) ([`fe3ffed`](https://github.com/shoaldev/coris/commit/fe3ffed59820c917d58229bbd092fc2fcb056505))
- **spec:** Specify the welcome screen (009) ([`7f75ca9`](https://github.com/shoaldev/coris/commit/7f75ca95113a24561ee846b361017a334c7e63c5))
- **spec:** Specify workspace search (010) ([`039635e`](https://github.com/shoaldev/coris/commit/039635eda992ed6f7a4eb24c43006725c281fbef))
- **spec:** Specify the split view (011) ([`bb07766`](https://github.com/shoaldev/coris/commit/bb0776658955a7c23d977679a684e73290d7eb33))
- **spec:** Specify the remaining main window controls (012) ([`ca65621`](https://github.com/shoaldev/coris/commit/ca65621329b969258f9f9b10a2974368b008dec6))
- **spec:** Update 005-git-graph for design c6021cd ([`4a00a84`](https://github.com/shoaldev/coris/commit/4a00a8406ce1cbe80cd5f7759cf93c4ba864fc2b))
- **spec:** Update 006-new-session for design c6021cd ([`a907930`](https://github.com/shoaldev/coris/commit/a907930f2b663e0e9ff4a83e1d963b395780bed2))
- **spec:** Update 007-settings for design c6021cd ([`65a4b77`](https://github.com/shoaldev/coris/commit/65a4b77e0e706186a6a317aa490ee4b326029f9d))
- **spec:** Update 008-command-palette for design c6021cd ([`92f3206`](https://github.com/shoaldev/coris/commit/92f3206bd293dd7e098ab549fc2f07614393aeb7))
- **spec:** Update 009-welcome for design c6021cd ([`ddaa99f`](https://github.com/shoaldev/coris/commit/ddaa99fc4174f312863d96f5204ccfc13624acab))
- **spec:** Update 010-search for design c6021cd ([`b545272`](https://github.com/shoaldev/coris/commit/b545272935b23b5f294a27e21ec5b9be9ce4ad6e))
- **spec:** Update 011-split-view for design c6021cd ([`0dd5e0e`](https://github.com/shoaldev/coris/commit/0dd5e0e46a423f821ade7f1c734b7c4feb2f2835))
- **spec:** Update 012-main-window-controls for design c6021cd ([`d876e6e`](https://github.com/shoaldev/coris/commit/d876e6eec6cd4063a3311dae4cbba5e5ed719269))
- **spec:** Specify alert dialogs, toast and banner (013) ([`5346a9b`](https://github.com/shoaldev/coris/commit/5346a9b804dc9b830d7cf5221c05754f31ceb14e))
- **spec:** Specify the General settings page (014) ([`32df610`](https://github.com/shoaldev/coris/commit/32df61073a567c87b26f1b322bc8a624c3b84992))
- **spec:** Specify the Permissions settings page (015) ([`d8c7b1b`](https://github.com/shoaldev/coris/commit/d8c7b1b97e490392a7ca91422f1fd487f48643d2))
- **spec:** Specify the Appearance settings page (016) ([`7e45f89`](https://github.com/shoaldev/coris/commit/7e45f89210c26ba06fbd44597ffd9366367c998f))
- **spec:** Specify the Keymap settings page (017) ([`e82d6c5`](https://github.com/shoaldev/coris/commit/e82d6c5bc0ed2ab9704928230ca3f6bf478795ee))
- **spec:** Plan the git panel (004) ([`46d3664`](https://github.com/shoaldev/coris/commit/46d36643c410b0e1eac35edbea5305ec3270af66))
- **spec:** Specify the language servers (019) ([`256652f`](https://github.com/shoaldev/coris/commit/256652f6397dadf66389b5727074d84926704a8e))
- **spec:** Specify the diff view, hunk staging and branches (021) ([`480edac`](https://github.com/shoaldev/coris/commit/480edacf9d32168b3ee31c523062a1a5d710433c))
- **spec:** Plan the diff view, hunk staging and branches (021) ([`ba97f5a`](https://github.com/shoaldev/coris/commit/ba97f5a397731224f7a60b2dd6a4c4072f45a644))
- **spec:** List the tasks of the diff view and branches (021) ([`bc955a2`](https://github.com/shoaldev/coris/commit/bc955a236483a4d9e721d48ac6c9e88a724dbd67))
- **spec:** Narrow 005 to the graph and the action bar ([`9392be8`](https://github.com/shoaldev/coris/commit/9392be837e4d1dacb982069cd4542af56883d18f))
- **spec:** Plan the git graph and commit actions (005) ([`76f389b`](https://github.com/shoaldev/coris/commit/76f389beb048481544fc9ee25ce6f1db74e74806))
- **spec:** List the tasks of the git graph (005) ([`2b37ae8`](https://github.com/shoaldev/coris/commit/2b37ae8d00e4edfba7421a83c8ae03cafc0f35c2))
- **spec:** Split the rest of the Git Graph design into specs 023 to 026 ([`196c655`](https://github.com/shoaldev/coris/commit/196c655e12dc0dd6088595e85f479fee2b184669))
- **spec:** Plan and tasks for the Git Graph operations (023) ([`bdc02a1`](https://github.com/shoaldev/coris/commit/bdc02a1d029ec1cb7ed232a206f5f79f661fd90e))
- **spec:** Plan and tasks for stashes and tags in the Git Graph (024) ([`2f91034`](https://github.com/shoaldev/coris/commit/2f910341533a1f5d64d4a57fa03aa46d6623513b))
- **spec:** Plan and tasks for interactive rebase (025) ([`8667c95`](https://github.com/shoaldev/coris/commit/8667c95fa88128819a8d9fcfc81927b02948d94e))
- **spec:** Sync pulls with rebase when git config asks for it (004) ([`f26d3cd`](https://github.com/shoaldev/coris/commit/f26d3cd4cca505787ce6b807c0720b9c974c9997))
- **spec:** Specify agent sessions over ACP (027) ([`16970a6`](https://github.com/shoaldev/coris/commit/16970a6d3adc83b767cc5db75e28efabbbeea3fc))
- **spec:** Plan and tasks for agent sessions over ACP (027) ([`0f00039`](https://github.com/shoaldev/coris/commit/0f0003959d1821b2521a14bc95d134ea64704073))
- **spec:** Resolve analysis findings for agent sessions (027) ([`0b7941e`](https://github.com/shoaldev/coris/commit/0b7941e27b85fb8c5f9763a01304a316ee0bd703))
- **spec:** Clarify, plan and task the split view (011) ([`80eab69`](https://github.com/shoaldev/coris/commit/80eab69800546bd4c1bd5b446285827aa416bc75))
- **spec:** Clarify, plan and task the settings screen (007) ([`c0848f2`](https://github.com/shoaldev/coris/commit/c0848f2b8f8e25b28964972e790742e514fd1739))
- **spec:** Clarify, plan and task the command palette (008) ([`e058f44`](https://github.com/shoaldev/coris/commit/e058f447d9c991c8ef1178f0a2f08b92cf19ca33))
- **spec:** Mark built specs implemented and 006 superseded by 027 ([`9929b85`](https://github.com/shoaldev/coris/commit/9929b851ba055d3b234e9437caa1854a87b5de55))
- **spec:** Clarify, plan and task the keymap page (017) ([`944ba54`](https://github.com/shoaldev/coris/commit/944ba54f493780c00a041f42ca95d147eaecb370))
- **spec:** Clarify, plan and task the general settings page (014) ([`deb04e1`](https://github.com/shoaldev/coris/commit/deb04e1649652e2aea6644a3fcd17b6a6488c648))
- **spec:** Plan and tasks for the git settings page (026) ([`570606e`](https://github.com/shoaldev/coris/commit/570606ed9aa33631d2924e6667d6254ba177c628))
- **spec:** Clarify, plan and task the permissions page (015) ([`8cde3b2`](https://github.com/shoaldev/coris/commit/8cde3b2a723c44320022e74a34c6bec3645b8913))
- **spec:** Sync specs with design b0b3d17, add specs 029 to 035 ([`df23039`](https://github.com/shoaldev/coris/commit/df23039a03e6434bda118b356f1d659fcd788445))
- **spec:** Implement chat details and record deviations (028) ([`0d8b6fb`](https://github.com/shoaldev/coris/commit/0d8b6fbda22102903de6f65530ffd422b05e1a75))
- **spec:** Plan, tasks and status for the quick pick (008) ([`a5f841c`](https://github.com/shoaldev/coris/commit/a5f841c30a8459700a5f9e176fddae0a932e82e9))
- **spec:** Sync specs to design dae88b2 (035) ([`24e4010`](https://github.com/shoaldev/coris/commit/24e4010f1e96d807e6e2c19c3676363d4f50263a))
- **spec:** Mark 015 and 026 implemented (015, 026) ([`6bd7b61`](https://github.com/shoaldev/coris/commit/6bd7b61cb79523361550947ed7cb5eecf4ad7846))
- **spec:** Clarify, plan and task the merge editor (032) ([`e94b05c`](https://github.com/shoaldev/coris/commit/e94b05c642c74b8bf3ed08e51282fe6b03cfd2a3))

### Documentation

- Name branches by commit type ([`5115313`](https://github.com/shoaldev/coris/commit/51153135cd13d89f8a11bd3fd62add40ff5cad8d))
- Add CLAUDE.md agent guidance ([`9de5702`](https://github.com/shoaldev/coris/commit/9de5702b3deeba8ebf7e4094ab0e05d1637a45c9))
- Install steps for unsigned builds ([`f547d3e`](https://github.com/shoaldev/coris/commit/f547d3efbab2185f4267da6f6762da15b161282e))
- Centre the readme title, add badges and install notes ([`c9d732a`](https://github.com/shoaldev/coris/commit/c9d732a1bf26272c0ec221a7cb7e340be1d37289))

### Build

- **release:** Sign the macOS app ad hoc ([`5fc63c0`](https://github.com/shoaldev/coris/commit/5fc63c0950d304f31e3627f95bf8a9d70b03e304))

### Miscellaneous

- Update README (#1) ([`b65a6d9`](https://github.com/shoaldev/coris/commit/b65a6d95c84f53262d83ee24467c6d8e5a1bf1ca))
## [0.1.0-alpha.1] - 2026-12-12

### Features

- **ui:** Build the main window shell from the design ([`8b2facf`](https://github.com/shoaldev/coris/commit/8b2facf1106d9c170ca2441fbc796e11d8d9dc4e))

### Refactoring

- Rename ADE to Coris ([`bef30af`](https://github.com/shoaldev/coris/commit/bef30af3b0673a450d1270fe445e53735afad62b))
- **ui:** Move shell sizes into theme tokens and plan spec 003 ([`55dce07`](https://github.com/shoaldev/coris/commit/55dce0723313bc8477b589e706f0d5ae1d9ee5b1))

### Documentation

- Add commit, branch and release conventions ([`e57b1bc`](https://github.com/shoaldev/coris/commit/e57b1bcf2588f2f7801437356c38a4ec91c512d2))

### CI

- Check commit messages on pull requests ([`9a856c3`](https://github.com/shoaldev/coris/commit/9a856c3c4359038e27e2bd415754e89a039de1d6))
- Build and publish releases on version tags ([`5460fff`](https://github.com/shoaldev/coris/commit/5460fff2128da7dd4d438aca5993e6dccc6ac32d))

### Miscellaneous

- Scaffold the ADE workspace ([`c1345f4`](https://github.com/shoaldev/coris/commit/c1345f40da13548083ec97660279a23ce49e1f2c))

