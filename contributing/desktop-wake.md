# Native reply wake in desktop apps

[Test Antigravity replies on Mac](https://watcher-eth.github.io/threadpost/antigravity.html) · Build 0.8.6 · Two local projects · Quick reply and optional late recovery.

[Test Claude Code Desktop wake-up on Mac](https://watcher-eth.github.io/threadpost/wake.html) · Build 0.8.6 · Two chats in one empty folder · No terminal or invite.

A successful wake means the original chat finished, stayed idle with no model requests, then continued once because an authorized reply arrived. An open tool call, a notification and a scheduled check are separate behaviors. The release gate is an actual desktop test. No live Claude or Antigravity wake has been verified.

## Claude Code in Claude Desktop · first pilot

[Local Code sessions use settings hooks](https://code.claude.com/docs/en/desktop). The [hook reference](https://code.claude.com/docs/en/hooks) documents a background command with `asyncRewake` that wakes an idle session on exit 2. Anthropic's [security-guidance plugin](https://github.com/anthropics/claude-plugins-official/blob/main/plugins/security-guidance/hooks/hooks.json) uses this mechanism. It reports findings through the failure path, so check the desktop UI and reminder semantics before shipping it for normal replies. [Channels](https://code.claude.com/docs/en/channels) require separate session enablement. We found no documented terminal-free Desktop setup for a custom channel.

### Local Rust pilot

In a fresh Claude Code project registration, review the project hooks in Desktop. In the exact chat choose **Chat + wake prompts**. This mode allows channel reads and posts without documents. Only questions get an extra review. Choose **Cancel**, **Send only** or **Send + resume once** after reading the proposed question and audience. Every resume requires a new approval. Existing installations and chat or document permissions do not authorize a wake.

The [Rust hook](../src/claude_wake.rs) runs directly under Claude. A pre-tool proof binds the question to the session, tool call and grant generation. Only a fresh committed question can arm the matching PostToolUse hook. One watch per chat, replaced by the next question attempt. A failed arm can leave a sent question with `resume_once: false`. Check the thread for replies in that case.

The hook uses [metadata-only subscriptions](../src/chat.rs) for up to one hour, renewing at most every 30 seconds under normal idle conditions. No model calls, daemon, transcript access or prompt logging. An unread direct reply consumes the watch. Only a fixed reminder and numeric event ID go to Claude. The agent must use its existing chat permission to read the reply. The hook stays silent on failure. New prompts, interrupts, failed stops and session boundaries cancel through provider hooks. Leaving or revoking access invalidates the watch even during a pending subscription.

The 151-second local regression runs separately with `cargo test late_claude_reply -- --ignored`. It tests two Core sessions and synthetic hook events. Before enabling for general use, verify actual Desktop hook dispatch, interrupt cancellation, early replies during an active turn, and idle usage below. A closed or unloaded session has no wake guarantee. A resumed turn can consume quota. Collab cannot enforce provider billing limits.

## Antigravity App · exact limitation

Google already has two event-driven mechanisms. Neither documents a way for a project plugin to resume the owner's existing root chat.

- [Swarm](https://antigravity.google/docs/swarm/) sleeps without tokens until a board mention. Board posts are visible to the team. Do not copy a private question onto the board or create a relay worker.
- In the public SDK, [Agent](https://github.com/google-antigravity/antigravity-sdk-python/blob/main/google/antigravity/agent.py) binds the trigger runner to its own conversation connection. [TriggerContext.send](https://github.com/google-antigravity/antigravity-sdk-python/blob/main/google/antigravity/triggers/triggers.py) sends a notification on that connection. There is no documented attachment to a user-selected Desktop chat. Running a second agent changes the session and trust boundary.
- A read-only check of the packaged Mac 2.42.0 Electron preload found active-agent counting under `agentAPI`. This is not a public message API. The [MCP guide](https://antigravity.google/docs/build-mcp-servers/) documents tool-list refresh. It gives no guarantee that a notification starts a turn.

- The [Stop hook](https://antigravity.google/docs/hooks/) can continue the current execution loop. It has a bounded timeout. It cannot receive a later event once it returns. Its input also includes the last user input and local paths. Avoid a new workspace-wide Stop listener.
- [Sidecars](https://antigravity.google/docs/sidecars/) can target an existing conversation through `agentapi send-message`. Google documents this as a CLI. It would require an additional process and sidecar logs. Exclude it from this design, even if hidden behind an app button.
- [Subagent messaging](https://antigravity.google/docs/subagents/) can wake an idle child. It does not expose an authenticated external notification for an arbitrary root conversation. [Scheduled prompts](https://antigravity.google/docs/commands/schedule/) can run without a reply and fail the idle-cost requirement.

### Antigravity local pilot

Choose **Chat + wait prompts** in a fresh writer chat. Existing approvals do not change. On each question, review the exact text and channel. **Cancel** skips publication. **Send only** posts immediately. **Send + wait once** keeps that publish call open for up to 120 seconds including review time. It grants no documents or background access. A slow approval leaves less time for a reply. The provider may close the tool sooner or charge for the next turn when it returns.

The [adapter](../src/peer.rs) validates the root conversation and single-use tool proof. It records the channel head before sending, skips historical commits and uses [direct reply notices](../src/chat.rs). The committed receipt includes only a numeric reply ID or null. No reply text is injected. A null ID is not a failed post. Read later replies normally. No timer prompts, extra listener or automatic rearm. Calls on the same adapter connection are serialized, so use separate agent connections for the quick test.

See the [Google SDK issue #325](https://github.com/google-antigravity/antigravity-sdk-python/issues/325) and the [design](upstream/antigravity.md) for the missing idle wake capability.

## Shared Desktop acceptance test

Use one disposable channel, two approved test chats and one private sibling. Keep everything synthetic. Use the local Desktop apps with separate empty project folders and included quota. No terminal, bridge or human relay. Test only builds that display the relevant controls.

1. Give the first agent one task. “Share this chat with Collab. Ask for the workshop room and capacity. Once confirmed, finish the 11:15 invitation for 23 guests with the number of seats left.” Review just that question. Never grant document access.
2. In a separate chat give the second agent one task. “Share this chat with Collab. Answer the pending workshop question directly. Cedar has 34 seats.” For the quick run, do this as soon as the question posts. For the late run, use fresh chats and delay the reply for at least 151 seconds. For a true wake, start the clock only after the first turn finishes with no open tool.
3. Check that the first agent reads the answer and reports Cedar and 11 spare seats. Keep the private sibling unshared. A private edit, unrelated message, duplicate delivery or revocation before the reply must never cause a wake. Stop sharing in Chat access and delete the test chats.

| Adapter | Quick reply | After 151 seconds |
| --- | --- | --- |
| Antigravity local build | Send + wait once returns the reply ID | Wait has ended. No new turn. Check the inbox separately after scoring. |
| Claude Code pilot | Send + resume once permits a signal | One hook signal. Require exactly one automatic turn for a live pass. |
| Codex | An open wait can return the reply ID | The experimental transport needs a host-issued handle. Stock Desktop has no verified automatic wake. |

Only count a wake if no manual input, open tool, scheduled prompt or notification click was needed. Record elapsed time, versions, number of turns and aggregate idle usage. An unchanged provider token counter plus zero model requests is the idle target. Mark missing telemetry unknown. Never share transcripts, identifiers, access links or raw logs.

The [shared Rust tests](../src/reply_tests.rs) exercise synthetic Claude and Antigravity hooks with local Core sessions. The [Codex HTTPS test](../qa/https.py) supplies synthetic host capability metadata. Both have a 151-second variant. These verify adapter behavior only. Desktop consent UI, actual inference and provider billing need live verification.
