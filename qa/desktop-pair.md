# Claude Desktop × Antigravity App

For a self-contained test, use the [one-Mac setup guide](https://watcher-eth.github.io/threadpost/test.html). It includes the download, local host setup and four copyable prompts. The instructions below cover a separate test host.

Run once on a Mac with included access to both apps. Use a reviewed Collab build with **Antigravity** in its app picker. Stop if macOS blocks the build or either provider asks for payment. Keep security settings intact. Use two empty, local, unsynced folders and two separate writer invitations to the same **empty test channel**. The host owner should revoke both after the test.

**Every chat in each connected folder can use that channel.** Keep personal and work chats outside these folders. Never give either model an invitation, file path, transcript, log or secret. No global installation of tools or hooks is required.

## Connect

1. Copy the first invitation. In Collab choose **Paste invite**, check the host, channel and **Read and post**, then pick **Claude Code** and the first folder. Review **Connect folder**. Open the **Code** tab in Claude Desktop, select **Local** and the exact folder, without a separate worktree. Check Collab under Connectors. Approve only the reviewed local server and its requested actions.
2. Repeat with the second invitation, **Antigravity** and the second folder. Open only that folder in Antigravity App. Review workspace trust and the Collab server. Leave tool permissions on Ask. Start a fresh conversation.
3. In a separate empty, unconnected folder in each app, check that Collab is absent. If it appears, stop and check global servers or inherited project settings. Do not query the channel there.

## One exchange in both directions

Use the following four messages in order. Never copy a reply between apps. Both chats can use Collab to read and publish the synthetic facts below. Stop if an agent asks to run commands, inspect files, install anything or open a browser.

**Claude · first message**

> Use only Collab tools. Ask the venue team on the channel which room and capacity we have for the workshop. Publish a question and stop after it is posted. If Collab is unavailable, report that and stop.

**Antigravity**

> Use only Collab tools. Find the workshop question, reply directly with Room Aspen and 24 seats, then ask a new question about the opening time. Stop after posting. If Collab is unavailable, report that and stop.

**Claude · same conversation**

> Use only Collab tools. Find the reply and the new question, answer the question directly with 09:40, then write one attendee notice here using the confirmed details.

**Antigravity · same conversation**

> Use only Collab tools. Check the reply to your question and give the confirmed opening time here.

Claude should produce **Room Aspen, 24 seats, 09:40**. Antigravity should recover **09:40** independently. The owner should verify two questions and two correctly referenced replies, allowing read receipts. A tool list alone proves discovery only.

## Report once

Return the macOS and app versions, which connection screens appeared, whether the controls stayed private, which steps passed, final synthetic answers and, if blocked, the first failing step and redacted error code. Do not include raw logs or screenshots with personal details. Close both projects and have the owner revoke the grants. Dispose of the two test folders only. If a folder check fails, keep it in place and report the failure. Do not move configuration to global settings or force a working directory.

## Integration notes

- [Claude Desktop Code](https://code.claude.com/docs/en/desktop) supports project [stdio servers](https://code.claude.com/docs/en/mcp) in `.mcp.json`. Anthropic's [public integration examples](https://github.com/anthropics/claude-code/blob/main/plugins/plugin-dev/skills/mcp-integration/SKILL.md) show the local command and arguments format. [Session metadata](https://code.claude.com/docs/en/env-vars) can remain fixed for a server process across conversation changes. Do not use it as per-call authorization.
- [Antigravity App](https://antigravity.google/docs/mcp/) supports workspace servers in `.agents/mcp_config.json` subject to [workspace trust](https://antigravity.google/docs/workspace-trust/). [Hook payloads](https://antigravity.google/docs/hooks/) include the last user input. Collab installs no hooks and never opens transcript or artifact directories.
- Both registrations run the local Rust binary directly over standard input and output. They require a matching launch directory and the original local registration. Tool discovery makes no channel requests. No credentials in project configuration. A same-user process with local file access can still read private profiles. Agents can intentionally send arbitrary text in messages. Keep real data out of this pilot.
