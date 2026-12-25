# Changelog

All notable changes to Coris are listed here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/) and the project uses
[Semantic Versioning](https://semver.org/). Entries are generated from commit
messages by [git-cliff](https://git-cliff.org); see CONTRIBUTING.md.

## [0.1.0-alpha.27] - 2026-12-25

### Features

- **ui:** Open a terminal from a workspace folder's menu (037) ([`2fe4f86`](https://github.com/shoaldev/coris/commit/2fe4f86a5969f0044646d7f8d387f71250c89114))
- **ui:** Name the folder on terminal tabs and move them (020) ([`ad2c6d5`](https://github.com/shoaldev/coris/commit/ad2c6d5cd1381d8ce7fcf71d456f56b744ab185a))
- **ui:** Send search results to the agent or keep them in a tab (080) ([`bf18693`](https://github.com/shoaldev/coris/commit/bf18693fe55576f1326eb44637276db1997c6520))
- **settings:** Fonts, sizes and layout in appearance (016) ([`85cf71a`](https://github.com/shoaldev/coris/commit/85cf71a28bcbab45031a8984ef36893363c11800))
- **ui:** Draw with the chosen fonts and sizes (016) ([`2270fbf`](https://github.com/shoaldev/coris/commit/2270fbfea94a8d47eacccc8e0dcd62f3635b1749))
- **ui:** Make room for larger text and compact rows (016) ([`c5c8e2c`](https://github.com/shoaldev/coris/commit/c5c8e2c219cfca7026365b9738d8dfce20e1a6a3))
- **ui:** Choose fonts, density and layout in settings (016) ([`bc5db6d`](https://github.com/shoaldev/coris/commit/bc5db6d7549ef74f02f9f218096c0040ca1226c0))
- **ui:** Apply chat width and reduced motion (016) ([`3174434`](https://github.com/shoaldev/coris/commit/31744346eb2a297475e418eee4e15f5323ed4c3e))
- **agent:** Drop vietnamese accents from worktree branches (027) ([`128c938`](https://github.com/shoaldev/coris/commit/128c9388831807882c73dff9f0afb67a69f5ed57))
- **project:** Share a row between single-child folders (001) ([`9b6f0c5`](https://github.com/shoaldev/coris/commit/9b6f0c5973dc441f2e4184a24610a71eea9f36b6))

### Refactoring

- **ui:** Ask the theme for every text size (016) ([`9e12f1f`](https://github.com/shoaldev/coris/commit/9e12f1f910895e1b5b0105e2c2edbde4b30059b1))

### Specifications

- **spec:** Fonts and layout of the appearance page (016) ([`707c1b2`](https://github.com/shoaldev/coris/commit/707c1b2b63f865ef6585b325588467e749aa4e52))
- **spec:** Plan and tasks for search results out (080) ([`c255e49`](https://github.com/shoaldev/coris/commit/c255e49721c5f2e4670630ecbbd8943d9aa4e834))
- **spec:** Plan and tasks for fonts and layout (016) ([`4dbea4a`](https://github.com/shoaldev/coris/commit/4dbea4ae3aa43d1b5a933e259367570eedb0b44e))

### Documentation

- Record how fonts and layout were built (016) ([`314532e`](https://github.com/shoaldev/coris/commit/314532ee875c8c696f1c84cf477995e6b87a86b8))
- Move built features out of planned ([`38e1af3`](https://github.com/shoaldev/coris/commit/38e1af3f21597217edd959ebd5a7d3632489a669))

### Tests

- **ui:** Make two window tests independent of machine speed (083) ([`27ee9a8`](https://github.com/shoaldev/coris/commit/27ee9a81f18902d68f4d51d4f25b4b4f6c64c70d))

### CI

- Warm the release cache once a release is out ([`9f00e0c`](https://github.com/shoaldev/coris/commit/9f00e0cf48113d7a369dfae914122d1483694fba))
## [0.1.0-alpha.26] - 2026-12-24

### Features

- **ui:** Draw mermaid diagrams in markdown (079) ([`eb605c5`](https://github.com/shoaldev/coris/commit/eb605c5f2f443f5198abf7de8b641295a1e59d80))
- **lsp:** [**breaking**] Turn language servers on each time a folder opens (019) ([`ddf91aa`](https://github.com/shoaldev/coris/commit/ddf91aa8ac861ae0c6499714d9dcc9479c9442b0))
- **ui:** List started folders first, collapsed, in the lsp panel (083) ([`8de80e9`](https://github.com/shoaldev/coris/commit/8de80e90a0f3713f2db1c5cff6ea2dec2beb0c48))

### Specifications

- **spec:** Plan and tasks for markdown diagrams (079) ([`77a8c64`](https://github.com/shoaldev/coris/commit/77a8c646fd4d0d974b21eb3197769f7f602fcbac))

### CI

- **release:** Publish only once ci has passed ([`041d7c9`](https://github.com/shoaldev/coris/commit/041d7c970f2ff3b632674fd44ed7fbf589e6fc95))
- Cope with the shortage of macos runners ([`436cafd`](https://github.com/shoaldev/coris/commit/436cafdb62228d890b46a6e8c4bc2784cc28c8ae))
## [0.1.0-alpha.25] - 2026-12-24

### Features

- **ui:** Problems from tasks and tasks of tasks.json (076) ([`4164316`](https://github.com/shoaldev/coris/commit/416431613be10b091db44891ff7559585480a0af))
- **ui:** Group, filter and resize the problems panel (019) ([`efd5cf3`](https://github.com/shoaldev/coris/commit/efd5cf3ef6f70bfca998f3f2ffe7717baea9af2a))
- **ui:** Dim ignored files instead of hiding them (001) ([`1d40681`](https://github.com/shoaldev/coris/commit/1d4068190f10770bc431df049227ef9ba1922d45))
- **ui:** Open files dropped on a tab bar (011) ([`da0ea8c`](https://github.com/shoaldev/coris/commit/da0ea8cdec9e5add339bc93e509afac4816081f0))
- **ui:** Run tests from the editor and a tests view (077) ([`60044f6`](https://github.com/shoaldev/coris/commit/60044f6b5b2e5a97ab544a06dee7d5680f31fa1e))
- **ui:** Peek, callers and asking the agent for a fix (078) ([`8100aed`](https://github.com/shoaldev/coris/commit/8100aedd2906618bdd5192a28f206904e81db9ba))

### Bug fixes

- **release:** Let install.sh run in a coris terminal (056) ([`987acfe`](https://github.com/shoaldev/coris/commit/987acfe8f0b7837e70eb589897e932ed4a1eb2bd))
- **workspace:** Keep the linux launcher icon after an update (056) ([`2dd1ef4`](https://github.com/shoaldev/coris/commit/2dd1ef4648571a10eb3d0dd3c918b55a1330ed91))

### Specifications

- **spec:** Plan and tasks for task problems (076) ([`28e4d0b`](https://github.com/shoaldev/coris/commit/28e4d0bcc159e04a39cb207f64a4dce45e636165))
- **spec:** Plan and tasks for the test explorer (077) ([`7b26736`](https://github.com/shoaldev/coris/commit/7b26736fe9f34c6ebcf27a24d861ff7eac1ed4c3))
- **spec:** Plan and tasks for peek and callers (078) ([`8cc67cd`](https://github.com/shoaldev/coris/commit/8cc67cdfb0c3ffa8cebc963bb5d7126c39cf16cc))

### Tests

- **ui:** Close the branch menu by its own entry (038) ([`1e15f9b`](https://github.com/shoaldev/coris/commit/1e15f9b0d60f647d41816e13890180a8b2b5a7e4))
## [0.1.0-alpha.24] - 2026-12-24

### Features

- **agent:** Tag remote control in the composer (040) ([`90537b2`](https://github.com/shoaldev/coris/commit/90537b2277c930b5eb2c86cdd7c940ee7a5926fd))
- **ui:** Replace in files with preview and undo (072) ([`8ba3909`](https://github.com/shoaldev/coris/commit/8ba39098b51f9d0a1cce8391a06a4d31c005f6bf))
- **ui:** Mark changed lines beside the line numbers (068) ([`7cb75be`](https://github.com/shoaldev/coris/commit/7cb75be2ba25dd82cd96632c979c5df668f19535))
- **ui:** Quick fixes, rename, format and completion edits (075) ([`308ce04`](https://github.com/shoaldev/coris/commit/308ce04540a35950478026faff2f92fe60708410))

### Bug fixes

- **ui:** No progress bar when git status is read on focus (042) ([`130f967`](https://github.com/shoaldev/coris/commit/130f967958396b6ad4bfdbc87a816bc7bf8471ed))
- **agent:** Count a subagent's steps and render its answer (049) ([`6984e07`](https://github.com/shoaldev/coris/commit/6984e072288810724c194c756bc434ba48a54044))

### Specifications

- **spec:** Plan and tasks for replace in files (072) ([`f70f0bf`](https://github.com/shoaldev/coris/commit/f70f0bfdde97cd85547535e18e409015193a09d8))
- **spec:** Plan and tasks for lsp code edits (075) ([`4e38fe7`](https://github.com/shoaldev/coris/commit/4e38fe78809420d0ee7567a114874cd8d128178d))

### Documentation

- **design:** Point at shoal-design, the design of every app ([`afd83fa`](https://github.com/shoaldev/coris/commit/afd83fad294e27966b5d4cc90463897df196a9cd))

### Miscellaneous

- Follow the organization's new name, shoaldev ([`418188d`](https://github.com/shoaldev/coris/commit/418188d5ebd4409c440295769bc591c1a9bd512e))
- Rename the app id to dev.shoal.Coris ([`7439ed4`](https://github.com/shoaldev/coris/commit/7439ed44605b028dc08722892a54e6b7a1680a29))
## [0.1.0-alpha.23] - 2026-12-23

### Features

- **ui:** Terminal links, find, split and menu commands (071) ([`fd967e7`](https://github.com/shoaldev/coris/commit/fd967e7bb41e8cbac4b75a0639a52b0daee642be))
- **ui:** Read, comment on and approve the agent's plan (069) ([`9bee8b3`](https://github.com/shoaldev/coris/commit/9bee8b3b5d8e94ce51e6545047fe073d94e1d397))
- **ui:** Remote delete, pull, archive in the graph branch menu (038) ([`b1479f4`](https://github.com/shoaldev/coris/commit/b1479f4473ce1c06b335115c4c124ee555a0e518))
- **ui:** Search and fold the folders of the LSP menu (019) ([`4cb92d3`](https://github.com/shoaldev/coris/commit/4cb92d3da388d1b5cb440191b960300106fa2982))
- **ui:** Find and replace in a file as in VS Code (010) ([`4710c3c`](https://github.com/shoaldev/coris/commit/4710c3c2785b8ce0cf5d846e17fffb0364b48e44))
- **ui:** Code colours of One Dark Pro Mix as in VS Code (018) ([`4593b08`](https://github.com/shoaldev/coris/commit/4593b080c4d6611e9d875ea1223a34f94948e28d))
- **ui:** Open search results in a preview tab as in VS Code (010) ([`6c216f3`](https://github.com/shoaldev/coris/commit/6c216f3c0c1e08966ba17e0897f3b7f3e4579d78))
- **ui:** Colour themes and the Appearance page (016) ([`26d1140`](https://github.com/shoaldev/coris/commit/26d1140090401e79b9dca9aa1e8b172ce829727e))
- **ui:** Language servers panel and top list scrollbars (083) ([`3f11901`](https://github.com/shoaldev/coris/commit/3f1190155381191ff3d85466ca66a52ec7ef6e65))
- **ui:** List references in a tab of their own (019) ([`f64492f`](https://github.com/shoaldev/coris/commit/f64492f1750ae47ed0cf2602e082555c6ea48fae))
- **ui:** Editor context menu with vs code names (084) ([`43be100`](https://github.com/shoaldev/coris/commit/43be10097cddb46210607a41ab1e5fe11e275827))
- **agent:** See, read and stop background tasks (073) ([`3bf660b`](https://github.com/shoaldev/coris/commit/3bf660bf2d72406a09fe8ca94fe1dd19fed7ad31))
- **ui:** Check for updates from the menu without settings (045) ([`84eab2c`](https://github.com/shoaldev/coris/commit/84eab2c30b3794b8a9d89e245ab21093c1133502))
- **workspace:** Follow the renamed release list (045) ([`d2e25ae`](https://github.com/shoaldev/coris/commit/d2e25ae87704422720552514c1bf9bb9802f43ba))

### Bug fixes

- **ui:** Resize the diff list when its data changes ([`cda9bb3`](https://github.com/shoaldev/coris/commit/cda9bb3f4203d2af1b7e0836b9916b0886a9fdf7))
- **agent:** Keep the last log lines of a stopped mcp probe (051) ([`45197d7`](https://github.com/shoaldev/coris/commit/45197d7b0dcd5dfe4766b83d35fdd548c130d602))

### Specifications

- **spec:** Plan and tasks for terminal links, find and split (071) ([`5ca5b55`](https://github.com/shoaldev/coris/commit/5ca5b551e63b3d587c1bba134ed67502a95e9166))
- **spec:** Plan and tasks for plan review (069) ([`718c29b`](https://github.com/shoaldev/coris/commit/718c29b3aa20a9ebf704d1d321ce27c3d0cca051))
- **spec:** Editor context menu with vs code names (084) ([`7b771a7`](https://github.com/shoaldev/coris/commit/7b771a7aca24292c51ad9e9fb80cb1d636e1533f))
- **spec:** Plan and tasks for background tasks (073) ([`216f14e`](https://github.com/shoaldev/coris/commit/216f14e0b16d49c6a00e04f094c3de80cf920e8a))

### Tests

- **ui:** Wait for terminal output on dash and slow machines (071) ([`c90cc10`](https://github.com/shoaldev/coris/commit/c90cc10517070c32c160835510d29410ffba5077))
## [0.1.0-alpha.22] - 2026-12-23

### Features

- **ui:** Cut whole lines and wrap selections in quotes (018) ([`cc12830`](https://github.com/shoaldev/coris/commit/cc12830ce22a0a240d4c108d42f99a7ce56cfc78))
- **ui:** Editor commands of the menus (068) ([`f35f3a3`](https://github.com/shoaldev/coris/commit/f35f3a31e78a09836332e7b6f4b046fca27f953e))

### Bug fixes

- **ui:** Give history titles room with icon actions (028) ([`9b47111`](https://github.com/shoaldev/coris/commit/9b471116ee5cb7e662ce77120f1564c722147c1f))
- **ui:** Crop tall pasted images to their thumbnail (043) ([`889e294`](https://github.com/shoaldev/coris/commit/889e294933cd4e05ad27e5d2a99e0e93094b3c77))
- **ui:** Keep worktree mark and tally in session rows (027) ([`a74039d`](https://github.com/shoaldev/coris/commit/a74039d3580d2989d3588ace30c279b789620fcf))

### Performance

- **agent:** Save only what changed, in the background (070) ([`ed45266`](https://github.com/shoaldev/coris/commit/ed45266019b04a480623850355d698bb2a4a6e34))

### Specifications

- **spec:** Specify the editor commands of the menus (068) ([`c4e7841`](https://github.com/shoaldev/coris/commit/c4e7841591b1bafc3f83d2a941b50828fb4bde48))
- **spec:** Review the agent's plan before it starts (069) ([`8358642`](https://github.com/shoaldev/coris/commit/8358642c8e9acd057036f30f6637c2b557f15ce2))
- **spec:** Save sessions without blocking the interface (070) ([`17c9337`](https://github.com/shoaldev/coris/commit/17c933760f9d4dfe65e88ee536b78ad658272772))
- **spec:** Specify terminal links, find and split (071) ([`c3cba59`](https://github.com/shoaldev/coris/commit/c3cba59ab96e41d5c906acbf168441ef7504b99a))
- **spec:** Specify replace in files (072) ([`6a1d5cb`](https://github.com/shoaldev/coris/commit/6a1d5cbccb4b84ffc1fa1001c637f1dc76ed36cb))
- **spec:** Show and stop the agent's background tasks (073) ([`7de8913`](https://github.com/shoaldev/coris/commit/7de89134760f445351ed2ac6467538a5dd82d5f5))
- **spec:** Follow a session's pull request on github (074) ([`95267a2`](https://github.com/shoaldev/coris/commit/95267a2c3032951eabdd02a2de297d3f7a7ae68a))
- **spec:** Specify quick fixes, rename and format (075) ([`994f9e1`](https://github.com/shoaldev/coris/commit/994f9e177323dd4d56a5e69d272c220a5c74847e))
- **spec:** Point quick fixes and rename at their design (075) ([`8623d7e`](https://github.com/shoaldev/coris/commit/8623d7e5e861bba5b8e036d9de4271a2d9da1e79))
- **spec:** Share one undo command for changes in files (072) ([`4f97610`](https://github.com/shoaldev/coris/commit/4f976106ff79cc437118a1a15860b7705e26f005))
- **spec:** Specify task problems and tasks.json (076) ([`4f796bf`](https://github.com/shoaldev/coris/commit/4f796bffa818e076a9b4ba3885a3a821c061f909))
- **spec:** Specify the tests view and marks in code (077) ([`eb40e8a`](https://github.com/shoaldev/coris/commit/eb40e8a2733e37275b703726a0376bcc09b7f46e))
- **spec:** Specify peek and call hierarchy (078) ([`82775cd`](https://github.com/shoaldev/coris/commit/82775cdddef0b61131e9fa2374ee352a921810ae))
- **spec:** Specify diagrams in markdown (079) ([`44d818d`](https://github.com/shoaldev/coris/commit/44d818dcc7ed4e7df755b423676f6c5511251209))
- **spec:** Point specs at their new screens (077, 078, 079) ([`d3f53e3`](https://github.com/shoaldev/coris/commit/d3f53e3a91775a9b90f7210db6f24692b5fa8109))
- **spec:** Follow the Tests icon in the design (077, 078, 079) ([`d1d709b`](https://github.com/shoaldev/coris/commit/d1d709b80ceee8d93ee96c72b0961bccdfff6c89))
- **spec:** Search results to the agent and in a tab (080) ([`b1ab0f3`](https://github.com/shoaldev/coris/commit/b1ab0f3fa6bd00f4846319ffb5e79506b436b078))
- **spec:** Run tests after the agent's turn (082) ([`db3bb21`](https://github.com/shoaldev/coris/commit/db3bb212803fa2ad1ba448cd60475a562b0f6e8a))
- **spec:** Point specs at their new screens (080, 082) ([`2010e21`](https://github.com/shoaldev/coris/commit/2010e21c18079c5ff926642a4a1c7b0f9e9519b7))
- **spec:** Plan and tasks for session saving (070) ([`53b3862`](https://github.com/shoaldev/coris/commit/53b3862ae7f3e7c411c5c3d061405a1b12e40e77))
- **spec:** Plan and tasks for the editor commands (068) ([`9f00d3c`](https://github.com/shoaldev/coris/commit/9f00d3cfea0348632d71d3f8b96640d7500f6fc9))

### Documentation

- List the planned features in the readme ([`491bd04`](https://github.com/shoaldev/coris/commit/491bd041a75ee7575be05cdd340392c53bd33d3e))
- Add tasks, timeline and previews to the readme ([`080bbbb`](https://github.com/shoaldev/coris/commit/080bbbbb477f9c44271e4440b5c5ab159a427c85))
- Add the home page and the docs site (#6) ([`babe0b8`](https://github.com/shoaldev/coris/commit/babe0b8ee49cf2aa51bccfd5451a9d3733342a92))

### CI

- Skip docs-only pushes and prune caches daily ([`302477b`](https://github.com/shoaldev/coris/commit/302477b819f893e932e060b8c3479840d84cb9bc))
## [0.1.0-alpha.21] - 2026-12-22

### Features

- **ui:** Folder dialog, sync count, search and terminal clear (067) ([`689faec`](https://github.com/shoaldev/coris/commit/689faec4e9636f7ec9bd2352ef1f26c3c89c1b60))

### Bug fixes

- **ui:** Show the selected session's terminal in its tab (012) ([`3e26bc5`](https://github.com/shoaldev/coris/commit/3e26bc534be16c1ab4748efb3af00e4440441e83))
- **agent:** Serve every timer from one thread ([`1593a45`](https://github.com/shoaldev/coris/commit/1593a45026cb68fdce9a058dbad123bb28e30d24))
- **project:** Stop all a worktree setup command started (065) ([`7b4e344`](https://github.com/shoaldev/coris/commit/7b4e344c3ba489e76beaf0be6907005c332ed6e0))
- **terminal:** Tell an exit after the last output (020) ([`27e10d4`](https://github.com/shoaldev/coris/commit/27e10d499c12ddb60948cb212eb4465175cc9bf6))

### Documentation

- Update agent guidance after a prompt audit ([`b6721db`](https://github.com/shoaldev/coris/commit/b6721dbff94260e4dfc33ed76b25d10cd16a348b))
- Say what coris does today in the readme ([`8956de4`](https://github.com/shoaldev/coris/commit/8956de483536b94372753aebe9f406a86da19c69))

### Tests

- **ui:** Wait for an uninstalled server to settle (053) ([`961134d`](https://github.com/shoaldev/coris/commit/961134d4b8de769fb4eee87ab0af66fc7c34c7f1))
## [0.1.0-alpha.20] - 2026-12-22

### Features

- **ui:** Codicons everywhere (063) ([`06aebbb`](https://github.com/shoaldev/coris/commit/06aebbbd35ac88b72577fd9030a784d35856ad07))
- **agent:** Checkpoints, rewind and fork from a message (064) ([`9508ee2`](https://github.com/shoaldev/coris/commit/9508ee2108ce250ddb6811cd7e0cd5b0073036a6))
- **ui:** Worktree setup, run commands and archive after merge (065) ([`452b7b4`](https://github.com/shoaldev/coris/commit/452b7b4837cc951a8866c9bedf93c9b8f03ccf80))
- **ui:** Several agents on one task, compare and keep (066) ([`dd16f48`](https://github.com/shoaldev/coris/commit/dd16f48f73b65b96378beeed5d40e477af7a24fe))
- **agent:** Draft commit messages and pull requests (031) ([`1c46b4c`](https://github.com/shoaldev/coris/commit/1c46b4c3b4b8aa840f92a3be3ea52f2020116187))
- **agent:** Review diff, line comments and follow the agent (030) ([`915db7d`](https://github.com/shoaldev/coris/commit/915db7dd1c1f6c7e4442bb32267bb241960ab6d9))

### Bug fixes

- **agent:** List a resumed session's ended sub-agents once (049) ([`0ffbee9`](https://github.com/shoaldev/coris/commit/0ffbee9ceecbc02678f95da716e88d4584d5ddb8))

### Specifications

- **spec:** Specify codicons everywhere (063) ([`2364835`](https://github.com/shoaldev/coris/commit/236483521423e83cf406c045acd887f9942fb24b))
- **spec:** Specify checkpoints, worktree setup and attempts (064-066) ([`6209b5c`](https://github.com/shoaldev/coris/commit/6209b5cb93bc05bf9f1da6c8dbc5d61f272379c6))
- **spec:** Plan checkpoints, rewind and fork (064) ([`ab2b986`](https://github.com/shoaldev/coris/commit/ab2b986d18b4e5e0db7b0c27b26585c574d7718e))
- **spec:** Plan worktree setup, run and archive (065) ([`c0c85de`](https://github.com/shoaldev/coris/commit/c0c85decdb62f761f8edeb817c8ec6ee69c124ab))
- **spec:** Plan parallel attempts and compare (066) ([`f92500e`](https://github.com/shoaldev/coris/commit/f92500e8336ce80652e5eccd950434bf26bb5e5a))
- **spec:** Plan agent drafts (031) ([`c1c758b`](https://github.com/shoaldev/coris/commit/c1c758b120bd30c7879c217f0943e91f0a0a016e))
- **spec:** Plan the agent review, comments and following (030) ([`e0f6123`](https://github.com/shoaldev/coris/commit/e0f612368ba5dfe36a1228d5f3e4ea1df9990813))
## [0.1.0-alpha.19] - 2026-12-22

### Features

- **agent:** Suggest the next message in the composer (059) ([`75366da`](https://github.com/shoaldev/coris/commit/75366daaa9974fbf21237ff6500876e863b76993))
- **ui:** Collapse and expand all session groups (027) ([`e92d084`](https://github.com/shoaldev/coris/commit/e92d084f9adf345990dc863ec817d544b6e9caaa))

### Bug fixes

- **ui:** Widen the graph column to hold every lane (005) ([`c3ba220`](https://github.com/shoaldev/coris/commit/c3ba220cdf6f019ddebb0875d7360077e0f34b30))
- **ui:** Show failures in toasts and let the start banner close (014) ([`b414972`](https://github.com/shoaldev/coris/commit/b414972307d13a12c8fa63aacd7d9b235229cac5))
- **ui:** Open the session cli only on request, not with the tab (012) ([`3afa729`](https://github.com/shoaldev/coris/commit/3afa729df87095829cc57a33c78a919dd6615888))

### Specifications

- **spec:** Suggest the next message in the composer (059) ([`858518b`](https://github.com/shoaldev/coris/commit/858518b6b37917d6d11272ddc4d0a690b439ec63))
- **spec:** Plan the suggested next message (059) ([`bac812b`](https://github.com/shoaldev/coris/commit/bac812bc1783bea45eca3adabddddecc0447cd6b))

### Tests

- **project:** Write tool stubs from a child process (033) ([`8d831a7`](https://github.com/shoaldev/coris/commit/8d831a7d625e93b86b312acb7863cb641e045d68))
- **ui:** Wait for the message to go out before idle (027) ([`f952553`](https://github.com/shoaldev/coris/commit/f952553aff5a3411d3838b556bd7e073a062f16f))
## [0.1.0-alpha.18] - 2026-12-22

### Features

- **ui:** Graph branch ticks, multi-line commit, chat fixes (057) ([`a928163`](https://github.com/shoaldev/coris/commit/a928163e710d6c4b9d10caac9ec2d1bfe45ad039))
- **ui:** Timeline view of a file's history (034) ([`0705289`](https://github.com/shoaldev/coris/commit/070528968cce3f1e6914bcfd553157c6b9435bae))
- **ui:** Save the workspace as its folders change (060) ([`574e3f6`](https://github.com/shoaldev/coris/commit/574e3f636d2132467e5216e41400ab24dd7a2691))
- **workspace:** The coris command, its channel and its link (058) ([`1a95978`](https://github.com/shoaldev/coris/commit/1a95978718f88a8aea422c278a3f6ac93e10fe5a))
- **ui:** Open folders and files with the coris command (058) ([`71ad892`](https://github.com/shoaldev/coris/commit/71ad892a5d1506aadfc4e176ac7dbe742182454d))
- **agent:** Update the built-in agents' adapters (061) ([`f273ef7`](https://github.com/shoaldev/coris/commit/f273ef75a593a40ba21e713ed84d03fc8704945f))
- **agent:** Chat with the installed claude code (062) ([`ed20118`](https://github.com/shoaldev/coris/commit/ed2011862dec120f5418e81e1b6a27b283365472))

### Bug fixes

- **ui:** Count folders in the recent list as they change (060) ([`c3ea58f`](https://github.com/shoaldev/coris/commit/c3ea58fb7ae98e4567b30d1fbb4b231cfa703d81))
- **ui:** Keep the install command in step with its link (058) ([`0fbe373`](https://github.com/shoaldev/coris/commit/0fbe373e2e49998fdf6a19d26704d67a1afb6a49))
- **ui:** Keep the coris command in step with workspace autosave (058) ([`bb7297b`](https://github.com/shoaldev/coris/commit/bb7297b7cdc0ad209306ec792c839d2052cf6e1a))

### Specifications

- **spec:** Specify the workbench feedback round (057) ([`45102f9`](https://github.com/shoaldev/coris/commit/45102f9fe14989a54e343cbcda6533eb8df7b60c))
- **spec:** Specify workspace autosave (060) ([`95f3edb`](https://github.com/shoaldev/coris/commit/95f3edb011983ffa9772789876a7eec9717fa484))
- **spec:** Specify the coris command (058) ([`9d0c6cd`](https://github.com/shoaldev/coris/commit/9d0c6cd6818b80e27a5b0973b159e2f8f3c15ee2))
- **spec:** Plan the coris command (058) ([`2c379a4`](https://github.com/shoaldev/coris/commit/2c379a40df8d411a2490d378d5a60cedf056c0e3))
- **spec:** Limit the path reset finding to debian (058) ([`0e71b31`](https://github.com/shoaldev/coris/commit/0e71b31313eb625c763ce595a6004f2d64bece9c))
- **spec:** List the tasks of the coris command (058) ([`e03cbaf`](https://github.com/shoaldev/coris/commit/e03cbaf7a9bacb35cfa66253a3d18ba7fd2e4481))
- **spec:** Close five gaps in the coris command plan (058) ([`10b6ed6`](https://github.com/shoaldev/coris/commit/10b6ed6935461a7488b3d1a2f17e12eee63e2cf3))
- **spec:** Specify adapter updates (061) ([`82aca42`](https://github.com/shoaldev/coris/commit/82aca4254dda9f3ba898f8f4b91cce359fc40803))

### Documentation

- Describe the coris command and what was built (058) ([`fd0787c`](https://github.com/shoaldev/coris/commit/fd0787c22aec00fda38fdee0c3afbec108fa91bc))

### Tests

- **ui:** Trust the folder in the adapter process test (062) ([`8919e7a`](https://github.com/shoaldev/coris/commit/8919e7a78f89d9dcb35f6720666dac93f8cfdb05))

### Miscellaneous

- **design:** Add the app icon and screenshot for awesome-gpui ([`2b2cab2`](https://github.com/shoaldev/coris/commit/2b2cab2f2e14f60ae3cbdf1edb87a5254e6e3351))
## [0.1.0-alpha.17] - 2026-12-21

### Bug fixes

- **release:** Run the install checks where they can pass (056) ([`440dca3`](https://github.com/shoaldev/coris/commit/440dca3a9c650942a6bcc27a20ff38c0357ee29c))
## [0.1.0-alpha.16] - 2026-12-21

### Features

- **release:** [**breaking**] Install with install.sh, drop appimage deb and rpm (056) ([`a95d32f`](https://github.com/shoaldev/coris/commit/a95d32f41e5bc9e6965687421bd41dc7a98e8afb))

### Specifications

- **spec:** Specify the install script and linux self-update (056) ([`87fa61d`](https://github.com/shoaldev/coris/commit/87fa61d5d9f511a01ddf19e44b41b51868f1d07a))
## [0.1.0-alpha.15] - 2026-12-21

### Bug fixes

- **ui:** Show the sign-in toast when the init comes after the read (052) ([`5c5e0b0`](https://github.com/shoaldev/coris/commit/5c5e0b0946015a80718b89f5acb6f37131a4b492))

### Tests

- **ui:** Let the cache clock read a full hour right after a turn (027) ([`58ee376`](https://github.com/shoaldev/coris/commit/58ee376082622e6aa228edf2e6826e6a9515c398))
## [0.1.0-alpha.14] - 2026-12-21

### Features

- **ui:** Find in folder, search filters and results tree (055) ([`b0e7a6c`](https://github.com/shoaldev/coris/commit/b0e7a6cdc25d08c6dde9f7ad2c71bd22cf5a28ed))

### Bug fixes

- **project:** Match whole words that start or end with punctuation (010) ([`42f0374`](https://github.com/shoaldev/coris/commit/42f037454263117024575c61d31055decb85983f))

### Specifications

- **spec:** Specify find in folder and find in workspace (055) ([`1094ded`](https://github.com/shoaldev/coris/commit/1094deda8c7a771389bdcae8d08cc3c613d92544))
- **spec:** Add view as tree and stepwise collapse to search (010) ([`294a0d2`](https://github.com/shoaldev/coris/commit/294a0d2ddaa2cb4d5f20fc763c198a979a376073))
## [0.1.0-alpha.13] - 2026-12-21

### Features

- **agent:** Open a chat session in its agent's cli (012) ([`3fb2922`](https://github.com/shoaldev/coris/commit/3fb292242132bf73d490532a302af614e671b3c4))
- **ui:** Mark the lines the agent added in the editor (012) ([`c2f117d`](https://github.com/shoaldev/coris/commit/c2f117d29fcae9e8555d7c4ac5d29aae2a351224))
- **ui:** Show the git status letter on file tabs (012) ([`6702ad2`](https://github.com/shoaldev/coris/commit/6702ad2f024898b7e80b116da09c094d1f7e4ccc))
- **ui:** Pick the agent from the composer (012) ([`e790fdc`](https://github.com/shoaldev/coris/commit/e790fdce00016b31924626d4cdb8a4f96cc3eca9))
- **ui:** Name the update command of a package install (054) ([`11426bd`](https://github.com/shoaldev/coris/commit/11426bdd42745c156586713ed2ce50a549b9c595))

### Bug fixes

- **ui:** Offer the cli again by the spec's label and steady a test (012) ([`bef000a`](https://github.com/shoaldev/coris/commit/bef000aa3981bf003b224992f73edbdaaeb6551c))
- **ui:** Match vs code's default keys on macos and linux ([`e20e01c`](https://github.com/shoaldev/coris/commit/e20e01cb555ee7644e53f43bbb5019854074fb4b))
- **agent:** Keep the last stderr lines when the agent exits at start ([`be611ba`](https://github.com/shoaldev/coris/commit/be611ba964458c8c94213ee751192ded839a4d8e))
- **terminal:** Send shift paging keys to full-screen programs ([`8a0e33a`](https://github.com/shoaldev/coris/commit/8a0e33a22d00dd00258cc21659b76b19a6ce580f))
- **git:** List linked worktrees by name ([`e2d784e`](https://github.com/shoaldev/coris/commit/e2d784e87a4f623849a2b91b41726deae1480074))

### Specifications

- **spec:** Update and plan the main window controls (012) ([`8a2fa0e`](https://github.com/shoaldev/coris/commit/8a2fa0e9fb41578e4423b97e1b612f4f6658cf83))
- **spec:** Record the main window controls as implemented (012) ([`316b4d8`](https://github.com/shoaldev/coris/commit/316b4d8a82f8f2dfc972a5a95bda9908aafa4512))
- **spec:** Record the vs code default keys on macos and linux ([`5629542`](https://github.com/shoaldev/coris/commit/5629542e2528bce16410ffcadac9748fdbd676a3))
- **spec:** Specify and plan the apt and dnf repository (054) ([`8b66ff2`](https://github.com/shoaldev/coris/commit/8b66ff23bb615a38b88197074dbdb151369a638e))

### Tests

- **ui:** Expect the linux base keymap conflict of ctrl shift v ([`f9938b0`](https://github.com/shoaldev/coris/commit/f9938b0cf56a60b41c0c3635620c05d3537ee806))
- **ui:** Count the base keymap conflicts in the filters footer ([`5a38388`](https://github.com/shoaldev/coris/commit/5a38388c7b6c5baf0179a311f353e60efd319e8f))
- **ui:** Give the lsp speed budgets room in debug builds ([`283853e`](https://github.com/shoaldev/coris/commit/283853e12328cef537b07d502359651671007ebf))
- **ui:** Show the sign-in state when the mcp toast times out ([`e62c9be`](https://github.com/shoaldev/coris/commit/e62c9be5cba252fe5ad7ed2f31dd77477061c025))
- **ui:** Wait for the restarted server before turning it off ([`63cd922`](https://github.com/shoaldev/coris/commit/63cd922b89ae23ab245c4a30d50bd20ae6ec71c8))

### CI

- **release:** Publish an apt and dnf repository on github pages (054) ([`84fd47e`](https://github.com/shoaldev/coris/commit/84fd47ec581396b1e3447683a2fc41e750bc9e5f))
## [0.1.0-alpha.12] - 2026-12-18

### Features

- **agent:** Mcp servers in settings, trusted and passed to agents (051) ([`4102477`](https://github.com/shoaldev/coris/commit/4102477fbe06fcc56e6dfa1c423f62c5c9c51215))
- **agent:** Mcp servers in a session, sign in from /mcp (052) ([`fab2bb6`](https://github.com/shoaldev/coris/commit/fab2bb65f0e1ca1a252347cee3c7e3e30a289641))
- **lsp:** Language servers per folder, switched in user settings (019) ([`a0dcd0f`](https://github.com/shoaldev/coris/commit/a0dcd0f413bcf1c98bb8484a78a25fc9b74fd6ef))
- **lsp:** Offer to install language servers for a file (053) ([`ac444d0`](https://github.com/shoaldev/coris/commit/ac444d01035f3ad509f28fae2482a42de644e811))

### Bug fixes

- **ui:** Fold what a subagent returned with its block (049) ([`513d3bd`](https://github.com/shoaldev/coris/commit/513d3bd65ca5f19c6b9c8eafa6e1bbfdd0129e4a))
- **agent:** Reopen notice says the cache is warm when it is (040) ([`faffe4d`](https://github.com/shoaldev/coris/commit/faffe4da587a3851dbe4fdab7ef445bdca358534))
- **ui:** Pointer cursor on every clickable button ([`7d87c8d`](https://github.com/shoaldev/coris/commit/7d87c8da7a3172bba9dbb6b407b97f84589f5ba6))

### Performance

- **ui:** Turn spinners in the scene instead of redrawing (049) ([`b61f5bc`](https://github.com/shoaldev/coris/commit/b61f5bcaceaa3e45c0dc1d807bc2c3aa49d37c24))

### Specifications

- **spec:** Mcp servers, with their secrets in the keychain (051) ([`e9b2d14`](https://github.com/shoaldev/coris/commit/e9b2d14480590e137f92da8897ecfbe91f4e936e))
- **spec:** Plan and tasks for mcp servers (051) ([`b5bae6c`](https://github.com/shoaldev/coris/commit/b5bae6c424f851c0089a83014c5bc9e3b67b8970))
- **spec:** Mcp servers in a session, sign-in from /mcp (052) ([`87154b5`](https://github.com/shoaldev/coris/commit/87154b5f536e563af8eac65654dab554de9b8411))
- **spec:** Plan and tasks for language servers (019) ([`5d4f389`](https://github.com/shoaldev/coris/commit/5d4f389cf580a977f96f6dccad7008a77ce0f1d2))
- **spec:** Offer to install a language server for a file (053) ([`38811c0`](https://github.com/shoaldev/coris/commit/38811c09074214590f8a3e5229a2d739fe8d1011))
- **spec:** Start a folder's servers at once, install on offer (019) ([`75f5b48`](https://github.com/shoaldev/coris/commit/75f5b48e385679f8f2e348c43c44a998171b5673))
- **spec:** Plan and tasks for the install offer (053) ([`f85cae7`](https://github.com/shoaldev/coris/commit/f85cae7005cb0d0645f2ede1d5432cec7bb6809d))

### Documentation

- **agent:** Tell how to put the agent cli on the login path (027) ([`b565c59`](https://github.com/shoaldev/coris/commit/b565c5994ecb45f22cc48cf159a46d7a4c6ef31e))
## [0.1.0-alpha.11] - 2026-12-16

### Features

- **ui:** Dialog levels, toasts and banner places (013) ([`2546620`](https://github.com/shoaldev/coris/commit/2546620bdaae7af00fb90ccf11e14f181e8b4c74))

### Tests

- **ui:** Name the author in the shared git test helper ([`f93a257`](https://github.com/shoaldev/coris/commit/f93a2575c6d75c4986bd10b69e0d0a8659ffb341))
## [0.1.0-alpha.10] - 2026-12-16

### Features

- **ui:** Update button in the title bar, downloaded on demand (047) ([`077f2f8`](https://github.com/shoaldev/coris/commit/077f2f83bfc922dafa79e347394294d22296913b))
- **ui:** Context popover from the ring and fitted user bubbles (048) ([`8e84b12`](https://github.com/shoaldev/coris/commit/8e84b1270723cde000466b4d501f39a9e74ffc63))
- **agent:** Subagents as child sessions, blocks and agent map (049) ([`3981038`](https://github.com/shoaldev/coris/commit/398103879c9f0f306852261dfaa929f9693fe1f0))
- **ui:** List linked worktrees in the source control panel ([`44079b8`](https://github.com/shoaldev/coris/commit/44079b8528827f7ec18b14cc37374202174a1194))
- **ui:** Image and svg preview, markdown preview (050) ([`8706f99`](https://github.com/shoaldev/coris/commit/8706f99c8759705b0230ec43d1535afcec1c01ce))
- **ui:** Tasks view with runs, tool listing and agent handoff (033) ([`6b6d437`](https://github.com/shoaldev/coris/commit/6b6d4376165e6ceb50e7fb2f94a48ce3c52455b4))
- **ui:** List linked worktrees in the tasks view (033) ([`6ca0ef0`](https://github.com/shoaldev/coris/commit/6ca0ef0c11c10d9103851dc03dc199810163be0e))
- **ui:** Restore sessions as idle and show a cache clock (027) ([`5b3336f`](https://github.com/shoaldev/coris/commit/5b3336fc610480f8f36be2326612eb3afccd4b65))
- **ui:** Restore the explorer's open folders with the layout (043) ([`d80a226`](https://github.com/shoaldev/coris/commit/d80a226d825d569ca78458af9e743312f1a602ae))
- **ui:** More actions menu for each repository (004) ([`8e3f834`](https://github.com/shoaldev/coris/commit/8e3f8341fffb9d6c9fa47397502413645a33b1cf))

### Bug fixes

- **ui:** Keep a running tool's line to the command's first line ([`c919ef8`](https://github.com/shoaldev/coris/commit/c919ef8a24a8bc4d7becfd947359a55fe09eca15))
- **ui:** Draw the interactive rebase newest first (025) ([`40ae754`](https://github.com/shoaldev/coris/commit/40ae75410daa98cc742a09c372fa00ee6fbb9e61))
- **ui:** White labels on deeper accent fills ([`2c4c823`](https://github.com/shoaldev/coris/commit/2c4c8236400276e839645209c8fc2e2868a6c8ca))

### Performance

- **git:** Find published commits of a rebase plan in one walk (025) ([`5b6e73a`](https://github.com/shoaldev/coris/commit/5b6e73a02944d7b8f25d04c31d8732f3d08393f7))
## [0.1.0-alpha.9] - 2026-12-16

### Features

- **release:** Ship .deb and .rpm packages for linux (046) ([`7fff25b`](https://github.com/shoaldev/coris/commit/7fff25b5532348e2bad49cc5d73c7a8981dcf910))

### Bug fixes

- **workspace:** Remove the update helper's copy after each swap (045) ([`e569744`](https://github.com/shoaldev/coris/commit/e569744c5b5db827f1a0ecbf7b753f023b76c6c2))

### CI

- Skip the release cache on version bumps ([`92a47d7`](https://github.com/shoaldev/coris/commit/92a47d752a84bdf1975b3ab21ab36151bfe1f97a))
## [0.1.0-alpha.8] - 2026-12-16

### Tests

- **ui:** Send the quit action where the key is not bound (036) ([`7697eb0`](https://github.com/shoaldev/coris/commit/7697eb03d3c9eadac7eb75d9cff068c8b33657e4))
## [0.1.0-alpha.7] - 2026-12-16

### Features

- **workspace:** Download, verify and apply updates (045) ([`e033c63`](https://github.com/shoaldev/coris/commit/e033c63294a96dff38e1faa9e8657d3e123ffa99))
- **release:** Sign releases, ship an appimage, settings controls (045) ([`10a9c5a`](https://github.com/shoaldev/coris/commit/10a9c5aa528c116c4cd2f537130f6b2269e951e4))

### Bug fixes

- **ui:** Give the shell the keys back when its focus is lost (008) ([`f3e8194`](https://github.com/shoaldev/coris/commit/f3e819481a6d45c3e901079968e5158f0212a9bb))
- **ui:** Quit from the key and always confirm it (036) ([`08b0030`](https://github.com/shoaldev/coris/commit/08b003067d4d21112cef5303c0e11c404a2cf00a))

### Specifications

- **spec:** Automatic updates (045) ([`6054b3e`](https://github.com/shoaldev/coris/commit/6054b3e525a4fe8ad5d3d9aa7544639604560144))

### CI

- Cache rust builds from main so tags start warm ([`d77e9e7`](https://github.com/shoaldev/coris/commit/d77e9e79f09a9518995a3f346f0f554ebe181326))
## [0.1.0-alpha.5] - 2026-12-16

### Tests

- **agent:** Wait for the fork delete after closing a side chat (029) ([`d2007fb`](https://github.com/shoaldev/coris/commit/d2007fbe525efcb8bb61da9997cdbb14621b800f))
## [0.1.0-alpha.4] - 2026-12-16

### Features

- **ui:** Full-width user messages and a status line that stays (028) ([`92d888e`](https://github.com/shoaldev/coris/commit/92d888ecd15a6f5f713038ad3017018dd2d199c3))

### Bug fixes

- **ui:** Pass the window tests on linux (018) ([`d03c067`](https://github.com/shoaldev/coris/commit/d03c067fec02e5f57ac1fde68981cf8e5ec8c020))
- **ui:** Build the visual shots with the new session usage ([`cf38c28`](https://github.com/shoaldev/coris/commit/cf38c28557d6caf28ccf134afed0dc6a3f337f5d))

### CI

- Run on pull requests and release tags only ([`95f09a4`](https://github.com/shoaldev/coris/commit/95f09a46dff60b0e314ab3ae4bd293770477f1d8))
## [0.1.0-alpha.3] - 2026-12-15

### Features

- **ui:** Window placement and the linux desktop entry (044) ([`d899dce`](https://github.com/shoaldev/coris/commit/d899dce10dd1be23dddfe0565abeb49ca3d2df1f))

### Bug fixes

- **ui:** Build on linux ([`3da32dd`](https://github.com/shoaldev/coris/commit/3da32dd3d0b5669a87f8833b6700e10d7b8480e2))
## [0.1.0-alpha.2] - 2026-12-15

### Features

- **git:** Add the git panel and GitRepository (004) ([`c142a35`](https://github.com/shoaldev/coris/commit/c142a35492ade41187e4994a45aafc2939929da0))
- **workspace:** Add the workspace, Files tab and layered settings (001) ([`70d3037`](https://github.com/shoaldev/coris/commit/70d3037e4b4599735de1906209a42610667ea0d4))
- **editor:** Open, edit and save files in center tabs (018) ([`320c4e6`](https://github.com/shoaldev/coris/commit/320c4e6124f1d9c94aff0c6343a8a4b054d29526))
- **search:** Add the workspace search and the VS Code sidebar (010) ([`dd162b4`](https://github.com/shoaldev/coris/commit/dd162b4dfc9873ec3309d77037f3b14bda9c48ac))
- **terminal:** Show real terminals in the Terminal tab (020) ([`1ec0155`](https://github.com/shoaldev/coris/commit/1ec015528ea1f4e47fb55ae6ca173a9dabffd35b))
- **git:** Show the real repositories in the Changes tab (004) ([`7f9e68b`](https://github.com/shoaldev/coris/commit/7f9e68bdcd5f34a526b33565b4b5f764c8ca4f74))
- **git:** Diff view, hunk staging and branch switch/create (021) ([`93b58ff`](https://github.com/shoaldev/coris/commit/93b58ff60c2d1dac6cc199d82e386a19de99d793))
- **git:** Commit graph and commit actions (005) ([`708b533`](https://github.com/shoaldev/coris/commit/708b533a2212d243e6fa84f8c2d2aaa01d3c50fd))
- **git:** Follow the redrawn Git Graph design (005) ([`a4bad90`](https://github.com/shoaldev/coris/commit/a4bad90dc49dba67f279201a0ec5d2f257b37b9b))
- **git:** Nest the change trees as VS Code does (005) ([`f01a064`](https://github.com/shoaldev/coris/commit/f01a064a16648e2b6271dc8b9a461e15adde70a4))
- **git:** Tag, merge, reset, fetch and find in the Git Graph (023) ([`153f73d`](https://github.com/shoaldev/coris/commit/153f73dfc682c9abc1bf1c43df09cf0fb70a6f21))
- **git:** Stashes and tags in the Git Graph (024) ([`11c2599`](https://github.com/shoaldev/coris/commit/11c25991dfcb8d22aa58c5edf7d8767a8e125e78))
- **git:** Ask for an optional stash message (004) ([`3884f79`](https://github.com/shoaldev/coris/commit/3884f792a336dd67229c4fe643a1af57826d4dc7))
- **git:** Interactive rebase from the Git Graph (025) ([`e4c4d1d`](https://github.com/shoaldev/coris/commit/e4c4d1d07956a5dd0f059c0700f36172c64374ac))
- **agent:** Agent sessions over ACP (027) ([`b4a6a8b`](https://github.com/shoaldev/coris/commit/b4a6a8b3e4b53664d5a44ca4660b1a0f396a9ad6))
- **ui:** Mark agent hunks in the editor and match the design (027) ([`8091b81`](https://github.com/shoaldev/coris/commit/8091b8189306ee74e23972f3b580db3626d8c971))
- **ui:** Composer model and mode menus, apply them when reopening (027) ([`d202f87`](https://github.com/shoaldev/coris/commit/d202f87769a663d65d6036e4f673662373f57468))
- **ui:** Session usage, history and status line in the chat (027) ([`e10b514`](https://github.com/shoaldev/coris/commit/e10b5141fea225887996a0614aa03e0c031e75e8))
- **ui:** Session titles, commands menu and turn times in chat (027) ([`9754bd0`](https://github.com/shoaldev/coris/commit/9754bd0fe9272b98fa9c04d8927ea9f65e72c5cc))
- **ui:** Split view with a session in each pane (011) ([`9c9c76b`](https://github.com/shoaldev/coris/commit/9c9c76bf243476adf6d4d19e40a07e38c559429c))
- **settings:** Settings screen and json settings files (007) ([`2c7e175`](https://github.com/shoaldev/coris/commit/2c7e175e4c150510b6de9b75142d0d044138afec))
- **ui:** Command palette with sessions, files and commands (008) ([`adc7438`](https://github.com/shoaldev/coris/commit/adc7438ee405288a9a0fc196fce2cfa8714b889e))
- **ui:** Ask the selected session for the commit message (004) ([`22fe148`](https://github.com/shoaldev/coris/commit/22fe148c61d4d89bfd7089905a4d227d828d87b3))
- **ui:** Keymap page with keymap.json and live bindings (017) ([`c22020f`](https://github.com/shoaldev/coris/commit/c22020f2666f94c5beeb51c0d9c572bc85ab6a1a))
- **ui:** General settings page with scopes and notifications (014) ([`6271eb3`](https://github.com/shoaldev/coris/commit/6271eb33aecb0976a06e673bc46457277a05920b))
- **ui:** Git settings page with graph, user details and remotes (026) ([`74324cb`](https://github.com/shoaldev/coris/commit/74324cb9cefd75320492ad228005131907ce5caf))
- **agent:** Permissions page and decisions from settings (015) ([`dbe6479`](https://github.com/shoaldev/coris/commit/dbe6479fe6973843bb4dc95814629fbd9de1acf3))
- **terminal:** Read the last lines of a terminal (028) ([`cfbe2d8`](https://github.com/shoaldev/coris/commit/cfbe2d888495d38ab6e8a08daf417ef74cf548e3))
- **git:** Diff the working tree against a revision (028) ([`11d8f7a`](https://github.com/shoaldev/coris/commit/11d8f7a51fe3bd73f0f817a0ef1225a52b82d384))
- **agent:** Queue, steering, fork, clear and prompt parts (028) ([`e2bf89f`](https://github.com/shoaldev/coris/commit/e2bf89f074195ff9586a9e6fb0c2c3282b685414))
- **ui:** Chat details, mentions, session menu and compaction (028) ([`cfa1e52`](https://github.com/shoaldev/coris/commit/cfa1e5208976b76aa1c40142ffec914e626e83df))
- **ui:** Quick pick, command center and back/forward (008) ([`f9ae58d`](https://github.com/shoaldev/coris/commit/f9ae58d1be3450e9d50bcf6f2ab78624b1a94f3f))
- **ui:** Status line names the running tool call (027) ([`9964695`](https://github.com/shoaldev/coris/commit/9964695f2b1ed80322a185f4fa120389a9391aaa))
- **ui:** Word wrap and markdown preview in the editor (018) ([`6d5c4ea`](https://github.com/shoaldev/coris/commit/6d5c4ea3e60f48dea4585eabdb83afaf4a702f3d))
- **ui:** Up recalls sent messages into the composer (028) ([`c3a28aa`](https://github.com/shoaldev/coris/commit/c3a28aa0fc8c9496118c1cc6546c96404472ba2f))
- **ui:** Fold a folder's group in the sessions sidebar (027) ([`8c2556b`](https://github.com/shoaldev/coris/commit/8c2556bdd044d8f49363e28655c7e9d1e91da3da))
- **ui:** Right-click menu on file tabs (018) ([`17f329c`](https://github.com/shoaldev/coris/commit/17f329ce90697ea292decd4f56bd95037fdba8cd))
- **ui:** Drag the sidebars' borders to resize them (003) ([`880b2a1`](https://github.com/shoaldev/coris/commit/880b2a190fddd44d03a247e5d7b5556f07928a0a))
- **ui:** Title bar buttons to hide and show the sidebars (003) ([`ab4b097`](https://github.com/shoaldev/coris/commit/ab4b0971aa9a5ca11504cf9b09671b97e80ed8c3))
- **ui:** Git blame and editor groups in the center column (018, 011) ([`44c283a`](https://github.com/shoaldev/coris/commit/44c283a975b627edc006d3b3fe73f7fbdd3760dc))
- **ui:** Pinned tabs, done sessions, draft and alerts (018, 014, 027) ([`48caf0e`](https://github.com/shoaldev/coris/commit/48caf0e784a96fb9da154254e3b2424f5cc61911))
- **ui:** Running and needs-you counts in the sessions header (027) ([`b6496eb`](https://github.com/shoaldev/coris/commit/b6496eb78cc45bc6dff5f08a1dcd7ce0a1b29fb9))
- **workspace:** Application menu table (035) ([`9c4ac48`](https://github.com/shoaldev/coris/commit/9c4ac4886a7744cdee0aef3ce36b33f55dddd685))
- **ui:** Os menu bar with availability and palette commands (035) ([`aab4df6`](https://github.com/shoaldev/coris/commit/aab4df6c06824fd6459705b9156c0106f8fe0e00))
- **ui:** Drop the workspace chip, add tasks and timeline icons (003) ([`9b10264`](https://github.com/shoaldev/coris/commit/9b1026442dad681eeef664b083d7273359a1d3d7))
- **agent:** Side chat forks, read only, close and delete (029) ([`0c7293d`](https://github.com/shoaldev/coris/commit/0c7293df0b22c03ee4792ba108e6d828492339fa))
- **ui:** Side chat panel beside the session (029) ([`85b5c13`](https://github.com/shoaldev/coris/commit/85b5c138e95d91f766ddbe064b1c9ba382a85f5a))
- **git:** Merge chunks, decisions and history reads (032) ([`a96017e`](https://github.com/shoaldev/coris/commit/a96017ea7241e883fa206ac638bd3132ff20a0ff))
- **ui:** Merge editor tab (032) ([`7c4b187`](https://github.com/shoaldev/coris/commit/7c4b187ac15d4689ac15db418e35e7ca87b8743f))
- **git:** Stage, unstage and discard a folder of the tree view (004) ([`17dd30d`](https://github.com/shoaldev/coris/commit/17dd30d494b72a58a79f38bae23756df365e065d))
- **ui:** Diff tab splits by width, wraps, copies and folds lines (021) ([`cc4ff6d`](https://github.com/shoaldev/coris/commit/cc4ff6d2f00b234c4c5ae6eb9c5856c616429c08))
- **git:** Clone a repository through the git cli (009) ([`0896772`](https://github.com/shoaldev/coris/commit/0896772875c3895e4c4fb8b078c9974543f71b91))
- **agent:** Install guides for the built-in agents (009) ([`46f4ca9`](https://github.com/shoaldev/coris/commit/46f4ca9158d74b315cb55e711322ffee531b2b02))
- **ui:** Welcome screen with recents, agents and clone (009) ([`0f4ea66`](https://github.com/shoaldev/coris/commit/0f4ea665c37db592a09a479180b629fe69c6fc51))
- **settings:** Start on the welcome screen by default (009) ([`4d86f17`](https://github.com/shoaldev/coris/commit/4d86f1739adce1f0b68e66ad967de38f181e4337))
- **ui:** Several windows, each with its own workspace (036) ([`79b7c69`](https://github.com/shoaldev/coris/commit/79b7c6914bffa8fa997ee785273b95496866d1b3))
- **ui:** Workspace polish from user feedback (037) ([`869eaf2`](https://github.com/shoaldev/coris/commit/869eaf218e1ed74a87e17adff9409c81e4e15706))
- **ui:** Branch menu and drop commit in the git graph (038) ([`9f121b1`](https://github.com/shoaldev/coris/commit/9f121b1164dc5634dda7c18a4d8f4fe059cabf9b))
- **git:** Sync and publish branch on the commit button (039) ([`9e144b3`](https://github.com/shoaldev/coris/commit/9e144b3d4a1b0511ff7b1847f5630460b3f30f48))
- **agent:** Questions, remote turns and context details (040) ([`da339e2`](https://github.com/shoaldev/coris/commit/da339e2020fcbff338d77440c30194ef367adfb3))
- **ui:** Diff toolbar and more actions menu as vs code (041) ([`1f965c7`](https://github.com/shoaldev/coris/commit/1f965c78613d123dd592f631098a91d4135e6dab))
- **git:** Loading for git calls and remote calls (042) ([`2f41364`](https://github.com/shoaldev/coris/commit/2f41364fc69235e4a31e04f10589b1c37ccf2e62))
- **ui:** Workbench feedback: draft, explorer, linux menus (043) ([`73e255e`](https://github.com/shoaldev/coris/commit/73e255ead166e2335b92e2302af8df9ab419e072))

### Bug fixes

- **git:** Place graph toolbar lists under their chip (005) ([`837045e`](https://github.com/shoaldev/coris/commit/837045eacfe387360414770823de0143595ddb3d))
- **git:** Keep the wheel over the commit files off the table (005) ([`addb77a`](https://github.com/shoaldev/coris/commit/addb77aa9e0af05f8aaf2ec13b3f735f056ab490))
- **git:** Scrollbars for the commit table and its files (005) ([`f589a38`](https://github.com/shoaldev/coris/commit/f589a386562e0c635d7712d30bfa7f686306233a))
- **git:** Drop the commit id line from the Git Graph commit menu (005) ([`3d48e3f`](https://github.com/shoaldev/coris/commit/3d48e3f924ee7de81eb81b6894468338aa33a5a4))
- **toml:** Disable debug information for development profile ([`01b2aaa`](https://github.com/shoaldev/coris/commit/01b2aaa547d0b9aaef5c550ee287641ed1b5d177))
- **git:** Sync rebases when the git config asks for it (004) ([`af96697`](https://github.com/shoaldev/coris/commit/af96697ed712c4b13ac2b9c1ea224750672f6ccf))
- **ui:** Quote replies, paste files, keep /clear, pin reply time (028) ([`a411226`](https://github.com/shoaldev/coris/commit/a4112266076a4ab49a1836c3d2632585fd63a9b2))
- **ui:** Open file and sync spinner in changes, diff gutter (004) ([`5114775`](https://github.com/shoaldev/coris/commit/51147752526610c7693f3a219537742724146e43))
- **ui:** Chat send, copy and collapse feedback (028) ([`d25c1a9`](https://github.com/shoaldev/coris/commit/d25c1a90eee82c229466ba83ede9ed79221a8163))
- **ui:** Show remove crosses, open selection menu on release (028) ([`8fec848`](https://github.com/shoaldev/coris/commit/8fec848a4bc0efee3d655921a5ea6c32fbf1a8b6))
- **ui:** Split diff halves span the view (021) ([`b18bf9b`](https://github.com/shoaldev/coris/commit/b18bf9b53f4101b101f7b7f3ca8858eabdcf1769))
- **ui:** History lists an agent that starts while open (027) ([`2cbdfd2`](https://github.com/shoaldev/coris/commit/2cbdfd22accca614f55aef5d0e5ea0c9953f2998))
- **ui:** Status line shows a verb that changes per tool call (027) ([`6b083b8`](https://github.com/shoaldev/coris/commit/6b083b8c0e6f91acd621b2ef9d43571bd8251716))
- **ui:** Status line draws from the full spinner verb list (027) ([`3a436e9`](https://github.com/shoaldev/coris/commit/3a436e9319cb123e6651438f285e847ebed9b9c1))
- **ui:** Window tests no longer post system notifications (014) ([`1cbb206`](https://github.com/shoaldev/coris/commit/1cbb206195b26333963d825740a1e7eaf736ef69))
- **ui:** Typing moves the quick pick highlight to the best match (008) ([`eb2863c`](https://github.com/shoaldev/coris/commit/eb2863cc8f2aa0ec3766754d22cf3d63781a2de1))
- **ui:** A slash in the new session draft lists the agent's skills (027) ([`804f6e9`](https://github.com/shoaldev/coris/commit/804f6e9404615d9946f68b01097e2fd9b6e03296))
- **ui:** Restore sessions and confirm when opening a workspace (027) ([`4bdc4be`](https://github.com/shoaldev/coris/commit/4bdc4bed2c1d995ecef40bca251e9742b775c431))
- **ui:** Merge editor scrolling, codicons and cmd-w closing (032) ([`cef923d`](https://github.com/shoaldev/coris/commit/cef923d2dc00ad63c91b031c205f3e1f1c010f76))

### Refactoring

- **ui:** Drop agent commit attribution from the graph (005) ([`5970d64`](https://github.com/shoaldev/coris/commit/5970d643c44e80607f69ecf0aeb72ce1f328d4fc))

### Specifications

- **spec:** Specify the git panel (004) ([`2af00b6`](https://github.com/shoaldev/coris/commit/2af00b6786f430fbc9ce86b8979dbc5da7ae0438))
- **spec:** Specify the git graph, diff and merge views (005) ([`1668642`](https://github.com/shoaldev/coris/commit/1668642560da6f92b4ced57709a414b90201c3a0))
- **spec:** Specify the new session dialog (006) ([`bb6c68f`](https://github.com/shoaldev/coris/commit/bb6c68ffc03b9bac3dfdb7db52c3d3301c61107c))
- **spec:** Specify the settings screen (007) ([`3d234da`](https://github.com/shoaldev/coris/commit/3d234da92c4e4be156b4fb0f053cecc7de721656))
- **spec:** Specify the command palette (008) ([`7fd7714`](https://github.com/shoaldev/coris/commit/7fd7714ac60bfa4c56144a185a538e14b749c439))
- **spec:** Specify the welcome screen (009) ([`8fcbb96`](https://github.com/shoaldev/coris/commit/8fcbb96e666a065799f3cd362b491fc81a715ec0))
- **spec:** Specify workspace search (010) ([`af12192`](https://github.com/shoaldev/coris/commit/af12192e26b0a7502d25a14654ae896ff03c93fb))
- **spec:** Specify the split view (011) ([`54e4a9b`](https://github.com/shoaldev/coris/commit/54e4a9b68e112ed8c33b26fd9ef46daffe9af496))
- **spec:** Specify the remaining main window controls (012) ([`c0ac448`](https://github.com/shoaldev/coris/commit/c0ac448f43372e88e206a81f9b282c0b0538337f))
- **spec:** Update 005-git-graph for design c6021cd ([`a8762bc`](https://github.com/shoaldev/coris/commit/a8762bc6243c2810d57d6d37f1c0e07da14ab65e))
- **spec:** Update 006-new-session for design c6021cd ([`c2fe0b5`](https://github.com/shoaldev/coris/commit/c2fe0b5eeccc0f5578cbd4d0d7477e00ff14a9f7))
- **spec:** Update 007-settings for design c6021cd ([`f599990`](https://github.com/shoaldev/coris/commit/f599990738299ebff897ae69db8cf867a37786a9))
- **spec:** Update 008-command-palette for design c6021cd ([`8e7636e`](https://github.com/shoaldev/coris/commit/8e7636ed05c44d8507f42c45be9f65a7182e30a4))
- **spec:** Update 009-welcome for design c6021cd ([`a3fb3a1`](https://github.com/shoaldev/coris/commit/a3fb3a1c2743fb5fa142bc0672b694bfad6c6ec2))
- **spec:** Update 010-search for design c6021cd ([`f9a5a04`](https://github.com/shoaldev/coris/commit/f9a5a046c6fd2412ed44f37e5946cbed87acf821))
- **spec:** Update 011-split-view for design c6021cd ([`64bb6a6`](https://github.com/shoaldev/coris/commit/64bb6a649ddf42eff7e6bd3f556c5e6dcd4b58ce))
- **spec:** Update 012-main-window-controls for design c6021cd ([`c1f7441`](https://github.com/shoaldev/coris/commit/c1f7441f171760b89b53b1a390f4780fb34df71f))
- **spec:** Specify alert dialogs, toast and banner (013) ([`ec0096d`](https://github.com/shoaldev/coris/commit/ec0096dc353faa81140551ae9d1d38c8e7427e06))
- **spec:** Specify the General settings page (014) ([`bd2a033`](https://github.com/shoaldev/coris/commit/bd2a0339dcbe949c43c28a35a3b3dd253f38af3b))
- **spec:** Specify the Permissions settings page (015) ([`4a88bbf`](https://github.com/shoaldev/coris/commit/4a88bbf20ffded6ac82ffe87a341fad86c8d07c0))
- **spec:** Specify the Appearance settings page (016) ([`04392f8`](https://github.com/shoaldev/coris/commit/04392f8992ed7c75bb8182cfaedd00abfbbcf59b))
- **spec:** Specify the Keymap settings page (017) ([`850aa77`](https://github.com/shoaldev/coris/commit/850aa77a4b969877f864d58622359c017d44685f))
- **spec:** Plan the git panel (004) ([`b0374f7`](https://github.com/shoaldev/coris/commit/b0374f7d88db69d6fe4ed379d0dfc5b7170e2088))
- **spec:** Specify the language servers (019) ([`d12a952`](https://github.com/shoaldev/coris/commit/d12a95222de82e15db6d6cef65581e64aa41a5a6))
- **spec:** Specify the diff view, hunk staging and branches (021) ([`a88afb0`](https://github.com/shoaldev/coris/commit/a88afb03ad0ca30b4e62c7b7a1dfb499b8c8f8bc))
- **spec:** Plan the diff view, hunk staging and branches (021) ([`f79349a`](https://github.com/shoaldev/coris/commit/f79349a9dee1dabad8b593b0e696b9833d6ae751))
- **spec:** List the tasks of the diff view and branches (021) ([`5821a01`](https://github.com/shoaldev/coris/commit/5821a01ee89062ec7a24b2a05e8bd5b91ec1acea))
- **spec:** Narrow 005 to the graph and the action bar ([`f727d16`](https://github.com/shoaldev/coris/commit/f727d16f01af9b589479561a6a55b81d98c39baa))
- **spec:** Plan the git graph and commit actions (005) ([`f0df207`](https://github.com/shoaldev/coris/commit/f0df207cbdd3e7be5490ab89c7bf38cfcb26944b))
- **spec:** List the tasks of the git graph (005) ([`66b5efb`](https://github.com/shoaldev/coris/commit/66b5efbc3147521738f2b99d94a70025d97b98bf))
- **spec:** Split the rest of the Git Graph design into specs 023 to 026 ([`6d281e6`](https://github.com/shoaldev/coris/commit/6d281e639b5b19ca125f11c4c8387f5234b082ff))
- **spec:** Plan and tasks for the Git Graph operations (023) ([`ef66de1`](https://github.com/shoaldev/coris/commit/ef66de13420e81a14264be8fea63f543656656af))
- **spec:** Plan and tasks for stashes and tags in the Git Graph (024) ([`683574e`](https://github.com/shoaldev/coris/commit/683574ec37ef809b1079945708ee324c6c01e58c))
- **spec:** Plan and tasks for interactive rebase (025) ([`f17095e`](https://github.com/shoaldev/coris/commit/f17095e9a0d7f4e379ec99041adb294e27a81845))
- **spec:** Sync pulls with rebase when git config asks for it (004) ([`07bfb5a`](https://github.com/shoaldev/coris/commit/07bfb5ab00885cd4c9f57797c6a42256984d693d))
- **spec:** Specify agent sessions over ACP (027) ([`7055a1a`](https://github.com/shoaldev/coris/commit/7055a1a7f4d5918d27f2d4bce6865d3dafa85212))
- **spec:** Plan and tasks for agent sessions over ACP (027) ([`250e38e`](https://github.com/shoaldev/coris/commit/250e38e66874396c820a6199ddbfe5409b7a5708))
- **spec:** Resolve analysis findings for agent sessions (027) ([`c0ae1c6`](https://github.com/shoaldev/coris/commit/c0ae1c66673168d1d14a9ab4a73b65594d2fef4a))
- **spec:** Clarify, plan and task the split view (011) ([`d079b26`](https://github.com/shoaldev/coris/commit/d079b26319200e4b695d4121b2c019437a25ccc2))
- **spec:** Clarify, plan and task the settings screen (007) ([`7087aa5`](https://github.com/shoaldev/coris/commit/7087aa5ba9c8c642a84920b933c730dde1fe2d57))
- **spec:** Clarify, plan and task the command palette (008) ([`c543359`](https://github.com/shoaldev/coris/commit/c54335907f5bbab0ce38c180e6ad3cf2bc044a1d))
- **spec:** Mark built specs implemented and 006 superseded by 027 ([`1d82848`](https://github.com/shoaldev/coris/commit/1d8284828d31480f9cc94849c8c4138085a399a7))
- **spec:** Clarify, plan and task the keymap page (017) ([`46489bb`](https://github.com/shoaldev/coris/commit/46489bb65967570ba730cb6189ce18fb0bbf2d12))
- **spec:** Clarify, plan and task the general settings page (014) ([`7f14488`](https://github.com/shoaldev/coris/commit/7f144889fbfd722e3c3a420e91b5b02284887e8f))
- **spec:** Plan and tasks for the git settings page (026) ([`6a5b0bf`](https://github.com/shoaldev/coris/commit/6a5b0bfd259e60c98f97475737a6aa577c0d392e))
- **spec:** Clarify, plan and task the permissions page (015) ([`10b47fc`](https://github.com/shoaldev/coris/commit/10b47fc12904d7872cd648da3a28dfcb9774f8fa))
- **spec:** Sync specs with design b0b3d17, add specs 029 to 035 ([`0b3c02f`](https://github.com/shoaldev/coris/commit/0b3c02fb073bbdfbc1e7f9d29291da0f3740805b))
- **spec:** Implement chat details and record deviations (028) ([`2846bc3`](https://github.com/shoaldev/coris/commit/2846bc3b5176a13376c12b9bb741e9a304857f30))
- **spec:** Plan, tasks and status for the quick pick (008) ([`f45eb37`](https://github.com/shoaldev/coris/commit/f45eb374e207384b8891a970351ad9684256da46))
- **spec:** Sync specs to design dae88b2 (035) ([`e89b8c1`](https://github.com/shoaldev/coris/commit/e89b8c11657c5bb523ee646a0bf2d0025e98a0f1))
- **spec:** Mark 015 and 026 implemented (015, 026) ([`742b262`](https://github.com/shoaldev/coris/commit/742b262b780eed7cfe952bea302e0796b7379edc))
- **spec:** Clarify, plan and task the merge editor (032) ([`ea10b94`](https://github.com/shoaldev/coris/commit/ea10b94f52da2133da86c6d3a5ba5adef6140faa))

### Documentation

- Name branches by commit type ([`c240011`](https://github.com/shoaldev/coris/commit/c24001161e32906910358f5ea78600c8690d173f))
- Add CLAUDE.md agent guidance ([`caa313a`](https://github.com/shoaldev/coris/commit/caa313abb28091068b1944d93972a514d0036e21))
- Install steps for unsigned builds ([`5c8d6ef`](https://github.com/shoaldev/coris/commit/5c8d6ef65169aca7780af0dec807d7f41d08683e))
- Centre the readme title, add badges and install notes ([`b026060`](https://github.com/shoaldev/coris/commit/b02606070ae02e7369aea508794f828f1fea430f))

### Build

- **release:** Sign the macOS app ad hoc ([`c2e01d4`](https://github.com/shoaldev/coris/commit/c2e01d41d8e38e6445eff11ff52bb1a3cb088592))

### Miscellaneous

- Update README (#1) ([`0a0dc8d`](https://github.com/shoaldev/coris/commit/0a0dc8d325451d9e886c300f6507213abdeb2d81))
## [0.1.0-alpha.1] - 2026-12-12

### Features

- **ui:** Build the main window shell from the design ([`8ead96e`](https://github.com/shoaldev/coris/commit/8ead96e64316588152190d1e15d70a85b1019281))

### Refactoring

- Rename ADE to Coris ([`15ca675`](https://github.com/shoaldev/coris/commit/15ca675142c49c4c55765265ebe453e80ac65134))
- **ui:** Move shell sizes into theme tokens and plan spec 003 ([`de16b09`](https://github.com/shoaldev/coris/commit/de16b09aef141568477b4c40f3413d0c646b13b4))

### Documentation

- Add commit, branch and release conventions ([`ae4642f`](https://github.com/shoaldev/coris/commit/ae4642f9478ad6b552722dca4469001c30097fed))

### CI

- Check commit messages on pull requests ([`4c58eb3`](https://github.com/shoaldev/coris/commit/4c58eb306bbbef23387e8854c96ac4a8ce670902))
- Build and publish releases on version tags ([`a3b004a`](https://github.com/shoaldev/coris/commit/a3b004a938af70f0c73460cdca429695a36b4bc9))

### Miscellaneous

- Scaffold the ADE workspace ([`e8b3efb`](https://github.com/shoaldev/coris/commit/e8b3efb76e85a92b48ae6207b7148528144e544b))

