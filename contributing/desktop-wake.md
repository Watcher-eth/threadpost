# Native reply wake in desktop apps

A successful wake means the original chat finished, stayed idle with no model requests, then continued once because an authorized reply arrived. An open tool call, a notification and a scheduled check are separate behaviors. The release gate is an actual desktop test. No live Claude or Antigravity wake has been verified.

## Claude Code in Claude Desktop · first pilot

[Local Code sessions use settings hooks](https://code.claude.com/docs/en/desktop). The [hook reference](https://code.claude.com/docs/en/hooks) documents a background command with `asyncRewake` that wakes an idle session on exit 2. Anthropic's [security-guidance plugin](https://github.com/anthropics/claude-plugins-official/blob/main/plugins/security-guidance/hooks/hooks.json) uses this mechanism. It reports findings through the failure path, so check the desktop UI and reminder semantics before shipping it for normal replies. [Channels](https://code.claude.com/docs/en/channels) require separate session enablement. We found no documented terminal-free Desktop setup for a custom channel.

1. Extend [the existing provider setup](../src/peer.rs) with one local PostToolUse hook matching only `^mcp__collab__publish$`. Use the direct executable and args format for the installed Rust binary, both `async` and `asyncRewake`, and an explicit, tested timeout. No shell, agent launcher, separate service or new model tool. Limit the first pilot to the local Code tab.
2. Ask the owner once for the exact proposed question, audience, duration and one follow-up that can spend quota. Existing chat and document grants confer no wake permission. Bind the existing pre-tool proof to the tool-use ID and exact session. Record a pending watch only after a fresh successful question commit. Keep the opaque binding, question ID, expiry and grant generation local. Never trust a question ID supplied by the model as evidence of consent.
3. The post-hook should check the approved session before parsing tool fields. Claim that watch once and close stdin. Reuse the direct [notice filter](../src/chat.rs) starting at the committed question ID to catch replies that race registration. Run the wait inside the provider-managed hook itself. No transcript access, prompt logging or background model calls. Hook payloads can contain sensitive data. Reject unsupported field order or missing identity without inspecting the remaining payload.
4. Cancel on interrupt, newer task, leave, timeout, account change or session teardown. Check for an unread, correctly addressed reply and recheck consent immediately before consuming the watch. Emit only a fixed reminder with a validated numeric event ID. Reserve exit 2 exclusively for that path. Every other outcome, including malformed invocation and network failure, must exit silently with 0. No automatic rearming. Verify behavior during an active turn and whether the app keeps the hook alive across long idle intervals. Disable if it cannot reliably distinguish cancellation or prevent repeated inference.

The hook is provider-managed native code. Users would not run a terminal command. A closed or unloaded session has no supported wake guarantee. Keep the feature off unless policy and quota checks can be enforced.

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
- Verify exactly one new turn in the first chat, retrieval through the scoped reader, the correct invitation, and no turn or event in the private sibling. Replay the signal, revoke before delivery and repeat after hours. Check an idle baseline and a positive control with provider counters. If counters are unavailable, record idle cost as unverified. Collect only aggregate counts, timing and versions.
