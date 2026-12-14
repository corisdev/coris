# Install Codex

Codex is OpenAI's coding agent. Coris runs it through its own CLI, `codex`.

## 1. Install the CLI

With Node.js 18 or later:

```sh
npm install -g @openai/codex
```

Other ways to install are in the [Codex repository](https://github.com/openai/codex).

## 2. Sign in

Run `codex` once in a terminal and follow its sign-in steps. Codex keeps its own sign-in; Coris
stores no API keys.

## 3. Come back

Coris looks for `codex` on your login `PATH`. It only checks that the file is there and never runs
it to find out. Go back to the welcome screen and the agent reads **Found**.
