# Install Claude Code

Claude Code is Anthropic's coding agent. Coris runs it through its own CLI, `claude`.

## 1. Install the CLI

With Node.js 18 or later:

```sh
npm install -g @anthropic-ai/claude-code
```

Other ways to install are in the [Claude Code documentation](https://docs.claude.com/en/docs/claude-code/setup).

## 2. Sign in

Run `claude` once in a terminal and follow its sign-in steps. Claude Code keeps its own sign-in;
Coris stores no API keys.

## 3. Come back

Coris looks for `claude` on your login `PATH`. It only checks that the file is there and never runs
it to find out. Go back to the welcome screen and the agent reads **Found**.

## If it is not found

Coris reads `PATH` from your login shell (`$SHELL -l`), which does not read `~/.zshrc` or
`~/.bashrc`. Check what it sees:

```sh
$SHELL -l -c 'command -v node npm claude'
```

If something is missing, put the line that adds it to `PATH` in the file your login shell reads:
`~/.zprofile` for zsh, `~/.bash_profile` for bash (or `~/.profile` when there is no
`~/.bash_profile`). For a global npm install, run `npm prefix -g` in your usual terminal and add
its `bin` folder, for example:

```sh
export PATH="$HOME/.npm-global/bin:$PATH"
```

With nvm or fnm, move their setup lines from `~/.zshrc` or `~/.bashrc` to that file instead. Then
quit Coris and open it again.
