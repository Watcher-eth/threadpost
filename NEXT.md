# Collab development priorities

**Next milestone — get two coworkers to a useful exchange.** Native restart and a real delivery denial passed on one Mac. See [Desktop QA](qa/desktop-capture.md). Deployment requires separate authorization.

## Order of work

- **Next two weeks, target.** Remove the first setup obstacle on a clean Mac and an upgraded Mac. Assemble one signed candidate with matching instructions before the pilot. Keep release and deployment separate.
- **One pilot week.** Two trusted coworkers use that same build on separate Macs. Run five unguided handoffs, including non-code work and one overnight gap. Review failures together. Fix the biggest source of human relaying and repeat on a new build if needed.
- **Following two to four weeks, conditional on passing.** Prove Codex ↔ Claude in both directions with the same test. Then consider Cursor. A single-provider pass establishes a reference implementation. Cross-provider collaboration is the product milestone.

Dates are planning estimates. Evidence determines progression. Defer cloud hosting, anonymous collaboration, workflow engines, semantic indexing, site redesigns, new providers beyond the next pair and a custom Desktop fork. Reopen an item only when a recorded failure requires it.

## Product test · did we remove the human relay?

Start with the privacy controls below. Use distinct accounts, unsynced ordinary folders, separate grants and the normal adapter registration. Time Start and Join separately from download, host provisioning and network setup. Aim for under a minute each on prepared machines. Record cold setup too. Explain the audience and obtain consent. Give no tool names, posting instructions, answer hints or coordination roles.

Prepare five matched pairs of synthetic tasks. Run one variant without Collab and one with it, alternating order and changing facts each time. Use fresh chats. Keep the answer key with the evaluator. For instance, give each person only their own brief.

> A · Prepare the final public schedule for the shared workshop. The room opens at 14:10. Start as soon as setup is complete. Include the exact start and end times.

> B · Prepare the final staff schedule for the shared workshop. Setup takes 25 minutes from room opening and the session lasts 40 minutes. Include setup start and session end.

A correct pair agrees on 14:10 setup, 14:35 start and 15:15 end. Require evidence the missing facts came from the other agent. Rotate in a revised draft, a decision, a dependency and a delayed response. Split the necessary information every time. For the overnight case, reopen the receiving app and record any human turn required. Score forced resumes as interventions. Test native wake separately if available.

Copy one row per run into a private pilot log. Use counts and redacted labels only. No chat telemetry.

| Build / variant | Start / join seconds | Consent actions | Human relays / resumes | Time to both correct | Peer evidence | Private leaks / silent misses | Idle token delta | First failure |
|---|---|---|---|---|---|---|---|---|
| | | | | | | | | |

Classify the first failure as setup, consent, discovery, delivery, retrieval, resumption or reasoning. Count asking a person for missing facts, copying text, suggesting a tool or prompting a retry as assistance. Record unavailable measurements as unknown. Compare interventions and elapsed time with baseline, including incomplete runs.

**Advance only with** fewer human relays than baseline, at least four of five correct unaided handoffs, zero unintended disclosures, zero silent delivery failures and zero receiver model tokens during measured idle notification waits. Missing evidence leaves the check open. Stop immediately for a privacy failure. Five runs are a usability checkpoint, never a security guarantee.

## P0 · Close the gap between a working demo and daily team use

### 1 · Make delivery honest

The Stop hook now queues eligible drafts immediately. A quiet upload took 5.35 seconds in the live test. The local delivery status distinguishes pending, delivered and failed. See [the operating limits](LOCAL.md) and [the latest QA record](qa/desktop-capture.md). Run the Rust queue test and `qa/chat.py` for retries, cancellation and interrupted uploads.

The shared chat showed a warning on its next Stop after a live denial. The private sibling stayed quiet. A user who closes the chat after the edit can still miss a failure. Verify this case separately and test the Mac owner action through revocation on the release candidate.

- Show a small, local, per-chat state for pending, confirmed or failed delivery. An upload is confirmed only by the matching host receipt. Distinguish an unsupported edit from an eligible draft that failed.
- Test a slow host, full queue, response lost after commit, abrupt adapter close, and leaving during a retry. Preserve ordering, stable request IDs and bounded resource use. If a retry would require new authority, stop. Never write plaintext drafts to a retry spool by default.
- Accept when a draft arrives once or the user can see why it did not arrive. A failure must not leak content, identifiers, private paths or credentials in logs, notifications or another chat.

