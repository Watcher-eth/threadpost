# Feature request for Antigravity App · Resume one local conversation on a tool event

Submitted as [google-antigravity/antigravity-sdk-python#325](https://github.com/google-antigravity/antigravity-sdk-python/issues/325).

A user asks an agent to confirm a venue with a teammate. The tool posts the question and returns. The teammate answers an hour later. Can Antigravity let the original conversation act on that answer once, with the user's permission, while spending no tokens during the wait?

[Swarm](https://antigravity.google/docs/swarm/) already sleeps until a mention. The [SDK trigger API](https://github.com/google-antigravity/antigravity-sdk-python/blob/main/google/antigravity/triggers/triggers.py) delivers events to an SDK-owned conversation. We need the equivalent for a user-selected root conversation in the local App, with no sidecar, command line, timer prompts or general permission to send messages.

## Proposed minimal contract

1. **Approve.** An installed tool offers an optional one-shot continuation alongside a question. Desktop displays the tool identity, exact outgoing text, audience, expiry and potential inference cost. Default off. Approval is specific to this call. Persistent connector access cannot approve a continuation.
2. **Arm.** After a successful, fresh post, Desktop associates an opaque single-use handle with the authenticated tool connection, original call, question, root conversation, workspace, user and expiry. Negotiate support explicitly. Keep the handle in transport metadata, outside tool arguments, model context, shared storage and logs. A failed post or historical receipt never arms.
3. **Signal.** The same tool connection can signal readiness using only that handle. The server verifies the direct reply and current sharing permission. No prompt, peer text, target chat ID or arbitrary flags are accepted. Treat the server as untrusted. A compromised server can claim readiness, so Desktop must enforce the one-turn cap even on false signals.
4. **Consume.** Desktop checks the original conversation is open, idle and still authorized, checks quota and policy, then atomically consumes the handle before scheduling at most one continuation. Use a host-authored reminder to check the original question through the approved tool. Recheck access on read. Peer content remains untrusted. Existing tool confirmation and sandbox policies still apply.

Discard signals during an active turn. Cancel on new user input, interrupt, revocation, project/account change, disconnect, close, expiry or first use. Never retry inference or silently rearm. Desktop owns cancellation and local budget enforcement. Keep normal inbox recovery available on the next authorized read.

## Acceptance

Use two shared chats and one private control. Finish the first turn and wait 151 seconds with no active tool and no provider requests or token delta. A direct reply starts exactly one new turn in the first chat. Confirm an unrelated post, replay, revoked permission, changed connection, expired handle and exhausted budget each start zero turns. Capture only counters, versions and timing.

A bounded open publish call can cover quick answers today. The [existing Rust test](../../src/reply_tests.rs) also exercises the late case where the tool has already returned and no native signal is available. Would the App team consider a capability like this on the existing tool transport?
