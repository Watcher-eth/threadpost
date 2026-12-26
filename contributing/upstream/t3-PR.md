# Draft · Give a dedicated MCP connection one approved reply signal

[Patch](t3-reply.patch) against [75e6cd8](https://github.com/pingdotgg/t3code/tree/75e6cd8d4cbe839a51da6202f1727051bd1eed96). [Submitted to T3 Ideas](https://github.com/pingdotgg/t3code/discussions/66585). The patch is for review only. Check [contribution eligibility](https://github.com/pingdotgg/t3code/blob/75e6cd8d4cbe839a51da6202f1727051bd1eed96/CONTRIBUTING.md#vouched-features) with maintainers before opening a feature PR.

## Request for review

Would you accept a dedicated thread transport with a host-owned review and one optional follow-up? A question can receive a reply long after the turn ends. A shared connection or reusable webhook cannot guarantee the original recipient. This patch adds an opt-in server primitive with no default activation or new dependency.

- T3 creates one random alias per connection and a fresh random handle per proposed question. It supplies metadata itself. Never pass the native thread ID, account, prompt history, credentials or callback address.
- The owner reviews the exact question and audience. Only **Join and ask + resume once** and a successful matching tool receipt arm the handle. An ordinary join never grants a turn.
- The server sends only a handle on the original connection. The client consumes it before dispatch. Duplicate, malformed, expired or busy signals cannot queue a turn. Closing the connection ends access. Read peer content separately as untrusted data.
- The host must bind the lifetime to the original trusted tool, environment, account, project, thread, provider session and task. Abort on revocation, provider change, move, archive, disconnect or task replacement. At dispatch, atomically recheck binding, consent, idle state, budget and model policy. If any check fails, drop the signal. Never fall back to another thread. Never use peer text as a prompt.

## Surfaces

This is an unregistered server transport. It exposes no new commands, agent tools, user settings, shortcuts, scheduled tasks or client API. All adapters remain off. No shared catalog, tunnel, relay or remote routing changes. The extension is internal to one dedicated local stdio connection. No new client strings.

Before activation T3 must supply trusted review and atomic resume callbacks. No shipped client has those bindings in this draft. Any user-facing change needs shared contracts, client-runtime logic, localized review, visible pending state and cancellation across web, desktop and both mobile clients. Verify provider support per adapter. Require explicit permission to spend one turn. No background model checks.

## Validation

- Apply the patch to the pinned source. Run the focused ThreadReply tests. They cover connection isolation, commit, declines, replay, busy state, expiration, leave and cancellation during review.
- Collab's Mac test build uses the opt-in Cargo feature `t3-pilot`. From the Collab repo run `python3 qa/https.py target/debug/collab --t3-module /path/to/t3/apps/server/src/mcp/ThreadReply.ts` with Bun installed. This isolated developer test drives two Rust adapters over disposable HTTPS. Only the test supplies owner approval and a callback counter.
- Run `python3 qa/https.py target/debug/collab --t3 --wake-only --late-reply` to check a 151-second idle window, wrong thread, repeated initialization, handle isolation, one direct reply and no replay.
- The local module passed strict TypeScript checking and Bun tests. The extracted stdio transport was also checked with the pinned Effect schema and local process stubs. The full T3 workspace and real model scheduler were not run. Before submission run the upstream changed-file checks and exercise review, revocation during dispatch, retargeting and quota denial in the actual clients.
