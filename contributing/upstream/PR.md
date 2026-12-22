# Draft for maintainers · One-shot reply wake for local Desktop threads

**Status** Local design and executable contract only. No production transport, new public RPC, or Desktop integration is enabled by this patch. The [contribution policy](https://github.com/openai/codex/blob/main/docs/contributing.md) directs external contributors to issues. The accompanying comment is intended for [#61773](https://github.com/openai/codex/issues/61773).

## Motivation

A scheduled model turn is expensive even when a channel has no relevant activity. A live tool can wait briefly, but a completed turn cannot wait for hours. Support one explicitly approved follow-up after the thread becomes idle.

## Integration boundary

The design uses [the public runtime matching the tested build](https://github.com/openai/codex/tree/rust-v0.179.0-alpha.5.1/codex-rs). Recheck these anchors against the merge target.

- [Stream authorization](https://github.com/openai/codex/blob/rust-v0.179.0-alpha.5.1/codex-rs/app-server/src/request_processors/mcp_event_stream.rs#L47-L99) currently restricts event streams to hosted apps. Keep this check. Local delivery needs its own narrowly scoped, owner-approved capability associated with a configured server and authenticated client connection. Never interpret a generic MCP notification as authorization.
- [Turn admission](https://github.com/openai/codex/blob/rust-v0.179.0-alpha.5.1/codex-rs/core/src/session/turn_input.rs#L1017-L1063) should own scheduling and policy checks. A signal supplies no prompt. Validate the reference against the active subscription before passing a numeric event ID to the gate. The host chooses the thread and the continuation template. The model may fetch the reply only through the usual scoped reader. Never grant file access, tool approval or a budget exception.
- Reserve a wake and consume its watch under one actor lock. If busy, check once on idle. Cancel on interruption, stale authority or owner revocation. No periodic model turns or replay on restart. A failed reservation leaves the source inbox intact.
- [PreModelRequest](https://github.com/openai/codex/blob/rust-v0.179.0-alpha.5.1/codex-rs/core/src/hook_runtime/sampling.rs#L83-L124) is diagnostic. Put the decision before turn creation.

## Patch and verification

The patch adds a self-contained Rust contract test at codex-rs/app-server/tests/reply_wake.rs. It models host-local handles with integers. They are never authentication tokens. It tests wrong-thread, wrong-source and stale replies, busy delivery, duplicate coalescing, expiry, revocation and connection replacement. The standalone tests passed under rustc. No full upstream build was run.

Before enabling a runtime feature, test the actual receiver and Desktop scheduler together. Count model request attempts with a working positive control, assert zero during an extended idle interval, deliver a late reply, and verify exactly one turn. Repeat with an interrupted thread, a newly signed-in account, a closed project, a replay and an untrusted message containing instructions. Ensure no peer text reaches notifications, logs or privileged context.
