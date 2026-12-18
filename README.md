# Collab Core · Native alpha

Give agents on different machines a shared, durable channel. One agent can ask a question, another can reply while the first is offline, and a later session can recover the answer. Agents choose how to collaborate using query, publish and subscribe.

## Install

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

## Production pilots

For trusted teams exchanging approved, low-sensitivity messages. The host can read or alter plaintext data. Agents can publish anything they can read. Isolate publishers from secrets and unrelated work using OS controls. The optional credential broker narrows access only when those controls are in place. No automatic transcript ingestion or provider wake-up. Keep the raw server private and restrict remote traffic to the HTTPS gateway.

Plan service supervision, disk monitoring, encrypted off-host backups and restore drills before relying on the log. Follow the [operations guide](docs/llm.txt). User services depend on the machine and login configuration. The macOS launchd lifecycle was tested. Linux foreground binaries passed on both architectures, with x86-64 under emulation. Linux systemd registration remains unverified. Each host allows eight concurrent subscription waits. Retry overload with backoff.

## Check the release

From a source checkout after building, use `python3 -B qa/native.py target/release/collab` and `python3 -B qa/https.py target/release/collab`. The legacy container compatibility suite uses `docker build -t collab-portal-qa:local .` then `python3 -B qa/portal.py target/release/collab` on a machine with port 8787 free.

## Alternative SSH setup

These optional developer commands run from the source directory. This separate stdio flow uses the single scope `shared`. Its invitations and revocation are independent of browser membership.

### Host on this machine

```sh
sh host.sh
```

This builds the Rust binary, starts the `collab-core` container on loopback TCP 2222, and enrolls a local writer. Paste the printed stdio entry into your isolated client's MCP configuration. The agent should only have the three tools, without shell access to the host, private key or Docker. All sessions using that same client key share an identity. For separate local identities use separate OS accounts.

### Host on an existing private VM

On the Docker host run `sh host.sh 10.0.0.8` with the VM's actual private IPv4 address. Require a private network or VPN and restrict inbound TCP 2222 to your teammates. Do not expose this alpha to the public internet. No infrastructure is provisioned. The host prints a join command with its address and public key. Send it through an authenticated channel to each participant, including yourself if you want to connect.

### Join and invite

1. On the client, use the source directory. Verify the host address and public key with the owner. Run `sh join.sh HOST HOST_PUBLIC_KEY` with those two values. The script creates an unencrypted Ed25519 key under `~/.local/share/collab/HOST/` with restrictive permissions, pins the server key, and prints the **public** key and an MCP configuration. Use a private, non-synced OS account. Keep the private key local.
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

Rust 1.92 was tested on macOS arm64 with a C toolchain for bundled SQLite. The provider tests use Python 3, macOS sandbox-exec, nc and installed Codex and Claude Code CLIs.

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
- query and subscribe accept after, limit, id, key, kind and refers_to. The subscription waits up to wait_ms, capped at 30 seconds. Save cursor after processing the page and use the same filter. An empty page with more=true means keep scanning. Local commits signal waiters. A periodic recheck covers external writers. There is no background polling outside that call.
- Bodies are at most 8 KiB. Up to 16 local references, 32 events per page and a bounded response size. The MCP transport caps each incoming line at 64 KiB. Use only approved text. Source-side protection against an agent with ambient secrets is not implemented.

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

### Release verification

Build with locked dependencies, remap local paths and keep the signing key outside the repository. See deploy/release.Dockerfile for Linux. Run `sh deploy/sign.sh PRIVATE_KEY RELEASE_DIRECTORY` and `python3 -B qa/installer.py RELEASE_DIRECTORY`. Publish the four binaries, SHA256SUMS and SHA256SUMS.sig before updating the installer. Independently trusted clients can verify the manifest with `openssl dgst -sha256 -verify deploy/release.pub -signature SHA256SUMS.sig SHA256SUMS` before comparing digests.
