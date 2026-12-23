#!/usr/bin/env python3
"""Records what an ACP adapter and Coris say to each other (073 R11).

    record.py record <raw> <adapter> [args...]
    record.py clean <raw> <out.jsonl> <folder>

`record` stands between the two and keeps every line, outside the repository.
`clean` writes one JSON object a line, {"from": "client" | "agent",
"message": ...}, without accounts, tokens, ids and home paths.
`tests/acp_versions.rs` runs both (test `record`) and plays the files back.
Look through a new recording before committing it.
"""

import getpass
import json
import os
import re
import subprocess
import sys
import threading

EMAIL = re.compile(r"[\w.+-]+@[\w-]+(?:\.[\w-]+)+")
ID = re.compile(
    r"\b(?:[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}|(?:toolu|msg)_\w{10,}|a[0-9a-f]{16})\b"
)
# How much of the plan is used.
USE = {"_claude/rateLimit", "quota", "cost"}
# About the user's account and setup, and of no use to the comparison.
DROPPED = {"auth/status_update", "_auth/status_update", "_claude/sdkMessage", "quota/status_update"}
SECRET = re.compile(r"\b(?:sk|ghp|gho|xox[bp]|AKIA)[-_A-Za-z0-9]{12,}|Bearer\s+\S+|eyJ[\w-]{20,}")


def without_use(value):
    if isinstance(value, dict):
        return {k: without_use(v) for k, v in value.items() if k not in USE}
    return [without_use(v) for v in value] if isinstance(value, list) else value


def clean(entries, folder):
    ids = {}
    asked = {}
    out = []
    for source, message in entries:
        method = message.get("method")
        if method in DROPPED:
            continue
        if source == "client" and method:
            asked[json.dumps(message.get("id"))] = method
        answered = asked.get(json.dumps(message.get("id"))) if not method else None
        if source == "agent" and answered == "quota/status" and "result" in message:
            message["result"] = {"pools": []}
        if source == "agent" and answered == "initialize" and "result" in message:
            message["result"]["_meta"] = {
                k: v for k, v in (message["result"].get("_meta") or {}).items() if k == "steering"
            }
        # What the agent can do is a `quota` too; that one stays.
        if answered != "initialize":
            message = without_use(message)
        # The user's own commands and skills.
        for holder in (message.get("result"), (message.get("params") or {}).get("update")):
            if isinstance(holder, dict) and "availableCommands" in holder:
                holder["availableCommands"] = []
        out.append({"from": source, "message": message})
    text = "\n".join(json.dumps(e, ensure_ascii=False) for e in out)
    for path in (os.path.realpath(folder), folder):
        text = text.replace(path, "/work")
    # Claude Code names a project's folder by its path.
    text = text.replace(re.sub(r"[^A-Za-z0-9]", "-", os.path.realpath(folder)), "-work")
    text = text.replace(os.path.expanduser("~"), "/home/user")
    text = re.sub(rf"\b{re.escape(getpass.getuser())}\b", "user", text)
    text = EMAIL.sub("user@example.com", text)
    text = ID.sub(lambda m: ids.setdefault(m[0], f"id-{len(ids) + 1}"), text)
    return SECRET.sub("<secret>", text) + "\n"


def record(raw, command):
    agent = subprocess.Popen(command, stdin=subprocess.PIPE, stdout=subprocess.PIPE)
    lock = threading.Lock()
    # Line by line: Coris may stop this at any time.
    out = open(raw, "w", encoding="utf-8", buffering=1)

    def note(source, line):
        try:
            message = json.loads(line)
        except ValueError:
            return
        with lock:
            out.write(json.dumps([source, message]) + "\n")

    def up():
        for line in sys.stdin.buffer:
            note("client", line)
            agent.stdin.write(line)
            agent.stdin.flush()
        agent.stdin.close()

    threading.Thread(target=up, daemon=True).start()
    for line in agent.stdout:
        note("agent", line)
        sys.stdout.buffer.write(line)
        sys.stdout.buffer.flush()


if sys.argv[1] == "clean":
    _, _, raw, out, folder = sys.argv
    with open(raw, encoding="utf-8") as f:
        text = clean([json.loads(line) for line in f], folder)
    with open(out, "w", encoding="utf-8") as f:
        f.write(text)
else:
    record(sys.argv[2], sys.argv[3:])
