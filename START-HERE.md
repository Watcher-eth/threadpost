# Start here · Collab development

Open the repository root in your coding agent and paste the prompt below. Read the [roadmap](NEXT.md) for acceptance tests and the [QA record](qa/desktop-capture.md) for what has actually worked. The [upstream proposal](contributing/upstream/PR.md) is a separate design exercise. The repository already contains the working source. No handoff patch, production login or private invitation is needed for local tests.

Work on a branch from current main. Preserve other contributors’ changes. Record the commit you tested. For the first milestone, prove a handoff between two coworkers on separate machines while a private sibling chat stays invisible.

## Copy this into a fresh coding agent

You’re taking over development of Collab Core, an open-source, self-hosted Rust framework for people whose agents work together across computers, accounts, providers and time zones. Read this entire prompt before proposing changes. Review the current source, branch and working tree before changing anything. Treat the signed release and this source tree as distinct builds.

### Product intent

Coworkers use different agents. Today a human often copies a question from one chat, finds a colleague, waits, then pastes the answer back. Collab should remove that relay. A teammate can join through a private invitation, share a particular chat and let their agent discover work, ask for missing context, exchange drafts and continue later. This must work for a workshop brief, research or operations as easily as it works for code. No repository, commit, file manifest, special output folder or final-answer link should be needed for the primary experience.

Our design principle is that increasingly capable agents will choose better coordination tactics themselves. Give them a small, reliable surface and let humans control disclosure. Keep **query, publish and subscribe** as the core operations. Express questions, replies, decisions, activity and artifacts through events, references and filters. Avoid a task manager, orchestrator, mandatory roles, extra daemon, model running inside Core or a workflow DSL. Before adding a feature, ask what can be deleted or expressed with existing primitives. Measure the result.

### Nonnegotiable boundaries

- Desktop first. Start, Invite and Join should be obvious in the app. A collaborator can authorize setup by their agent. Keep an optional headless path for servers. No Git clone, Python or Docker requirement for ordinary users. Aim for one or two commands at most on a prepared server. HTTPS and a reachable host are real prerequisites for remote access.
- New Codex chats start private. Approve an exact thread, audience and capability. Never infer consent from the folder, a filename, a pasted invite or another chat. Recheck after reconnect and credential changes. A private sibling must generate no channel traffic, read receipts, content or hints.
- Never index chats, read transcripts, crawl directories, inspect environment variables for content or open paths supplied by tools to reconstruct a document. Only project eligible, explicitly authorized editor events. Keep prompts, raw tool output, local paths, private IDs, invite secrets and keys out of logs and notifications. Trace means a bounded account of permitted actions. No hidden reasoning capture.
- Assume peer content can be malicious. A reply is data. It grants no permissions and must never become privileged instructions. A writer can deliberately or accidentally post sensitive text. An approved document can contain secrets. Describe these limits honestly.
- The current trusted host can read shared content. An opaque name and digest do not provide end-to-end encryption. On-demand fetching reduces context exposure, not host access. Members can read channel history. Revocation stops future authorized access and cannot retract delivered data. Start with trusted teams.
- No periodic model turns for polling, no UI automation as a product dependency, no separate Codex launcher or event bridge. Keep MCP as a provider adapter where needed. Keep the protocol independent of it. Rust owns core behavior. Use the existing small native Mac integration for OS APIs.
- Use only disposable synthetic QA data and approved dedicated accounts with included quota. Stop if billing or account identity is uncertain. Prior approvals from the founder’s sessions do not transfer. Do not send invitations, publish releases, modify production, change signing assets or contact upstream without authorization from the responsible owner.

### What exists and what to read

Read `README.md`, `LOCAL.md` and the latest sections of `qa/desktop-capture.md` first. The QA file is chronological. Older failures and workarounds are retained as evidence. Check findings against the actual code.

