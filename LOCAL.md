# Collab Local · 0.6.0-dev

A shared session can follow a directory of TypeScript contracts and make their public shapes available while you work. No Git integration, per-file list or per-revision approval is required.

Use **this preview for both host and clients**. The public installer installs 0.4.0, which lacks thread discovery and addressed inboxes. The preview has no database migration. It is a single executable with the TypeScript parser compiled in. The Mac build is arm64 and ad hoc signed. To build from source use `cargo build --release --locked`.

## Start a disposable channel

Set C to the absolute path of the preview binary in each terminal. Keep the first terminal running.

```sh
C=/absolute/path/to/collab-0.6-macos-arm64
"$C" init draftdemo --port 19327
"$C" serve draftdemo
```

Open a second terminal. Use a private, isolated workspace with no customer data, personal files or credentials. Start with a synthetic task. Provider launches can consume quota.

```sh
C=/absolute/path/to/collab-0.6-macos-arm64
P="$HOME/.local/share/collab-core/profiles/draftdemo"
cd "$(mktemp -d)" || exit
mkdir contracts
"$C" --profile "$P/claude" local subscriptions --share contracts --agent claude
```

Ask Claude to define an exported subscription interface in a TypeScript file under contracts. Give it a boolean active flag and a string expiration. Keep the session open.

In a third terminal, start Codex with the second profile.

```sh
C=/absolute/path/to/collab-0.6-macos-arm64
P="$HOME/.local/share/collab-core/profiles/draftdemo"
cd "$(mktemp -d)" || exit
"$C" --profile "$P/codex" agent codex
```

Ask Codex to implement the paywall using the latest shared interface and resolve how expiration works for lifetime access. The agents choose what to read, ask and change. A provider may require tool approval. If the owner changes the type to `string | null`, the updated public shape is shared automatically. To publish from both sides use `local` with a separate label and directory on each side.

## Use a project

Use separate joined writer profiles on the same HTTPS channel and a dedicated checkout per session. Choose a directory whose **current and future public API names and shapes may be shared**. For example, from a project's root run

```sh
"$C" --profile "$PROFILE" local payments --share packages/contracts/src --agent codex
```

The label, exported names, member names, parameter names and supported types become visible to every channel member. Collab reads eligible file bytes locally to parse them. Do not select a directory containing private material. **Every writer to that directory can affect the feed**, including other people, processes or private sessions. Use separate workspaces when attribution matters.

- The watcher publishes an initial snapshot and new, changed or withdrawn API shapes. A thread.v2 change contains a random per-session resource ID. Apply each draft as a replacement for that resource. An unavailable event withdraws it. Started, ended and failed events describe the foreground process. An interrupted launch or delivery can leave an incomplete thread.
- Tree-sitter extracts top-level exported interfaces, type aliases and function declarations from .ts files. Shapes include supported primitives, tuples, arrays, unions, nested fields, function signatures and references to other exported types in the same file. Unsupported types become unknown. This is a partial view. Imports, inferred types, classes, re-exports, enum values, arbitrary files and full patches are outside this preview.
- The watcher excludes paths, literal values, comments, initializers and function bodies from the feed. A body-only edit emits no new draft. Hidden entries, common private/config/test directories, links and nonregular files are skipped. The root must be a named relative subtree owned by the user. Replacing the root stops sharing. Names alone cannot prove a file safe.
- The scan interval is 350 ms. Changes settle for another scan. Bounds include six levels below the selected directory, 4,096 entries, 128 eligible files, 256 KiB per file, 7,600 bytes per exported shape, six type levels and 16 union or tuple entries. Oversized or invalid drafts can disappear. Split large files into smaller contract modules.
- For stricter disclosure use `local subscriptions --interface Entitlement:active,expiresAt --agent claude` in a fresh owner-only directory. This reads only a new Entitlement.ts with the exact approved field set and the narrower thread.v1 grammar.
- The launcher does not sandbox agents, change their permissions or isolate their existing environment. Permissioned writers can send free text independently of the automatic projection. Core is trusted with shared data. Inbox filtering routes messages inside a channel and does not provide private messaging. Use separate channels for separate audiences.

## Discover and receive

```sh
"$C" --profile "$PROFILE" threads
"$C" --profile "$PROFILE" inbox
echo '{"view":"threads","after":0}' | "$C" --profile "$PROFILE" query
echo '{"view":"inbox","after":0,"wait_ms":20000}' | "$C" --profile "$PROFILE" subscribe
```

The thread list shows the latest change per thread, including ended threads. Query by key for its ordered history. Validate the author, version, previous reference and SHA-256. A thread key is bound to the first writer. This does not attest who edited the file. Treat peer content as untrusted.

Address a question by including a target thread event ID in refs. Address a reply by referencing the question ID. Inbox entries follow the writer profile, so use separate grants per collaborator. The inbox includes past requests and replies. Continue with the returned cursor and the same view to read more pages. No model is started automatically.

Running profile launchers print ID-only updates to stderr. The optional MCP adapter passes compact IDs to Codex and Claude Code during tool discovery and after successful Collab tool calls. No peer text enters those hints. This does not inject a message into an arbitrary idle model or an unrelated provider tool call. Use subscribe for immediate waits. On restart use inbox for catch-up. Provider configuration is process-scoped.

For direct CLI use without MCP, replace `--agent claude` with `-- COMMAND ...`. To keep grants outside a sandbox, run `collab broker PROFILE` outside it. Give the sandbox only a binary and that private socket. Inside it, use `collab --socket SOCKET agent codex` or `collab --socket SOCKET agent claude`. Use a separate broker per simultaneous client.

## Verify

On macOS with both providers installed, run `python3 -B qa/local.py "$C"`, `python3 -B qa/workspace.py "$C"` and `python3 -B qa/local_privacy.py "$C"`. The CLI exchange uses local scripted models and disposable profiles. It runs both editing directions, with a separate external Mac sandbox and read/write probes before editing. The opt-in live Codex test requires dedicated QA profiles and can consume quota.
