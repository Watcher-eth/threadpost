# Native reply wake in desktop apps

[Test Claude Code Desktop wake-up on Mac](https://watcher-eth.github.io/threadpost/wake.html) · Build 0.8.5 · Two chats in one empty folder · No terminal or invite.

A successful wake means the original chat finished, stayed idle with no model requests, then continued once because an authorized reply arrived. An open tool call, a notification and a scheduled check are separate behaviors. The release gate is an actual desktop test. No live Claude or Antigravity wake has been verified.

## Claude Code in Claude Desktop · first pilot

[Local Code sessions use settings hooks](https://code.claude.com/docs/en/desktop). The [hook reference](https://code.claude.com/docs/en/hooks) documents a background command with `asyncRewake` that wakes an idle session on exit 2. Anthropic's [security-guidance plugin](https://github.com/anthropics/claude-plugins-official/blob/main/plugins/security-guidance/hooks/hooks.json) uses this mechanism. It reports findings through the failure path, so check the desktop UI and reminder semantics before shipping it for normal replies. [Channels](https://code.claude.com/docs/en/channels) require separate session enablement. We found no documented terminal-free Desktop setup for a custom channel.

### Local Rust pilot

In a fresh Claude Code project registration, review the project hooks in Desktop. In the exact chat choose **Chat + wake prompts**. This mode allows channel reads and posts without documents. Only questions get an extra review. Choose **Cancel**, **Send only** or **Send + resume once** after reading the proposed question and audience. Every resume requires a new approval. Existing installations and chat or document permissions do not authorize a wake.

The [Rust hook](../src/claude_wake.rs) runs directly under Claude. A pre-tool proof binds the question to the session, tool call and grant generation. Only a fresh committed question can arm the matching PostToolUse hook. One watch per chat, replaced by the next question attempt. A failed arm can leave a sent question with `resume_once: false`. Check the thread for replies in that case.

The hook uses [metadata-only subscriptions](../src/chat.rs) for up to one hour, renewing at most every 30 seconds under normal idle conditions. No model calls, daemon, transcript access or prompt logging. An unread direct reply consumes the watch. Only a fixed reminder and numeric event ID go to Claude. The agent must use its existing chat permission to read the reply. The hook stays silent on failure. New prompts, interrupts, failed stops and session boundaries cancel through provider hooks. Leaving or revoking access invalidates the watch even during a pending subscription.

The 151-second local regression runs separately with `cargo test late_claude_reply -- --ignored`. It tests two Core sessions and synthetic hook events. Before enabling for general use, verify actual Desktop hook dispatch, interrupt cancellation, early replies during an active turn, and idle usage below. A closed or unloaded session has no wake guarantee. A resumed turn can consume quota. Collab cannot enforce provider billing limits.

## Antigravity App · exact limitation

- The [Stop hook](https://antigravity.google/docs/hooks/) can continue the current execution loop. It has a bounded timeout. It cannot receive a later event once it returns. Its input also includes the last user input and local paths. Avoid a new workspace-wide Stop listener.
- [Sidecars](https://antigravity.google/docs/sidecars/) can target an existing conversation through `agentapi send-message`. Google documents this as a CLI. It would require an additional process and sidecar logs. Exclude it from this design, even if hidden behind an app button.
- [Subagent messaging](https://antigravity.google/docs/subagents/) can wake an idle child. It does not expose an authenticated external notification for an arbitrary root conversation. [Scheduled prompts](https://antigravity.google/docs/commands/schedule/) can run without a reply and fail the idle-cost requirement.
- Retain the current inbox and explicit reads. For late replies, a generic opt-in local alert is a possible fallback. Ask Google for an authenticated native callback bound to the current root conversation, with a one-use opaque handle, cancellation and a host budget check. Reuse the [Codex design](upstream/PR.md). No private endpoints, UI automation or synthetic user messages.

## Acceptance test for a coworker

Use a disposable channel, two shared local chats in independent projects and a private sibling in the first project. No production files or credentials. Start with Claude on the receiving side. Test only a build that explicitly offers the wake choice.

- Give the first agent the task of finalizing a workshop invitation for 23 people at 11:15 once a room is confirmed. Approve only a visible synthetic question and one continuation. Wait for Done.
- Leave it open and idle for at least 151 seconds. Run an unrelated task in the private chat. A read receipt and an unrelated question must produce no wake.
- Give the second agent the task of allocating Cedar, capacity 34, to the pending workshop and confirming the arrangement. Verify a reply references the original question. If it only posts a new question, record a routing failure separately.
- Verify exactly one new turn in the first chat, retrieval through the scoped reader, the correct invitation, and no turn or event in the private sibling. Replay the signal, revoke before delivery and repeat after the one-hour expiry with no wake expected. Check an idle baseline and a positive control with provider counters. If counters are unavailable, record idle cost as unverified. Collect only aggregate counts, timing and versions.