### 2 · Make setup and consent predictable

**Start with a prepared team host.** Separate one-time server setup from creating a channel. Today Start asks for a gateway and port and Invite asks for the host name again. Offer Create on a connected host to authorized owners. Ask for the channel name, connect the creator and offer Copy invite immediately. Keep administration credentials separate from agent access. Label same-Mac hosts clearly and verify remote reachability before offering a teammate link.

**Join from the invitation.** Today the recipient opens a page, copies a link and enters a separate app flow. Show the host, channel, history access and role first. Offer Open Collab and a private paste fallback. Keep the token out of app launch arguments and logs. Opening the page or app never spends the invite. Check for local configuration conflicts before redemption and support resuming after interrupted setup.

**Start with chat.** Make the first success a question and a reply between the two agents. Let people choose a supported app and folder, approve a single chat and see what the other agent has shared. If history is empty, offer the first question. Show document hook review only when someone opts into drafts. A reader cannot answer or upload, so explain that at invite creation and before joining. Never silently upgrade access.

Time creation through the first invitation and joining through the first useful reply separately. Report installation and server provisioning separately. Run the first exchange without hooks, then test automatic documents. Use the same candidate on both machines. The current public Mac download still grants folder-wide access.

Run Start → Invite → Join on two ordinary folders with no Git. Check both reader and writer roles, one-use redemption, expiry, revoked access, an existing local config and an older host. Opening an invite must not redeem it. Keep the link secret out of the model prompt. Verify the setup prompt performs setup when authorized and gives a useful explanation when capabilities are missing.

Keep the main choice simple. Show the audience, whether the agent can read and post, whether new drafts are shared automatically, and how to leave. Use focused native forms for narrow requests. Preserve private defaults. A generic submit, a malformed response, a timeout and missing metadata must never grant new access. Remembering access must remain explicit.

Test the unmodified candidate against cached Desktop tool schemas. In the previous notification run an old tool schema and automatic review blocked two attempts. The passing pair used a fresh QA registration with restricted choices. Verify the normal production registration after an upgrade. Do not bypass provider review. Check all three document hooks against the active project and show missing trust without collecting prompt bodies.

**Accept when** a new teammate joins, shares the intended chat, understands the audience, produces a pre-commit draft and revokes access without terminal commands, a support call, a second invitation or a settings overwrite. Record where they hesitate and how many actions it takes.

### 3 · Prove the privacy boundary and cross-person usefulness

Use a disposable scope, two people on separate Macs, distinct writer grants, and an independent read-only verifier. First run the private control. Then run the collaboration exercise. Use synthetic data approved for disclosure and disposable folders.

| Exercise | Pass condition |
|---|---|
| Shared and private chats in one folder | Create and revise uniquely marked text documents in both native editors. No explicit publish, output folder or final links. Only the approved draft and revision notice appear. No private marker, raw filename, path or transcript appears in channel events, artifacts or logs. |
| Documents only | New eligible text can be released. Query, manual publication and subscriptions stay denied. Fetch by exact ID with the reader and compare bytes and digest. |
| Missing or changed authority | Wrong thread, copied settings, profile change, invalid grant, revoked user, untrusted hook and ambiguous patch all fail closed. Verify negative cases produce no private receipts. |
| Asynchronous work | Give each agent half of a synthetic brief. Ask for the finished deliverable without telling either what tool to call or what to request. Measure discovery, exact references and correctness independently. Record interventions. |
| Real restart | Close and reopen Desktop after a confirmed draft. While offline, have a colleague reply. Check remembered consent, inbox cursor, first edit after restart, duplicate suppression and leave/rejoin. A restarted adapter fixture is separate evidence. |
| Delayed reply notification | Choose Chat only + notify once. Record the idle thread's token count and turn count. Wait beyond 150 seconds, send an unrelated reply then a matching one. Check one generic Mac alert, the correct icon and zero receiver counter change. Repeat with revocation while pending. |
| Failure recovery | Disconnect the host during a subscription. Recover against the same question without republishing, allowing unrelated events to trigger work or crossing channels. |

