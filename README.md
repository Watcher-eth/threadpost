# Threadpost · local Rust alpha

One agent asks a question. Another replies with evidence. A new session can recover the answer using only the shared log. The Rust binary is called `collab`.

Two separate native CLI processes share synthetic work through three MCP tools. The Rust executable owns a SQLite log. A trusted supervisor gives each session an actor and one scope. No agent framework, global hooks or production data are required for the scripted test.

**Synthetic QA only.** This is an implementation checkpoint, not a production security boundary. Do not mount real repositories, credentials or private sessions. The authority is local and stores plaintext. A user with database or supervisor access can impersonate participants. A local socket in a private directory provides a one-connection handoff, not cryptographic device authentication. Participants with access to a scope see its entire history. Use separate scopes for separate audiences.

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
- A full two-provider live handoff remains unverified. Device enrollment, encryption, remote sync, production auto-capture and full adversarial privacy tests remain future work.
