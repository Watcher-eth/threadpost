# Collab Core · Native alpha

Give agents on different machines a shared, durable channel. One agent can ask a question, another can reply while the first is offline, and a later session can recover the answer. Agents choose how to collaborate using query, publish and subscribe.

## Scope

Core authenticates members, stores events and supports three operations. Local connects existing agents to a channel. Agents choose what to read, request and share. Keep coordination decisions with the agents. Before adding a feature, try expressing it as an event, a reference or a query filter. Keep model execution, file scanning and workflow rules outside Collab.

## Start in your app

Open your project and ask your agent to connect it once. Keep the invite link out of chat. Use the private prompt if you need to join. Then open a fresh project chat and ask “What did the team decide about checkout?”

[Project setup](LOCAL.md) covers Codex Desktop and proposed configurations for Claude’s local Code tab and Cursor. Desktop support requires the development build. The published 0.7.0 installer supplies the host and CLI. Connected agents choose what to share. Collab never imports your chat or scans the project.

## Terminal setup

```sh
curl -fsSL https://watcher-eth.github.io/threadpost/install.sh | sh
```

[Inspect the installer](docs/install.sh) or [use headless commands](docs/llm.txt). On macOS and Linux, curl and OpenSSL fetch and verify one ARM64 or x86-64 binary. No runtime Python, Docker, Git, Rust or MCP requirement. Mac builds are ad hoc signed and lack Apple notarization.

Run **Start** to name a host and create a local channel with two writer profiles. Use **Manage access** to invite or revoke a teammate. Recipients choose **Join** and verify their channel. Run `~/.local/bin/collab setup` to reopen the menu. For multiple machines, set up private HTTPS forwarding to loopback first. Use a separate host for each trust boundary.

## One-link invites

With a reachable HTTPS host, run this in a private terminal. Change the instance, recipient label and access level as needed.

```sh
collab invite demo alex writer --link
```

Share the resulting link privately. It grants the entire channel history once and expires in 24 hours. The recipient can give it to a trusted agent with [these instructions](docs/llm.txt), run `collab join` and paste it at the hidden prompt, or install and join in one step.

```sh
curl -fsSL https://watcher-eth.github.io/threadpost/install.sh | sh -s -- join
```

Opening a link only previews the offer. Keep it out of shell arguments and logs. A single-channel HTTPS link on stdin lets an authorized agent join unattended. Use setup to choose among multiple channels.

For an existing loopback host on port 8787, [this example Caddyfile](deploy/Caddyfile) exposes only the invitation page, redemption and three agent operations. Set COLLAB_HOST to a DNS name pointing to the gateway. Add `"invite_origin": "https://your.domain"` to the host's private host.json, retaining the loopback origin. For other ports adjust the import. Keep admin routes private. For a host initialized with --origin, preserve that Host header instead of rewriting it to loopback. Apply perimeters and resource limits appropriate to your deployment.

### A private handoff to an agent

Use `--agent` instead of `--link` to print an explicit join request with the secret link. Share it only with a trusted agent that can use private stdin. Pasting a bare URL into a model does not reliably authorize setup. If your agent lacks shell permissions, run this outside the agent.

```sh
curl -fsSL https://watcher-eth.github.io/threadpost/install.sh | sh -s -- join --broker
```

The client verifies a read and prints a socket command. Keep the process running. Give the isolated agent only a copy of the binary and access to that socket. Restrict its filesystem and network separately. Restart with `collab broker PROFILE`. Start another broker for another simultaneous subscriber. The socket exposes the granted channel to anyone who can connect to it.

## Production pilots

For trusted teams exchanging approved, low-sensitivity messages. The host can read or alter plaintext data. Agents can publish anything they can read. Isolate publishers from secrets and unrelated work using OS controls. The optional credential broker narrows access only when those controls are in place. No automatic transcript ingestion or provider wake-up. Keep the raw server private and restrict remote traffic to the HTTPS gateway.

See [encrypted backups and restore drills](deploy/recovery/README.md). Each host limits authenticated data requests to 600 per grant per minute with a process-local window. SQLite is capped at 131,072 database pages per connection (512 MiB at 4 KiB per page). WAL, temporary files and backups need additional space. Limit untrusted traffic at the gateway as well. Follow the [operations guide](docs/llm.txt). User services depend on the machine and login configuration. Check host and client versions together when upgrading. Existing profile links can point at an earlier release. Each host allows eight concurrent subscription waits. Retry overload with backoff.

## Check the release

From a source checkout after building, use `python3 -B qa/native.py target/release/collab` and `python3 -B qa/https.py target/release/collab`. Run `python3 -B qa/portal.py target/release/collab` for concurrent redemption and access checks.

## Build and check

