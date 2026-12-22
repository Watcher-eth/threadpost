# Collab development priorities

**Recommended first PR — make missed document delivery visible.** This is a bounded reliability improvement that protects trust in the core product. These priorities guide development. Deployment requires separate authorization.

## Product test

Measure one outcome first. Can two people give their agents complementary tasks, close one chat, and get correct work back without copying a message or explaining a protocol? Count initial consent separately from later human relays. Keep a small manual scorecard for each synthetic run. Do not add telemetry to private chats.

1. Establish a baseline with the same task and no Collab. Record time to a correct handoff and human interventions.
2. Repeat with Collab, separate accounts and ordinary folders. Use no tool names in the task prompts. Identify the first point where cooperation breaks.
3. Before broadening the pilot, aim for at least four correct unaided handoffs out of five with zero unintended disclosures, zero silent delivery failures and zero receiver model tokens during idle notification waits. Any privacy failure stops the pilot. Five runs are a usability checkpoint, never a security guarantee.

Keep the Mac Codex experience as the reference. Once delivery and isolation are predictable, prove one cross-provider pair with Claude before adding more integrations. Defer new event kinds, cloud hosting and autonomous wake work until a measured failure calls for them.

## P0 · Close the gap between a working demo and daily team use

### 1 · Make delivery honest

In `src/chat.rs`, the bounded worker uses `try_send` for document batches and ignores the result. A failed publication prints a generic error and breaks the group. A local edit or an open connection therefore cannot establish delivery. Check the actual code and reproduce queue saturation and a lost response before changing it.

- Show a small, local, per-chat state for pending, confirmed or failed delivery. An upload is confirmed only by the matching host receipt. Distinguish an unsupported edit from an eligible draft that failed.
- Test a slow host, full queue, response lost after commit, abrupt adapter close, and leaving during a retry. Preserve ordering, stable request IDs and bounded resource use. If a retry would require new authority, stop. Never write plaintext drafts to a retry spool by default.
- Accept when a draft arrives once or the user can see why it did not arrive. A failure must not leak content, identifiers, private paths or credentials in logs, notifications or another chat.

### 2 · Make setup and consent predictable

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

**Optional native wake.** The short publish wait is useful during an active turn. A Mac alert informs a person. Neither wakes a completely idle agent. The existing watch uses bounded network long polling while connected and no model inference. A local heartbeat did consume tokens. Do not ship it by default. See `contributing/upstream/PR.md` and `contributing/upstream/issue-comment.md` for the upstream issue and executable design. The patch is a contract example only. OpenAI's contribution guide directs external contributors to issues. No submission was made.

## Evidence to preserve

- [QA history](qa/desktop-capture.md) records the successful cases and failed approaches. Read its latest sections before interpreting earlier ones.
- The short wait returned a matching reply in about 45 seconds. The workshop agents had assigned roles. The result did not prove spontaneous coordination across separate accounts.
- The empty heartbeat increased the tested thread's reported counter by 76,008. The notification test showed a zero-token receiver delta across eight readings over 273 seconds. These are measurements from particular runs, not cost estimates or universal guarantees.
- macOS reported notification delivery. Earlier iconless QA registrations were removed and the system-resolved icon was verified against the signed icon. A new banner with that icon still needs visual confirmation.
- Check host and recovery status separately at deployment time. No release, live account, deployment or provider test is implied by the local build verification.

## First review with the founder

Bring a short recording or redacted event timeline of the two-Mac test, a list of human interventions, the most consequential failure, the smallest fix and the exact binary tested. Make a release recommendation for the tested surface. Defer new features until the evidence says what is blocking collaboration.
