# Mac release check

Use disposable data and a dedicated free QA profile. Do not use a production invitation.

1. Mount the signed-manifest DMG, copy Collab.app to a stable test location and eject. Open it from Finder. Use **Start** with an empty local folder without Git, choose Codex, a unique instance name and a blank HTTPS field. Confirm the login service and channel check.
2. Open Collab → Invite and create a writer invitation. In Collab → Join choose Cursor and a separate plain folder. Click Paste invite. Confirm the host, role and channel. Repeat with the consumed link and verify rejection.
3. Verify neither folder gained a .git directory and each owner-only configuration contains just an executable path and arguments. Repeat in a disposable regular Git repository and verify `git status --porcelain` stays clean. Repeat with an existing config and a new invite. Verify the config is preserved and the invite remains usable elsewhere.
4. Open the first folder in Codex and trust it. Open the second in Cursor. Review and enable collab under Customize → MCPs for that project. Verify query, publish and subscribe in both clients. Ask Codex to publish a synthetic question. Close the thread. Have Cursor answer using the event ID. In a new Codex thread verify the linked reply. Record registration, tool calls and any model inference separately.
5. Stop the test host with `/Applications/Collab.app/Contents/MacOS/Collab stop NAME` before moving the app. Remove only the test profiles when finished.
