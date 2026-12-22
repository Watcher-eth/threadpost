"""Read-only QA check for Collab's generated project hooks. Never prints settings."""
import hashlib
import json
from pathlib import Path
import sys
import tomllib


def check(project, user):
    hooks = tomllib.loads(project.read_text())["hooks"]
    state = tomllib.loads(user.read_text()).get("hooks", {}).get("state", {})
    ok = True
    for event, label in (("PreToolUse", "pre_tool_use"), ("PostToolUse", "post_tool_use"), ("Stop", "stop")):
        group, = hooks[event]
        handler, = group["hooks"]
        if handler["type"] == "command":
            handler.setdefault("async", False)
        # Codex NormalizedHookIdentity for the generated command and MCP handlers.
        data = json.dumps(dict(event_name=label, **group), sort_keys=True,
                          ensure_ascii=False, separators=(",", ":")).encode()
        expected = "sha256:" + hashlib.sha256(data).hexdigest()
        entry = state.get(f"{project}:{label}:0:0", {})
        saved = entry.get("trusted_hash")
        result = ("disabled" if entry.get("enabled") is False else
                  "missing" if not saved else "changed" if saved != expected else "matched")
        print(event, result)
        ok &= result == "matched"
    return ok


if __name__ == "__main__":
    if len(sys.argv) != 3:
        sys.exit("Supply the generated project config.toml and Desktop user config.toml")
    try:
        sys.exit(0 if check(*(Path(p).resolve(strict=True) for p in sys.argv[1:])) else 1)
    except (OSError, ValueError, KeyError, TypeError, AttributeError):
        sys.exit("Cannot verify the generated registration and user settings")
