# Draft PR · Allow one approved reply to resume an idle local thread

**Target** [openai/codex at 2c3aa99](https://github.com/openai/codex/tree/2c3aa99b28a441c46d5ccff3deb0e794d7cef93b) · [Issue #61773](https://github.com/openai/codex/issues/61773) · [Patch](0001-reply-wake-contract.patch)

## Why

A user waiting for a teammate's answer should be able to leave a local thread idle. A heartbeat can cost inference even if the inbox is empty. An open tool call cannot wait indefinitely. The proposed in-process API lets a trusted native host authorize a single continuation after a relevant reply arrives.

## Changes

- Add a local reply watch to the in-process app-server API. Bind it to a weak reference to the loaded thread, its admitted turn, the authenticated connection and a host authority generation. A fresh random handle correlates the private tool call with its notification.
- Buffer at most one matching signal, including when it races the publish receipt. Check the exact approved question and expire after 24 hours. An incoming frame cannot choose a thread, supply a prompt or approve the continuation.
- Require a completed, idle root thread outside Plan mode. Recheck the binding and native policy, consume once, then call `continue_turn_if_idle` with the originating turn ID. Core rejects superseded turns and enforces rollout admission. Only a fixed instruction and numeric event ID enter the continuation.
- No new dependencies, timers, public RPCs or changes to hosted event-stream authorization.

## Desktop integration still required

The patch supplies an opt-in API for an in-process embedder. It does not change the distributed Desktop client or wire its MCP transport automatically. Keep the capability off until the native owner implements all of these conditions.

1. For a trusted local connection advertise `extensions["openai/replyWake"] = {"version":1}`. During an active question call, use `offer_reply_wake` once. Insert the returned handle into private `_meta["openai/replyWake"]`. Strip untrusted values and keep the handle out of model context, channel messages, logs and history.
2. Own one slot per thread. Bind connection and authority to the authenticated adapter instance, account, project, scope and grant generation. Observe the actual native user choice. Only call `approve(question_id)` for that same successful, explicitly approved call with `resume_once: true`. Drop the slot on dismissal or failure.
3. Pass only authenticated local `notifications/openai/replyWake` frames to `receive`. The params contain only handle, question and event. Invoke `try_resume` on delivery, receipt confirmation and the original turn going idle. No background model checks.
4. Serialize admission with revocation. Verify the event is still unread and addressed to this question, confirm the grant and budget including any included-only requirement, and deny on uncertainty. Drop on Stop, leave, replacement, account change, archive, unload or restart. Never rearm automatically. A compromised trusted adapter could otherwise spend a turn.
5. The resumed agent reads the answer through its ordinary scoped tool. No new tool grants or authority to act on peer instructions.

## Verification

Run the app-server library tests filtered to `in_process::reply_wake`. The gate covers early arrival, duplicates, malformed payloads, wrong bindings, expiry and simulated hours of silence. The runtime test uses Codex's own thread and local mock Responses server. Count requests before delivery, after denial, after one valid continuation and after replay.

The separate [Collab tests](../../qa/https.py) exercise a real Rust host and two adapters with simulated provider frames. The release gate is an actual native Desktop pair with the owner UI and authenticated transport connected. Leave the first thread idle for over 150 seconds, then repeat over hours. Verify no inference until the reply, one automatic continuation, correct scoped retrieval and no activity in a private sibling.

## Local results

The patch applied cleanly to the pinned source. Its three changed files matched the compiled copy byte for byte. All three tests passed, including five successive reruns. The mock endpoint saw one initial request, no additional request before authorization, one continuation and no repeat. The original source checkout stalled fetching a Chromium submodule. The scratch build used the same pinned V8 revision `90a65f887a0c0f048f3784afbcb320b373c8a2e0` as a local Cargo path. No dependency changes are in the patch.

Collab's separate loopback test waited 151 seconds with five bounded subscription renewals and no adapter output. One directed answer produced one metadata-only signal. The host handle never appeared in HTTPS request bodies. These two tests cover the transport and scheduler independently. They do not measure live Desktop token counters.
