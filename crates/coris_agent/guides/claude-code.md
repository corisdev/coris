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
