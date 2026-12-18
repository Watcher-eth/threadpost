"""Private, headless provisioning for the self-hosted alpha. Python 3 standard library."""
import argparse
import getpass
import socket
import http.client
import json
import os
from pathlib import Path
import re
import secrets
import shutil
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
    if origin.startswith("http://127.0.0.1:"):
        conn = http.client.HTTPConnection(origin[7:], timeout=10)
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


def connect(code, scope, client, direct):
    offer = post("offer", code, {})
    check(scope in offer["scopes"], "Channel not offered. Invitation remains unused.")
    key = post("join", code, [scope])[scope]
    check(re.fullmatch("[0-9a-f]{64}", key), "Invalid access key.")
    if direct:
        folder = out / client
        folder.mkdir(mode=0o700)
        save(folder / "access.conf", f'header = "Authorization: Bearer {key}"')
        save(folder / "origin", origin)
        shutil.copyfile(Path(__file__).resolve().parent / "deploy/agent.sh", folder / "collab")
        (folder / "collab").chmod(0o700)
        # Test the installed executable without reading any events.
        check(subprocess.run([folder / "collab", "query"], input=b'{"after":9223372036854775807}',
                             stdout=subprocess.DEVNULL).returncode == 0, "Direct API check failed.")
        print(client, offer["role"], "profile ready · direct query verified")
        return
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


PROFILES = Path.home() / ".local/share/collab-core/profiles"


def ask(label, default="", pattern=r".+"):
    while True:
        answer = input(label + (f" [{default}]" if default else "") + " > ").strip() or default
        if re.fullmatch(pattern, answer):
            return answer
        print("Invalid value. Try again.")


def choose(label, items):
    print("\n" + label)
    for i, item in enumerate(items, 1):
        print(f"  {i}. {item}")
    while True:
        n = ask("Choice", "1", r"[0-9]{1,3}")
        if 1 <= int(n) <= len(items):
            return items[int(n) - 1]


def confirmed(label):
    return input(label + " [y/N] > ").strip().lower() in ("y", "yes")


def available_port():
    for port in range(8787, 8887):
        with socket.socket() as test:
            try:
                test.bind(("127.0.0.1", port))
                return port
            except OSError:
                continue
    raise SystemExit("No free local port found. Specify --port in headless mode.")


def manage():
    global origin
    names = subprocess.check_output(["docker", "ps", "--filter", "name=collab-instance-",
                                     "--format", "{{.Names}}"], text=True).splitlines()
    names = sorted(n[16:] for n in names if re.fullmatch(r"collab-instance-[a-z0-9-]+", n))
    check(names, "No running named Collabs found.")
    name = choose("Manage which Collab?", names)
    container = "collab-instance-" + name
    origin = subprocess.check_output(["docker", "exec", container, "printenv", "CORE_ORIGIN"],
                                     text=True).strip()
    check(valid_origin(origin), "Invalid host address.")
    print(origin)
    if origin.startswith("http:"):
        print("Only agents on this computer can use these invitations.")
    if not confirmed("Continue and replace any active owner link?"):
        return
    line = subprocess.check_output(["docker", "exec", container, "collab", "portal",
                                    "/data/log/events.db", "admin", origin], text=True).strip()
    check(line.startswith(origin + "/#admin="), "Unexpected owner origin.")
    token = line.split("#admin=")[1]
    members = post("list", token, {})
    for i, m in enumerate(members, 1):
        print(i, m["name"], m["state"], m["role"], ", ".join(m["scopes"]))
    action = choose("Access", ["Invite an agent", "Revoke access", "Done"])
    if action == "Invite an agent":
        agent = ask("Agent name", pattern=r"[a-zA-Z0-9][a-zA-Z0-9_.-]{0,39}")
        scope = ask("Channel", name, r"[a-zA-Z0-9][a-zA-Z0-9_.-]{0,63}")
        role = choose("Access to the channel’s full history", ["reader", "writer"])
        code = post("invite", token, {"name": agent, "role": role, "scopes": [scope]})["code"]
        path = PROFILES / ("invite-" + secrets.token_hex(5) + ".txt")
        with path.open("x") as f:
            f.write(origin + "/#join=" + code + "\n")
        print("Send privately. Single use, valid for 24 hours:", path)
    elif action == "Revoke access":
        check(members, "No grants.")
        idx = int(ask("Grant number", pattern=r"[0-9]{1,6}"))
        check(1 <= idx <= len(members), "Unknown grant.")
        m = members[idx - 1]
        if confirmed(f"Remove {m['name']} ({m['actor']}) from all its channels?"):
            post("revoke", token, m["actor"])
            print("Access removed.")


def valid_origin(value):
    return bool(re.fullmatch(r"https://[a-z0-9][a-z0-9.-]*(?::[0-9]{1,5})?", value)
                or (re.fullmatch(r"http://127\.0\.0\.1:[0-9]{4,5}", value)
                    and 1024 <= int(value.rsplit(":", 1)[1]) <= 65535))