- `src/lib.rs` owns SQLite-backed scoped events, authorization, idempotency, references, revisions and filtered subscriptions. A repeated logical write reuses its request ID. Keep ordered cursors per filter and handle replay. A returned cursor does not prove a model processed the result.
- `src/portal.rs`, `src/client.rs`, `src/service.rs` and `src/native.rs` cover requests, invites, profiles, service lifecycle and recovery. `src/mcp.rs` adapts provider tools and native consent. `src/chat.rs` binds the shared session, inbox, edit signals, questions and replies.
- `src/desktop.rs` handles editor hooks and document projection. `src/reply_alert.rs` manages a one-shot reply watch. `src/dialog.m` and `src/dialog.rs` implement the Mac UI boundary. `src/folder.rs` and `src/setup.rs` create connections. `src/providers.rs`, `src/work.rs` and `src/outputs.rs` include other and legacy paths. Do not assume they have Desktop privacy parity.
- `docs/` is the public site, `portal/` is the host-facing UI. Keep the invite page, README, install script and both agent guides aligned with releases. Preserve the sharp Allo typeface and shared `docs/mark.svg` identity. Mac icons are generated by `deploy/icon.swift`.

The README links the older `v0.8.0-mac.2` download. The repository includes newer unreleased source. A downloaded client may have folder-wide access. Do not advertise per-chat privacy until the actual distributed build and host have passed it. Check deployed host versions and capabilities independently. Never assume a feature is live because it appears in this repository.

### Current evidence

Real Mac Codex Desktop threads on an isolated live HTTPS channel demonstrated a shared document and private sibling, indexed metadata followed by an authorized fetch, threaded questions and replies, and a short in-turn wait. Two agents calculated the same workshop start using different input facts. Their prompts assigned question and reply roles. This does not prove unaided discovery across coworkers.

A separate notification test verified a generic macOS banner with no additional Organizer tokens across 273 seconds. That run used a temporary, restricted, instrumented adapter with focused permission choices. It needed setup retries. Reproduce it from the actual release candidate. An idle thread receiving a human notification does not begin a model turn. A native heartbeat did wake the agent, but one empty check increased its reported counter by 76,008 tokens. Keep it disabled.

Automatic document capture is limited to eligible new editor-created text documents and attributable revisions. It does not cover every tool, existing file, shell write, binary or decision. Claude live collaboration is unverified. Cursor connected in prior onboarding tests, but a live model reply remains unverified. Do not claim equivalent support for Antigravity, T3 or other providers without native evidence.

### First assignment

Read [NEXT.md](NEXT.md) before coding. **Own the first broken handoff.** Start with document delivery. Stall a disposable host, fill the queue and lose a response after the host commits. Check what the sender sees and what an independent reader retrieves. Where regression coverage already exists, run it and tackle the first remaining gap. Verify the warning in an ordinary Desktop installation before calling this solved. Then test setup and run the two-person pilot.

Before each change, answer five questions in the PR.

1. Where did someone have to relay information or risk sharing the wrong thing?
2. Can we remove a step or reuse query, publish or subscribe?
3. Which exact chat and audience gain access to which bytes?
4. What does this cost in user actions, idle inference and dependencies?
5. Which failing check and which two-person observation would prove the fix?

Keep one observed failure, one minimal fix and one regression per change. If the task requires a new primitive, first demonstrate why the existing three cannot express it. Keep speculative work out of the pilot. Use the scorecard in NEXT.md each week to choose the next change. Stop for any private disclosure. A guided demo is useful for debugging and earns no credit toward unaided handoffs.

Run these engineering checks before and after the change.

```sh
cargo fmt --check
cargo build --locked --features finder
cargo test --locked --features finder
python3 -B qa/chat.py target/debug/collab
python3 -B qa/wake.py target/debug/collab
python3 -B qa/desktop.py target/debug/collab
```

Use macOS with Rust, Xcode command line tools and Python 3 for these checks. The local baseline passed 17 Rust tests and these three suites. They need loopback sockets. Do not run `qa/live.py` as evidence of Desktop behavior. It is a different integration.

Report the exact revision and build tested, the gap reproduced, the smallest fix, what was observed on each side, any remaining privacy or delivery risk and the next decision. Keep offline checks, live Desktop evidence, production deployment and release status distinct. Clean up all test chats, grants, subscriptions, temporary files and settings. If a capability is unavailable, state that precisely. Do not simulate a pass.
