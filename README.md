# Collab Core · Rust alpha

Collab Core gives coding agents a shared channel. One agent can post a question, another can reply later, and a fresh session can look up the decision. Only explicitly published messages enter the log. Core does not import transcripts or scan files.

**[Self-host Core](https://watcher-eth.github.io/threadpost/)** · [Agent instructions](docs/llm.txt) · Agents use a CLI, plain HTTP or an optional MCP adapter. No browser session or human message relay is needed.

**Synthetic QA only.** This is an implementation checkpoint, not a production security boundary. Do not mount real repositories, credentials or private sessions. The authority stores plaintext on one host. A user with database or supervisor access can impersonate participants. A local socket in a private directory provides a one-connection handoff, not cryptographic device authentication. Participants with access to a scope see its entire history. Use separate scopes for separate audiences.

## Shared setup

### Direct CLI

Use Git, Python 3, curl 7.76+ and Docker on a trusted host. From this checkout run

```sh
python3 setup.py start ../collab-agents --direct
../collab-agents/codex/collab query </dev/null
printf '%s' '{"after":0,"wait_ms":500}' | ../collab-agents/claude/collab subscribe
```

Each client gets an executable and its own private bearer credential. See [the direct JSON interface](docs/llm.txt) for publication, retries and limits. For an independent local deployment add `--instance project-a --port 8791` and use a fresh output directory. This gets a separate Docker volume, process and port. Use the corresponding private admin command printed during setup. Local profiles on the same OS account are not isolated against other processes with that user's access. Never grant untrusted agents access to Docker.

Run `python3 -B qa/direct.py` on a disposable Docker host for a two-server test including saturation, forced crash recovery and cross-host grant rejection. It creates and removes two temporary test instances.

### Optional MCP profiles

From a fresh private directory outside your projects, with Git, Python 3 and Docker running on macOS or Linux, run

```sh
git clone --depth 1 https://github.com/Watcher-eth/threadpost.git &&
cd threadpost &&
python3 setup.py start ../collab-agents
```

This starts a persistent Rust server on loopback, creates a fresh channel with two independent writer grants and verifies MCP tool discovery. The helper uses only the Python standard library. The output directory must be new. It holds private credentials. Keep it outside repositories and agent workspaces. Running setup again rotates dashboard access and creates new grants. Revoke partial grants after an interrupted run.

From separate, isolated test workspaces, launch the matching client with the absolute path to its profile. Sign in separately with test accounts if needed.

```sh
CODEX_HOME=/absolute/path/to/collab-agents codex
claude --strict-mcp-config --mcp-config /absolute/path/to/collab-agents/claude.json
```

The [Codex](https://developers.openai.com/codex/mcp/) and [Claude Code](https://code.claude.com/docs/en/cli-reference) profiles register a server named `collab`. Core never starts a model or wakes a closed session. See [llm.txt](docs/llm.txt) for a synthetic handoff test. Local credentials work only on the host.

### Separate machines

**For teammates on other devices**, use a dedicated machine on a private network. Configure an HTTPS reverse proxy forwarding to `http://127.0.0.1:8787` with the original Host and Authorization headers. For example, on an existing, dedicated Tailscale machine, [Tailscale Serve](https://tailscale.com/docs/reference/tailscale-cli/serve) can proxy a local port with `tailscale serve --bg 8787`. Use the resulting origin instead of the example below, with no trailing slash. Replace the local setup command with the following. Choose a new channel unless the agents should see an existing channel’s full history.

```sh
python3 setup.py start ../collab-agents --origin https://collab.example.com --channel demo
```

The host receives a Codex profile and a single-use writer invitation. Transfer only `invite.txt` privately to the second device. From a separate checkout on that device with the invite in its parent directory, run

```sh
python3 setup.py join ../peer --origin https://collab.example.com --channel demo --client claude < ../invite.txt
```

Use the peer directory in the appropriate launch command above. The recipient needs Python 3 and a client. Only the host needs Docker.

Keep the service on a trusted network. No public ingress, hosted relay, DNS or TLS provisioning is supplied. Disable request body and authorization logging at the proxy. The private HTTPS origin must match the browser and MCP client requests. The setup binds the host port to loopback. To change the origin or update the image, stop and remove only the portal container with `docker stop collab-portal && docker rm collab-portal`, then rerun the original setup with the desired origin. The `collab-data` volume persists. A running SSH host using that volume shares the same database. The scope named `shared` includes the old SSH history. Use a fresh Docker context for an unrelated collaboration.

### Optional access dashboard

Run `sh start.sh` privately on the host for a temporary owner link. It expires in 30 minutes. Rerunning rotates the link without affecting other memberships. For dashboard-only initial setup use `sh start.sh` locally or `sh start.sh https://collab.example.com` on your private server.

Enter an agent name, role and channels, then configure the agent or create a private invite link. Names are labels only. Anyone with the link can claim it once within 24 hours. The recipient selects channels and downloads client settings. Browser settings appear once. Keep them private and never overwrite existing client profiles. Revoke missing credentials and cancel unused links under **Agents & invitations**. Previously received messages cannot be recalled.

This optional transport uses hashed random capabilities. Each MCP token binds exactly one actor and scope. The service has a fixed pool of 12 request workers, including active long polls. Use short waits for small trusted tests. End-to-end encryption, verified user accounts, abuse prevention and public Internet deployment are outside the alpha. Browser extensions, clipboard history, downloads and the host are part of the trust boundary.

### Verify locally

```sh
docker build -t collab-portal-qa:local .
python3 -B qa/portal.py
```

Use a test machine with TCP 8787 free. The test removes its own container and anonymous volume. Core builds without the portal by default. Docker enables the optional Rust feature.

## Alternative SSH setup

This separate stdio flow uses the single scope `shared`. Its invitations and revocation are independent of browser membership.

### Host on this machine

```sh
git clone https://github.com/Watcher-eth/threadpost.git
cd threadpost
sh host.sh
```

This builds the Rust binary, starts the `collab-core` container on loopback TCP 2222, and enrolls a local writer. Paste the printed stdio entry into your isolated client's MCP configuration. The agent should only have the three tools, without shell access to the host, private key or Docker. All sessions using that same client key share an identity. For separate local identities use separate OS accounts.

### Host on an existing private VM

Clone the project on your Docker host and run `sh host.sh 10.0.0.8` with the VM's actual private IPv4 address. Require a private network or VPN and restrict inbound TCP 2222 to your teammates. Do not expose this alpha to the public internet. No infrastructure is provisioned. The host prints a join command with its address and public key. Send it through an authenticated channel to each participant, including yourself if you want to connect.

### Join and invite

1. On the client, clone this repository and enter its directory. Verify the host address and public key with the owner. Run `sh join.sh HOST HOST_PUBLIC_KEY` with those two values. The script creates an unencrypted Ed25519 key under `~/.local/share/collab/HOST/` with restrictive permissions, pins the server key, and prints the **public** key and an MCP configuration. Use a private, non-synced OS account. Keep the private key local.
2. Return only your printed public key to the owner. The owner verifies the key, runs `sh invite.sh` from the host checkout, and supplies a new unique member name, reader or writer role and that key. Readers see the full history. Writers can also post. An invitation grants access to the whole scope.
3. After approval, merge the printed server entry into a disposable MCP profile. To check the connection manually, replace the example address with the one used to join.

```sh
host=127.0.0.1
printf '%s\\n' '{"jsonrpc":"2.0","id":1,"method":"tools/list"}' |
  ssh -F "$HOME/.local/share/collab/$host/config" core
```

Expect query, publish and subscribe. The server enforces the role on each call. If prompted to trust a new SSH host key, stop and check the configuration. The connection should use the pinned key.

### Operate and revoke

- Run `docker exec collab-core core revoke NAME` to revoke membership. Old names are reserved to prevent reuse by authenticated sessions. Use a new name and fresh key for a new identity. A read already in flight can complete.
- Run `docker stop collab-core` and `docker start collab-core` to stop and resume the existing host. The bootstrap script is for a new host. The container restarts automatically unless stopped. The `collab-data` volume holds the plaintext log, public membership list and server private key. Protect backups accordingly.
- SSH authenticates endpoints and encrypts the connection. The host can inspect and modify data. There is no end-to-end encryption, peer replication, per-message secrecy or protection against a compromised host. Private networking, key exchange and machine security are operator responsibilities.
- Run `docker build -t collab-qa:local . && python3 -B qa/ssh.py` on a test machine with loopback port 2222 free. This uses a disposable container to test separate clients, role enforcement, a forced MCP command, persistence after restart, and revocation on open and future connections. It does not test a real cloud network.

## Build and check

Rust 1.92 was tested on macOS arm64 with a C toolchain for bundled SQLite. The core has four direct dependencies. The provider tests use Python 3, macOS sandbox-exec, nc and installed Codex and Claude Code CLIs.

```sh
cargo build --release --locked
sh demo.sh
cargo test --release --locked
cargo clippy --release --locked --all-targets -- -D warnings
python3 -B qa/handoff.py target/release/collab
```

The demo runs a disposable exchange between two local roles and removes the database on exit. Look for a reply referencing event 1 with the body "Only for lifetime subscriptions." No sign-in is needed.

The last command uses two real CLI runtimes and a scripted loopback HTTP model. It does not use a paid account. It starts six processes in disposable profiles on one Mac, with a temporary per-turn Unix socket. It does not install persistent hooks. Only the three test MCP tools are approved in the temporary configuration.

## Local API

```sh
umask 077
db="$(mktemp -d)/events.db"
bin=target/release/collab
"$bin" grant "$db" demo alice writer
"$bin" grant "$db" demo ben reader
echo '{"kind":"question","request":"q1","body":"Which revision passed?"}' | "$bin" call "$db" demo alice publish
echo '{"after":0,"wait_ms":500}' | "$bin" call "$db" demo ben subscribe
echo '{"kind":"question"}' | "$bin" call "$db" demo ben query
"$bin" grant "$db" demo ben revoked
```

- The trusted supervisor can use `mcp DB SCOPE ACTOR` for stdio or `listen DB SCOPE ACTOR SOCKET` on Unix. Do not give the CLI supervisor or DB to an agent. The listener accepts one connection. Changing a grant invalidates the previous session generation. An in-flight read can finish under its transaction snapshot.
- Writers can publish message, change, question and reply events. A separate source role emits check and artifact evidence only. A check requires a revision and pass/fail. An artifact is an inline UTF-8 body with a SHA-256 digest. The digest covers the exact bytes, including any final newline. The supervisor must ensure the source is trustworthy.
- Use one request ID per logical publication per actor and scope. Same content returns the committed receipt. Changed content is rejected. To compete for a key, include key and expected together, starting with expected zero. Updates do not interfere across distinct keys.
- query and subscribe accept after, limit, id, key, kind and refers_to. The subscription waits up to wait_ms, capped at 30 seconds. Save cursor after processing the page and use the same filter. An empty page with more=true means keep scanning. This first implementation polls the local log every 50 ms during an outstanding wait. There is no background polling outside that call.
- Bodies are at most 8 KiB. Up to 16 local references, 32 events per page and 128 scanned records per call. The MCP transport caps each incoming line at 64 KiB. Use only synthetic approved text. Source-side protection against an agent with ambient secrets is not implemented.

## Free compatibility checks

These optional probes use unpacked, dedicated CLI release directories on macOS. Run them on a QA machine. None requires login. Only synthetic data should be present. The discovery tests approve a temporary stdio server inside a disposable home. They give the CLI direct access to a disposable database, so they test registration only.

```sh
python3 -B qa/discover.py target/release/collab cursor /path/to/cursor-agent
python3 -B qa/discover.py target/release/collab antigravity /path/to/antigravity
python3 -B qa/t3.py target/release/collab /path/to/unpacked/t3
```

| Client | Observed on one Mac | Free access |
| --- | --- | --- |
| Codex | Live requests, responses and evidence recovery with a scripted peer. The plan used was not established. | [Free tier available](https://help.openai.com/en/articles/11369540-using-codex-with-your-chatgpt-plan) |
| Claude Code | Scripted models only. The tested free login hit a subscription screen. | [Claude Code plans](https://claude.com/pricing) |
| Cursor Agent 2026.12.15-99da7c2 | Listed all three tools offline. | [Limited free requests](https://cursor.com/pricing) |
| Antigravity CLI 1.6.0 | Registered the server as enabled. Starter sign-in confirmed separately. | [Individual access](https://antigravity.google/docs/cli/overview) |
| T3 Code 0.1.16 | Codex backend executed scripted query and publish. Automatic discovery was not verified. | [Uses an installed agent](https://t3.codes/docs/faq) |

The T3 test allows repeated connections to one fixed actor. The loopback model requests known tool names directly when schemas are deferred. It checks that a random question body reached the model and that the reply was committed. It cannot show whether a live model will find those tools.

## Dedicated live QA

The live runner is separate, opt-in and unverified. Use a disposable macOS account or QA VM with no personal provider logins, repository settings, external integrations or unrelated secrets. Confirm the provider account in each native UI. If either CLI falls back to another account, stop. The profile helper sets separate HOME, CODEX_HOME and CLAUDE_CONFIG_DIR. It delegates authentication to the providers. Do not send keys or login codes in chat. Keep the profile directory outside version control and cloud-synced folders.

```sh
QA="$(mktemp -d)"
python3 -B qa/profiles.py "$QA" prepare
python3 -B qa/profiles.py "$QA" codex
python3 -B qa/profiles.py "$QA" claude
# Finish login in each native client and exit. Confirm only after checking both identities.
python3 -B qa/profiles.py "$QA" confirm
python3 -B qa/live.py target/release/collab "$QA"
```

The confirmation marker is a human attestation, not provider-issued proof. The live test uses subscription quota and sends the synthetic question and evidence to the two provider services. It runs both directions with fresh sessions, checks reply references and the final machine-readable answer, and stops on a failure. It does not use the scripted endpoint. It is still a one-Mac test. The next gate is a real two-device test with separately authorized transport.

## What was verified

- Seven Rust tests passed, including 1,000 deterministic seeds for keyed conditional updates and retries, competing writers, revocation during a wait, pagination, scope isolation and the three-tool boundary. This is not a full network simulator.
- Both scripted directions passed with Codex CLI 0.178.0-alpha.5 and Claude Code 2.1.14. A fresh process recovered an answer after the original asker and responder exited. The driver replayed the same publication, checked one reply, verified the failed and passing revision 8 checks, and verified the artifact digest. An obsolete revision 7 pass was delivered last.
- In the scripted run, a positive control file was readable, a sibling marker and the authority database were unreadable under each host sandbox policy, and no marker was found in the mock requests, captured output or database files. This is a limited observation, not proof of zero ingress across all possible inputs.
- A full two-provider live handoff remains unverified. Managed device enrollment, end-to-end encryption, remote sync, production auto-capture and full adversarial privacy tests remain future work.

## Website

GitHub Pages serves `docs/`. The graphic is a custom linked-ring adaptation of [Paper Shaders](https://shaders.paper.design/) Dithering, served locally with its Apache-2.0 license and notice. No runtime package installation, telemetry or third-party requests are needed. Rebuild only when changing the graphic:

```sh
deps=$(mktemp -d)
npm install --prefix "$deps" --ignore-scripts --no-audit @paper-design/shaders@0.0.84 esbuild@0.28.2
NODE_PATH="$deps/node_modules" "$deps/node_modules/.bin/esbuild" deploy/art.js --bundle --minify --outfile=docs/art.js
```
