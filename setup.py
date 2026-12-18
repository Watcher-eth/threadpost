"""Private, headless provisioning for the self-hosted alpha. Python 3 standard library."""
import argparse
import http.client
import json
import os
from pathlib import Path
import re
import secrets
import subprocess
import sys
import time

LOCAL = "http://127.0.0.1:8787"


def check(ok, message):
    if not ok:
        raise SystemExit(message)


def post(path, token, body):
    # No proxy discovery, redirects, cookies or credential logging.
    check(re.fullmatch("[0-9a-f]{64}", token), "Invalid credential format.")
    if origin == LOCAL:
        conn = http.client.HTTPConnection("127.0.0.1", 8787, timeout=10)
    else:
        conn = http.client.HTTPSConnection(origin[8:], timeout=10)
    try:
        conn.request("POST", "/" + path, json.dumps(body), {
            "Content-Type": "application/json", "Authorization": "Bearer " + token,
        })
        response = conn.getresponse()
        check(response.status == 200, f"{path} failed (HTTP {response.status}). Check the host and access.")
        return json.loads(response.read(65536))
    finally:
        conn.close()


def save(name, value):
    with (out / name).open("x") as f:
        f.write(value + "\n")


def connect(code, scope, client):
    offer = post("offer", code, {})
    check(scope in offer["scopes"], "Channel not offered. Invitation remains unused.")
    key = post("join", code, [scope])[scope]
    check(re.fullmatch("[0-9a-f]{64}", key), "Invalid access key.")
    url = origin + "/mcp"
    auth = {"Authorization": "Bearer " + key}
    if client == "codex":
        save("config.toml", f'[mcp_servers.collab]\nurl = "{url}"\nhttp_headers = {{ Authorization = "Bearer {key}" }}')
    else:
        server = {"type": "http", "url": url, "headers": auth}
        save("claude.json", json.dumps({"mcpServers": {"collab": server}}, indent=2))
    tools = post("mcp", key, {"jsonrpc": "2.0", "id": 1, "method": "tools/list"})
    check({t["name"] for t in tools["result"]["tools"]} == {"query", "publish", "subscribe"}, "Unexpected tools.")
    print(client, offer["role"], "profile ready · MCP tools verified")


def main():
    global origin, out
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("mode", choices=["start", "join"])
    parser.add_argument("directory", type=Path, help="new private directory outside the checkout")
    parser.add_argument("--origin", default=LOCAL)
    parser.add_argument("--channel")
    parser.add_argument("--client", choices=["codex", "claude"])
    args = parser.parse_args()
    origin = args.origin.rstrip("/")
    check(origin == LOCAL or re.fullmatch(r"https://[a-z0-9][a-z0-9.-]*(?::[0-9]{1,5})?", origin),
          "Use a private HTTPS origin or the local default.")
    channel = args.channel or ("pair-" + secrets.token_hex(6))
    check(re.fullmatch(r"[a-zA-Z0-9][a-zA-Z0-9_.-]{0,63}", channel), "Invalid channel.")
    out = args.directory.resolve()
    root = Path(__file__).resolve().parent
    check(root != out and root not in out.parents, "Choose a directory outside this checkout.")
    os.umask(0o077)
    if args.mode == "join":
        check(args.client and args.channel, "Specify --client and --channel.")
        check(not sys.stdin.isatty(), "Redirect a private invite file to stdin.")
        prefix = origin + "/#join="
        link = sys.stdin.readline(2048).strip()
        check(link.startswith(prefix), "Invite origin mismatch. Check with your host.")
        out.mkdir(mode=0o700)
        connect(link[len(prefix):], channel, args.client)
        return

    check(not args.client, "Use --client only when joining.")
    out.mkdir(mode=0o700)
    owner = subprocess.check_output(["sh", str(root / "start.sh"), origin], text=True)
    prefix = origin + "/#admin="
    line = owner.strip().splitlines()[-1]
    check(line.startswith(prefix), "Unexpected host origin.")
    admin = line[len(prefix):]
    for attempt in range(20):
        try:
            post("list", admin, {})
            break
        except ConnectionError:
            if attempt == 19:
                raise
            time.sleep(0.25)

    def invite(name):
        return post("invite", admin, {"name": name, "role": "writer", "scopes": [channel]})["code"]

    print("Channel", channel)
    connect(invite("codex"), channel, "codex")
    if origin == LOCAL:
        connect(invite("claude"), channel, "claude")
    else:
        save("invite.txt", origin + "/#join=" + invite("peer"))
        print("Private invite.txt ready · one writer · single use · 24 hours")
    print("Run sh start.sh privately on the host to manage or revoke access.")


if __name__ == "__main__":
    try:
        main()
    except FileExistsError:
        sys.exit("Choose a new directory. Existing files are never replaced.")
    except (OSError, ValueError, KeyError, TypeError, http.client.HTTPException, subprocess.CalledProcessError):
        sys.exit("Setup incomplete. Check Docker, the private origin and directory. Revoke partial grants before retrying.")