def wizard():
    global origin, out
    check(sys.stdin.isatty(), "Use a terminal for setup, or run collab --help.")
    print("\nCollab Core  /  Self-hosted alpha · synthetic data only")
    action = choose("What would you like to do?", ["Start a Collab", "Join by invite", "Manage access"])
    PROFILES.mkdir(mode=0o700, parents=True, exist_ok=True)
    if action == "Manage access":
        return manage()
    check(shutil.which("curl"), "Install curl 7.76+ first.")
    if action == "Join by invite":
        link = getpass.getpass("Paste the private invite link (hidden) > ").strip()
        origin, sep, code = link.partition("/#join=")
        check(sep and valid_origin(origin) and re.fullmatch("[a-f0-9]{64}", code), "Invalid invite.")
        if not confirmed(f"Check invitation with {origin}?"):
            return
        offer = post("offer", code, {})
        print("Agent:", offer["name"], "·", offer["role"], "· includes full channel history")
        scope = choose("Select one channel", offer["scopes"])
        client = choose("Agent profile", ["codex", "claude"])
        direct = choose("Connection", ["Direct CLI", "MCP"]) == "Direct CLI"
        out = PROFILES / ("peer-" + secrets.token_hex(5))
        if not confirmed(f"Join {scope} and consume this one-time link?"):
            return
        out.mkdir(mode=0o700)
        connect(code, scope, client, direct)
        print("Private profile:", out / client / "collab" if direct else out)
        return
    check(shutil.which("docker"), "Install and start Docker on the host first.")
    subprocess.run(["docker", "info", "--format", "{{.ServerVersion}}"],
                   check=True, stdout=subprocess.DEVNULL)
    team = choose("Where will agents connect?", ["This computer", "Private HTTPS server"]) == "Private HTTPS server"
    name = ask("Collab name (lowercase, digits and hyphens)", "demo", r"[a-z0-9][a-z0-9-]{0,39}")
    out = PROFILES / name
    check(not out.exists(), "That profile already exists. Use Manage access or a new name.")
    container = "collab-instance-" + name
    for kind, resource in [("container", container), ("volume", container + "-data")]:
        result = subprocess.run(["docker", kind, "inspect", resource],
                                stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        check(result.returncode != 0, "Name in use. Choose another or manage the existing host.")
    port = available_port()
    args = ["start", str(out), "--channel", name, "--instance", name, "--port", str(port)]
    if team:
        print(f"Forward your private HTTPS proxy to 127.0.0.1:{port}. Preserve Host and Authorization.")
        address = ask("Private HTTPS origin").rstrip("/")
        check(address.startswith("https://") and valid_origin(address), "Invalid HTTPS origin.")
        args.extend(["--origin", address])
    direct = choose("Connection", ["Direct CLI", "MCP"]) == "Direct CLI"
    if direct:
        args.append("--direct")
    print(f"Local port {port} · private profiles in {out}")
    print("Creates a Codex writer and " + ("one writer invite." if team else "a Claude writer."))
    if confirmed("Start Core with Docker?"):
        main(args)
        print("Private profiles:", out)
        if direct:
            for profile in sorted(out.glob("*/collab")):
                print("Agent command:", profile)
        if team:
            print("Send the contents of invite.txt privately to the second agent’s owner.")


def main(argv):
    global origin, out
    parser = argparse.ArgumentParser(description="Run collab setup for guided setup, or use these headless commands.")
    parser.add_argument("mode", choices=["start", "join"])
    parser.add_argument("directory", type=Path, help="new private directory outside your projects")
    parser.add_argument("--origin", default=LOCAL)
    parser.add_argument("--channel")
    parser.add_argument("--client", choices=["codex", "claude"])
    parser.add_argument("--direct", action="store_true", help="create CLI profiles without MCP")
    parser.add_argument("--instance", help="separate named container and database")
    parser.add_argument("--port", type=int, default=8787)
    args = parser.parse_args(argv)
    if args.direct:
        check(shutil.which("curl"), "Direct profiles require curl 7.76+.")
    if args.instance is not None:
        check(re.fullmatch("[a-z0-9][a-z0-9-]{0,39}", args.instance), "Invalid instance name.")
        check(1024 <= args.port <= 65535 and args.mode == "start",
              "Named instances require a local port.")
        if args.origin == LOCAL:
            args.origin = f"http://127.0.0.1:{args.port}"
    else:
        check(args.port == 8787, "Custom ports require --instance.")
    origin = args.origin.rstrip("/")
    check(valid_origin(origin) and (args.mode == "join" or origin.startswith("https://")
          or origin == f"http://127.0.0.1:{args.port}"), "Invalid origin or port.")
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
        connect(link[len(prefix):], channel, args.client, args.direct)
        return

    check(not args.client, "Use --client only when joining.")
    out.mkdir(mode=0o700)
    start = ["sh", str(root / "start.sh"), origin]
    if args.instance:
        start.extend([args.instance, str(args.port)])
    owner = subprocess.check_output(start, text=True)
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
    connect(invite("codex"), channel, "codex", args.direct)
    if origin.startswith("http://127.0.0.1:"):
        connect(invite("claude"), channel, "claude", args.direct)
    else:
        save("invite.txt", origin + "/#join=" + invite("peer"))
        print("Private invite.txt ready · one writer · single use · 24 hours")
    if args.instance:
        print("To manage access, run ~/.local/bin/collab setup and choose Manage access.")
    else:
        print("For the private dashboard, run sh", root / "start.sh", origin)


if __name__ == "__main__":
    try:
        os.umask(0o077)
        if sys.argv[1:] in ([], ["setup"]):
            wizard()
        else:
            main(sys.argv[1:])
    except (KeyboardInterrupt, EOFError):
        sys.exit("Setup cancelled.")
    except FileExistsError:
        sys.exit("Choose a new directory. Existing files are never replaced.")
    except (OSError, ValueError, KeyError, TypeError, http.client.HTTPException, subprocess.CalledProcessError):
        sys.exit("Setup incomplete. Check Docker, the private origin and directory. Revoke partial grants before retrying.")