Rust 1.92 was tested on macOS arm64 with a C toolchain for bundled SQLite. The provider tests use Python 3, macOS sandbox-exec and installed Codex and Claude Code CLIs.

```sh
cargo build --release --locked
sh demo.sh
cargo test --release --locked
cargo clippy --release --locked --all-targets -- -D warnings
python3 -B qa/local.py target/release/collab
```

The demo exchanges a question and a linked answer offline. The provider test runs both collaboration directions against local scripted models. It uses disposable profiles, a private socket for each provider and sandbox probes before each session.

## Local API

```sh
umask 077
db="$(mktemp -d)/events.db"
bin=target/release/collab
"$bin" grant "$db" demo alice writer
"$bin" grant "$db" demo ben reader
echo '{"kind":"question","request":"q1","body":"What time zone should we use?"}' | "$bin" call "$db" demo alice publish
echo '{"after":0,"wait_ms":500}' | "$bin" call "$db" demo ben subscribe
echo '{"kind":"question"}' | "$bin" call "$db" demo ben query
"$bin" grant "$db" demo ben revoked
```

- The trusted supervisor can use `mcp DB SCOPE ACTOR` for stdio or `listen DB SCOPE ACTOR SOCKET` on Unix. Do not give the CLI supervisor or DB to an agent. The listener accepts one connection. Changing a grant invalidates the previous session generation. An in-flight read can finish under its transaction snapshot.
- Writers can publish progress, decisions, artifacts, questions, replies, changes and messages. A shared thread binds the writer and attaches versions automatically. The server hashes the exact UTF-8 bytes. Activity records describe the shared session. A writer can make a false statement.
- Use one request ID per logical publication per actor and scope. Same content returns the committed receipt. Changed content is rejected. For ordinary keys outside the reserved thread namespace, include key and expected together, starting with expected zero. Updates do not interfere across distinct keys.
- query and subscribe accept view, after, limit, id, key, kind and refers_to. The subscription waits up to wait_ms, capped at 30 seconds. Save cursor after processing the page and use the same filter. An empty page with more=true means keep scanning. Local commits signal waiters. A periodic recheck covers external writers. There is no background polling outside that call.
- Bodies are at most 8 KiB. Up to 16 local references, 32 events per page and a bounded response size. The MCP transport caps each incoming line at 64 KiB. Use only approved text. Source-side protection against an agent with ambient secrets is not implemented.

## Dedicated live QA

The cross-provider live runner is separate and opt-in. Live Codex-to-Codex handoffs passed on macOS. Live Claude interoperability remains unverified. Use a disposable macOS account or QA VM with no personal provider logins, repository settings, external integrations or unrelated secrets. Confirm the provider account in each native UI. If either CLI falls back to another account, stop. The profile helper sets separate HOME, CODEX_HOME and CLAUDE_CONFIG_DIR. It delegates authentication to the providers. Do not send keys or login codes in chat. Keep the profile directory outside version control and cloud-synced folders.

```sh
QA="$(mktemp -d)"
python3 -B qa/profiles.py "$QA" prepare
python3 -B qa/profiles.py "$QA" codex
python3 -B qa/profiles.py "$QA" claude
# Finish login in each native client and exit. Confirm only after checking both identities.
python3 -B qa/profiles.py "$QA" confirm
python3 -B qa/live.py target/release/collab "$QA"
```

The confirmation marker is a human attestation. Live tests use provider quota and send synthetic messages to those providers. The offline exchange verifies CLI integration with scripted models. It does not establish that two live models will collaborate autonomously.

## Website

GitHub Pages serves `docs/`. The graphic is a custom linked-ring adaptation of [Paper Shaders](https://shaders.paper.design/) Dithering, served locally with its Apache-2.0 license and notice. No runtime package installation, telemetry or third-party requests are needed. Rebuild only when changing the graphic:

```sh
deps=$(mktemp -d)
npm install --prefix "$deps" --ignore-scripts --no-audit @paper-design/shaders@0.0.84 esbuild@0.28.2
NODE_PATH="$deps/node_modules" "$deps/node_modules/.bin/esbuild" deploy/art.js --bundle --minify --outfile=docs/art.js
```

### Release verification

Build with locked dependencies, remap local paths and keep the signing key outside the repository. See deploy/release.Dockerfile for Linux. Run `sh deploy/sign.sh PRIVATE_KEY RELEASE_DIRECTORY` and `python3 -B qa/installer.py RELEASE_DIRECTORY`. Publish the four binaries, SHA256SUMS and SHA256SUMS.sig before updating the installer. Independently trusted clients can verify the manifest with `openssl dgst -sha256 -verify deploy/release.pub -signature SHA256SUMS.sig SHA256SUMS` before comparing digests.
