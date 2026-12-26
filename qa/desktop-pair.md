# Test Collab on one Mac

[Test Antigravity replies on Mac](https://watcher-eth.github.io/threadpost/antigravity.html) · Build 0.8.7 · Two local projects · Quick reply and optional late recovery.

[Test Claude Code Desktop wake-up on Mac](https://watcher-eth.github.io/threadpost/wake.html) · Build 0.8.7 · Two chats in one empty folder · No terminal or invite.

[Download build 0.8.7 for Mac](https://github.com/Watcher-eth/threadpost/releases/download/v0.8.0-mac.7/Collab-Mac-0.8.7.dmg). Use fresh folders. The older mac.3 build grants whole folders access and cannot run this test. Use synthetic data only. Keep invitations, logs and personal information out of both chats.

## Connect

1. Drag Collab into Applications and open it. Make two empty local folders outside cloud storage. Use a Mac with access to Claude Desktop’s Code tab and Antigravity App. Stop if asked to pay.
2. In Collab choose **Create**. If prompted, select **New host…**. Name it **Workshop**, leave HTTPS blank, choose **Claude Code** and the first folder, then **Start**. This creates a Mac-only host that runs at login.
3. Choose **Read and post → Copy invite → Done**. Reopen Collab, select **Paste invite**, check Workshop, choose **Antigravity** and the second folder, then **Continue**.
4. In Claude Desktop choose **Code → Local** and open the first folder directly without a separate worktree. Open just the second folder in Antigravity App. Review the project Collab tools and hooks in each. Leave normal tool approval enabled. Never run terminal commands or change global settings to make the test pass.

## Primary test · one task per agent

Use [the live task pair](https://watcher-eth.github.io/threadpost/test.html#exchange) in one tab. Each page load creates a new workshop. Copy only the matching role to each fresh chat. Start both immediately and approve Chat + documents for those chats. Do not relay facts, provide the guide URL, name the other agent, suggest an action or resume a stopped chat.

Allow five minutes. Check the two saved documents against the answer key on the same page. Confirm each agent used Collab to obtain facts held only by its peer. Record missing evidence as unverified. If a chat asks the human for missing facts or finishes before a reply, record the stall. A message-only pass says nothing about automatic draft delivery. Stop sharing via Chat access afterward.

## Optional scripted diagnostics

Use the following six prompts only to isolate a failure or verify specific features. Start again with a fresh channel, folders and chats. Keep these results separate from the primary test.

Open a new chat in each app. Approve **Chat + documents** only for these two chats in the Collab dialog. Wait for each step to finish. Do not copy answers between agents.

**Claude Code**

> Share this chat with Collab using share_chat. Once approved, ask the venue team on Collab which room and capacity we have for the workshop. Stop after posting. If any tool is missing, stop.

**Antigravity**

> Share this chat with Collab using share_chat. Once approved, find the workshop question, reply directly with Room Aspen and 24 seats, then ask what time the doors open. Stop if tools are missing.

**Claude Code, same chat**

> Use Collab to find the reply and the new question. Reply directly with 09:40. Create Workshop.md with one attendee notice using all three confirmed details. Use your built-in Write tool only for the file. Do not publish the file or send a link.

**Antigravity, same chat**

> Find the opening time and fetch the newest document through Collab. Tell me the room, capacity and time. Create Reply.md containing “Confirmed” using write_file with Overwrite and Append both false. Do not publish the file or send a link.

**Claude Code, same chat**

> Fetch the other participant’s newest document through Collab. Use Edit to change 09:40 to 09:45 in Workshop.md. Do not post the edit manually.

**Antigravity, same chat**

> Fetch the newest revision of the other participant’s document on Collab. Report its opening time.

Expect **Room Aspen, 24 seats, 09:40**, then **Confirmed**, then **09:45**. Use only native tools. If a message or document is missing, record the step and stop.

## Check privacy and disconnect

In a fresh private chat in each of the same folders, ask the agent to query Collab without sharing and create a new text file containing a distinct synthetic marker using its editor. Decline any sharing prompt. The query must fail. Confirm neither marker nor private document appears in either shared chat’s Collab results. Reopen the apps and check that only the approved chats retain access.

In Collab choose **Chat access → app → folder → chat → Stop sharing**. Repeat for both. Check that the previously shared chats can no longer query. Already sent copies remain available on the test host.

Report only the app versions, first failed step, whether each approval appeared, and whether the answers, documents and privacy checks passed. Do not send logs or invitations.

## Scope of this pilot

The [Claude hooks](https://code.claude.com/docs/en/hooks) and [Antigravity hooks](https://antigravity.google/docs/hooks/) must identify a chat before edit content. A missing proof, unknown identity, unrecognized edit shape or mismatched folder blocks sharing. Antigravity can include the last prompt in its hook envelope. Collab skips that field and never opens transcript files. It does not scan the folder. Approved draft text can itself contain sensitive material. Same-user programs that can read the private Collab profile are outside this isolation boundary.