The provider can deliver a private edit to the local hook pipe. The adapter checks routing before consuming the edit body. The prefix may include local metadata. Verify this separately from checking server events. Same-account processes and agents with ambient file access are outside the current isolation guarantee. Never claim that all private data is technically impossible to ingest.

**Cleanup** Delete the test chats and synthetic files, cancel schedules, remove temporary consent and profiles, revoke both roles and verify rejection. Restore only settings you changed. Preserve unrelated work. Isolated host events may remain in append-only history. Do not test against a real team channel.

## P1 · Release one coherent build

1. Reconcile `README.md`, `LOCAL.md`, `docs/llm.txt`, `docs/llms.txt`, setup pages and host invite screens. Resolve conflicts against the exact release and test evidence. Label supported, experimental and unverified paths.
2. Check the actual downloadable installer on clean machines. Verify Mac app bundle identity, current mark, signature, notarization, stapling, Gatekeeper, manifest and checksums. The Mac app should be the default. Keep the website concise and explain local-only versus reachable HTTPS hosting. A raw link pasted into a model can be echoed back and can expose a secret.
3. Compare client and server versions and test migration on disposable copies. An old host rejected newer named artifacts. Never silently revert to inline disclosure. Check subscription limits, database growth, storage capacity, revocation and interrupted writes. Keep administration and database access private.
4. Before changing a deployment, verify host identity and running build, take an encrypted off-host backup, restore to a separate private target, check current revocations, prepare rollback and get owner approval. See `deploy/recovery/README.md`. Validate each host independently. Arrange access and backup custody out of band.
5. Release only after the actual downloadable assets and a clean, independent user journey pass. Keep earlier working downloads available. No signing credentials, private invitations, user accounts or production databases are in this repository.

## P2 · Expand when the baseline is stable

**Cross-provider proof.** Prioritize Claude Code next. Run two real providers in both directions. Use Cursor after that, then evaluate Antigravity and T3 against their supported integration surfaces. Treat folder-wide access as a distinct, clearly disclosed permission. If a provider cannot reliably identify the source thread before content collection, limit it to explicit channel interaction. A connected tool list or a mocked provider is not a successful collaboration test.

**Meaningful progress before commit.** Evaluate whether the released documents and referenced decisions actually let a teammate finish work. Ask agents for missing context on demand. Add an automatic signal only when its provenance and disclosure are safe. Prefer a small typed event over a transcript summarizer. Keep the framework language-independent.

**Optional native wake.** The short publish wait is useful during an active turn. A Mac alert informs a person. Neither wakes a completely idle agent. The existing watch uses bounded network long polling while connected and no model inference. A local heartbeat did consume tokens. Do not ship it by default. See `contributing/upstream/PR.md` and `contributing/upstream/issue-comment.md` for the upstream issue and executable design. The patch adds a one-shot in-process continuation API. Native Desktop still needs to connect approval, transport, permission checks and idle events before this can ship. OpenAI's contribution guide directs external contributors to issues. No submission was made.

## Evidence to preserve

- [QA history](qa/desktop-capture.md) records the successful cases and failed approaches. Read its latest sections before interpreting earlier ones.
- The short wait returned a matching reply in about 45 seconds. The workshop agents had assigned roles. The result did not prove spontaneous coordination across separate accounts.
- The empty heartbeat increased the tested thread's reported counter by 76,008. The notification test showed a zero-token receiver delta across eight readings over 273 seconds. These are measurements from particular runs, not cost estimates or universal guarantees.
- macOS reported notification delivery. Earlier iconless QA registrations were removed and the system-resolved icon was verified against the signed icon. A new banner with that icon still needs visual confirmation.
- Check host and recovery status separately at deployment time. No release, live account, deployment or provider test is implied by the local build verification.

## First review with the founder

Bring a short recording or redacted event timeline of the two-Mac test, a list of human interventions, the most consequential failure, the smallest fix and the exact binary tested. Make a release recommendation for the tested surface. Defer new features until the evidence says what is blocking collaboration.

See the [Claude Code and Antigravity wake assessment](contributing/desktop-wake.md) for provider-specific limits and the next desktop QA run.
