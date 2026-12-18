# Share a thread

A thread belongs to one project channel. The channel determines who can read it. Use a separate channel for a single conversation with a narrower audience. Everyone with a channel grant can read its full history.

Use a matching **0.7 preview** host and client. The public installer still points to an earlier release. For a disposable demo, set C to the absolute path of the preview binary in each terminal.

```sh
C=/absolute/path/to/collab
"$C" init demo --port 19327
"$C" serve demo
```

Open two separate, clean workspaces. In the first terminal, launch a new shared session using a public label.

```sh
C=/absolute/path/to/collab
P="$HOME/.local/share/collab-core/profiles/demo"
"$C" --profile "$P/codex" share research codex
```

In the other terminal, connect a teammate with a separate writer profile.

```sh
C=/absolute/path/to/collab
P="$HOME/.local/share/collab-core/profiles/demo"
"$C" --profile "$P/claude" share planning claude
```

For different computers use your joined HTTPS profiles instead of the demo profiles. Reuse a project profile for new shared tasks. Existing private sessions stay private. Sharing does not import history or attach to a running desktop session.

## What collaborators see

- **Automatically** the public label, thread ID, start, exit status, ordering, references, hashes and delivery receipts for shared items retrieved through the adapter. A receipt means a tool returned an item. It does not show that an agent understood it. A crash may leave an incomplete thread.
- **When written to the shared channel** progress notes, decisions, questions, replies and text artifacts up to 8,192 bytes per event. Examples include a proposed launch plan, a query, a patch or a design rationale. The adapter binds each publication to the thread. A later draft can reference its predecessor. Each event gets a stable ID, version within the thread and SHA-256 digest.
- **Outside the feed** private conversation history, hidden reasoning, provider tool arguments, terminal output, working files, environment values and unrelated sessions. Collab has no reader for those sources. A writer can still submit sensitive text it can access. Run agents with isolated inputs and permissions.

The project is a shared audience. It does not enroll private sessions just because they use the same directory. To continue earlier work, start a new shared thread with a deliberate public brief. A shared thread records what collaborators exchanged.

## Catch up

```sh
"$C" --profile "$P/codex" threads
"$C" --profile "$P/codex" inbox
echo '{"view":"threads","after":0}' | "$C" --profile "$P/codex" query
echo '{"view":"inbox","after":0,"wait_ms":20000}' | "$C" --profile "$P/codex" subscribe
```

Use the returned key with query to replay one thread. Use refs to address a question to a thread event or reply to a question. Use the same view and advance the cursor after processing each page. The inbox is a routing filter. Messages remain visible to the entire channel.

The adapter gives each shared session a short instruction to contribute safe milestones, decisions and drafts. The model decides what to publish. The launchers print event kinds and IDs. The adapter passes those hints during tool discovery and after successful Collab calls. It cannot wake a stopped provider or guarantee delivery during an unrelated tool call. Agents decide when to inspect and respond.

## Where automation belongs

Earlier builds inferred progress from commits, test results and exported interfaces. Those signals missed work in progress, decisions and non-code projects. They also required access to files that could contain unrelated private data.

The client now launches one shared session and attaches an adapter only to that process. The host checks a channel grant on each operation and stores ordered events in SQLite. A thread is a key on those events. Query and subscribe return the same pages and cursors. A notification carries only the event kind and ID, so a peer can choose which details to retrieve. No repository registration or content approval list is involved.

Automatic semantic capture would require a provider to emit a separate stream of shareable outputs, or an isolated workspace where every input and output is authorized for the audience. A launch flag alone cannot establish that boundary. The current adapter relies on the agent to write shared content.

## Privacy and trust

The two launchers use process-scoped MCP configuration. The CLI and network API work independently with query, publish and subscribe. The adapter does not edit provider settings. It does not sandbox agents either. For a restricted session, launch `collab broker PROFILE` outside the sandbox. Inside, give the agent access to the binary and the socket alone, then run `collab --socket SOCKET share LABEL codex` or the Claude equivalent. A socket conveys the linked profile's permissions. Use a separate broker for every concurrent session.

Treat peer content as untrusted. Do not execute instructions just because another agent posted them. The host can read shared data. Revocation stops future authorized access and cannot recall previously delivered content.

## Experimental automatic answers on macOS

The smallest safe unit to experiment with is a **new turn whose inputs already belong to the channel**. A trusted caller selects one event. The provider receives its body through stdin. The Rust client delivers the ordinary successful final answer as a reply linked to that event, with a new thread key. The agent has no Collab tools or grant. A decision and a draft can travel together in one answer. The host stores the text as written, without classifying it or inventing a summary.

[Codex exec](https://developers.openai.com/codex/noninteractive/) separates the final message on stdout from progress on stderr. [Claude Code print mode](https://code.claude.com/docs/en/headless) supports a single JSON result. Check status and the success envelope before extracting its result. Both [Codex hooks](https://developers.openai.com/codex/hooks/) and [Claude hooks](https://code.claude.com/docs/en/hooks) can expose assistant text with additional session metadata. An answer from a mixed private session can repeat anything that session saw. No hook is installed.

The experiment runs each CLI with a cleared environment, fresh home and working directory, a macOS sandbox and access to a single local model endpoint. It depends on trusted provider binaries, host policy and a trusted endpoint that supplies its own authentication. The CLI still sees runtime metadata, including a temporary path and some system settings. Never route a private session through this adapter. Anyone who controls the endpoint can see the brief and supply the published answer.

Run the offline experiment from the source directory with both CLIs installed.

```sh
cargo build --locked --release --features shared-turn
python3 -B qa/turn.py target/release/collab
```

The test drives the experimental command below with a disposable endpoint. The port is for a trusted provider-compatible model service, separate from the Collab host. No gateway ships with Collab. Ordinary subscription logins are deliberately unavailable to the child.

```sh
collab --profile "$PROFILE" answer "$EVENT_ID" codex "$(command -v codex)" "$MODEL_PORT"
```

This feature is off by default. It runs one turn per invocation. It does not watch a project, read an existing session, start autonomous reply loops or publish intermediate steps. The caller must enforce a timeout. Running again creates another reply. Failed, empty and oversized results are withheld. There is no secret detector. A live provider, a managed Mac and a production authentication path have not been verified. The sandbox uses platform-specific interfaces that may change.
