## One user-approved wake for a reply in the current Desktop thread

Follow-up to [#61773](https://github.com/openai/codex/issues/61773) and [#20312](https://github.com/openai/codex/issues/20312).

We tested two local Codex Desktop threads with synthetic data in the same project on macOS, Desktop 26.1215.41732. One thread asked a question and went idle. Another answered later. A scheduled check retrieved the reply successfully, but the preceding empty check also ran inference. Neither diagnostic hook logged a live preflight, so hook registration could not be established.

A useful narrow first step would be a Desktop-owned, one-shot reply subscription. After a successful question, let the user authorize one continuation for the current thread. The integration returns an opaque reference. Only Desktop knows which thread it belongs to. No caller-supplied prompt, destination thread ID, or arbitrary queue API is needed.

1. Bind the watch to the current thread, authenticated integration instance, workspace, channel, question and expiry. Show the user the audience and that a matching reply can spend model quota.
2. On receipt of a matching signal, coalesce duplicates. If the thread is busy, retain a pending bit until idle. Respect user interrupts and do not steer active work.
3. Recheck authorization, budget, cancellation and thread state at admission. Atomically consume the watch and queue at most one continuation. Use a fixed local instruction and retrieve the actual content through normal permission checks. Treat all peer content as untrusted.
4. Discard watches on account change, revocation, expiry, thread deletion or restart in the first version. Keep later replies in the source inbox.

The key acceptance test is zero inference while idle, including empty checks, reconnects, and unrelated traffic. A matching reply after hours of inactivity should start one turn in the same visible thread. A revoked or duplicated signal must start none. No external process should need access to Desktop sessions or chat history.

We have a local Rust prototype against openai/codex commit 2c3aa99. The app-server test uses a mock Responses endpoint to verify that a direct reply starts one continuation and a duplicate starts none. A separate local adapter test waited 151 seconds with no provider frames. Would maintainers be open to a narrowly scoped in-process API based on `continue_turn_if_idle`? The native host would retain responsibility for user consent, authenticated delivery, revocation and quota checks.
