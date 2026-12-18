# Quickstart: check the language server offer

This is a check by hand, on macOS and on Linux, with a network connection. The automated checks are
`cargo test -p coris_lsp` (offer rules, installer, layout, the fake npm/go/node) and
`cargo test -p coris_ui` (the toast states, the menu rows, the Settings card).

## Prepare

1. Move the data folder aside so that nothing is installed yet. On macOS that is
   `~/Library/Application Support/coris`; on Linux, `~/.local/share/coris`. Keep `settings.json`.
2. Hide the machine's Node.js for one run by starting Coris with a `PATH` that lacks it. This
   checks the runtime download.
3. Have two folders: `web-checkout`, a Vite or React app with `src/App.tsx`, and `api-carts`, with
   a `.ts` file.

## 1. The offer (US1)

1. Run `cargo run -p coris`. Open a workspace with `web-checkout` and `api-carts`, both trusted.
   Turn servers on for `web-checkout` only.
2. Open `web-checkout/src/App.tsx`. Within one second, a notification offers TypeScript with
   **Install**. Typing is not slowed down.
3. Press **Install**. The notification reads "Installing TypeScript…", then shows the Node.js
   download in MB, then "Installing packages…".
4. Then it reads "TypeScript installed" and leaves after 3 seconds. Errors and hover work in
   `App.tsx`.
5. Check the data folder. It now has `lsp/runtimes/node/<version>/` and
   `lsp/typescript/<version>/installed.json`, and no `*.part` folder. Nothing was written under
   `web-checkout`.

## 2. One install for every folder (US2)

1. Open a `.ts` file in `api-carts`, whose servers are off. No offer appears and no server starts.
   The status bar menu shows `api-carts` with Start.
2. Turn `api-carts` on. The server starts at once, with no download. You can confirm this with a
   network monitor, or by working offline.
3. Restart Coris. Both folders work, and no offer appears.

## 3. Start for a folder that is off (US1 scenario 4)

1. Delete `lsp/typescript/`. Open `api-carts` with its servers off, then open a `.ts` file.
2. The offer appears. Press **Install**. The notification ends with "TypeScript installed" and
   **Start for api-carts**.
3. Press it. The server starts, and the folder is now on in Settings.

## 4. Closing and failures

1. Open a `.py` file and close the offer with ×. Open another `.py` file: no offer.
2. The status bar menu row reads "Python not installed" with **Install**. Pressing it brings the
   offer back.
3. Go offline and press **Install**. The notification reads "Couldn't install Python" with the
   reason and **Retry**. No `pyright` folder is left in `lsp/`.
4. Quit Coris during an install. At the next start, no `*.part` folder remains.

## 5. Other languages (US3)

1. With the machine's Node.js on `PATH`, install JSON. No `runtimes/node` folder is created for it.
2. HTML and CSS files then start their servers without any offer, because they come in the same
   package.
3. Open a `.yaml` file and check its offer.
4. Open a `.go` file on a machine without Go. The notification says Go must be installed and has
   no Install. With Go installed, Install builds gopls into `lsp/gopls/<version>/`.
5. Open a `.md` file. No offer appears.

## 6. Housekeeping (US4)

1. Settings › Language servers lists each installed package with its version, size and
   "Installed by Coris". A rust-analyzer on `PATH` shows "Found on PATH".
2. Uninstall TypeScript. Its servers stop in every window, `lsp/typescript/` is gone, and opening a
   `.ts` file brings the offer back.
3. Turn Python off everywhere. Opening a `.py` file then shows no offer.
4. Set `"lsp": { "auto_download": false }`. No offer appears for any language, and the rows read
   "<server> is not installed".

## 7. rust-analyzer and taplo (FR-004)

1. With `lsp/rust-analyzer` deleted and none on `PATH`, turn a Rust folder on and open a `.rs` file.
   Nothing downloads until you press **Install** on the offer.
2. A `lsp/rust-analyzer/<version>/` left by `019`, which has no `installed.json`, is still used
   without a download.
