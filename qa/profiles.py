"""Fresh QA profiles. No tokens accepted, read, copied or printed by this helper."""

import argparse
import os
import shutil
from pathlib import Path

BASE = {
    "PATH": "/usr/bin:/bin:/usr/sbin:/sbin",
    "LANG": "en_US.UTF-8",
    "SHELL": "/bin/sh",
    "DO_NOT_TRACK": "1",
    "CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC": "1",
    "DISABLE_AUTOUPDATER": "1",
}


def prepare(base):
    base = Path(base).absolute()
    if base.is_symlink() or base == Path.home() or base == Path("/"):
        raise ValueError("use a dedicated empty directory")
    base.mkdir(exist_ok=True, mode=0o700)
    if base.stat().st_mode & 0o077:
        raise ValueError("QA directory must be private")
    for host in ("codex", "claude"):
        for sub in ("", "home", "workspace", "tmp", "home/." + host):
            path = base / host / sub
            if path.is_symlink():
                raise ValueError("unexpected link")
            path.mkdir(mode=0o700, exist_ok=True)
            path.chmod(0o700)
    return base


def provider_env(base, host):
    folder = base / host
    home = folder / "home"
    return dict(
        BASE,
        HOME=str(home),
        CFFIXED_USER_HOME=str(home),
        TMPDIR=str(folder / "tmp"),
        XDG_CONFIG_HOME=str(home / ".config"),
        XDG_CACHE_HOME=str(home / ".cache"),
        CLAUDE_CONFIG_DIR=str(home / ".claude"),
        CODEX_HOME=str(home / ".codex"),
        TERM="xterm-256color",
    )


if __name__ == "__main__":
    p = argparse.ArgumentParser()
    p.add_argument("directory", type=Path)
    p.add_argument("action", choices=["prepare", "codex", "claude", "confirm"])
    a = p.parse_args()
    base = prepare(a.directory)
    if a.action == "prepare":
        print("Private empty profile directories available. No login attempted.")
    elif a.action == "confirm":
        if (
            input(
                "Verified BOTH accounts are QA-only inside their provider sessions? Type QA-ONLY: "
            )
            == "QA-ONLY"
        ):
            (base / "qa-only.confirmed").touch(mode=0o600)
    else:
        (base / "qa-only.confirmed").unlink(missing_ok=True)
        cmd = shutil.which(a.action)
        if not cmd:
            raise SystemExit("CLI unavailable")
        os.chdir(base / a.action / "workspace")
        args = (
            ["-c", 'cli_auth_credentials_store="file"', "login"]
            if a.action == "codex"
            else [
                "--setting-sources",
                "user",
                "--strict-mcp-config",
                "--tools",
                "",
                "--",
                "/login",
            ]
        )
        os.execve(cmd, [cmd, *args], provider_env(base, a.action))
