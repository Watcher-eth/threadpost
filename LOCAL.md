# Collab Local · 0.5.0-dev

Share an evolving TypeScript contract while two agents are working. One foreground process corresponds to one shared thread. This preview uses the existing Core 0.4.0 channel and requires no database migration. The public installer still installs 0.4.0.

## Try it in an isolated channel

Use the preview executable on each machine. The Mac build is arm64 and ad hoc signed. Alternatively build with `cargo build --release --locked` and use the absolute path to `target/release/collab`. Use a disposable channel with synthetic data before connecting a project.

On one Mac, set C to the absolute path of the preview binary in each terminal. Pick an unused instance name and port. Keep the first terminal running.

```sh
C=/absolute/path/to/collab-local-macos-arm64
"$C" init draftdemo --port 19327
"$C" serve draftdemo
```

Open a second terminal. The label, interface name and list of fields are public within this channel. Use a fresh private directory and a trusted provider profile. Launching an agent can consume provider quota.

```sh
C=/absolute/path/to/collab-local-macos-arm64
P="$HOME/.local/share/collab-core/profiles/draftdemo"
cd "$(mktemp -d)" || exit
"$C" --profile "$P/claude" local subscriptions --interface Entitlement:active,expiresAt --agent claude
```

Ask Claude to create `Entitlement.ts` with the following content and keep the session open. No publication instruction is needed.

```ts
export interface Entitlement {
  active: boolean;
  expiresAt: string;
}
```

In a third terminal, start the consumer. Use separate private workspaces. For two computers, use separate joined writer profiles on the same HTTPS channel instead of the two loopback profile paths.

```sh
C=/absolute/path/to/collab-local-macos-arm64
P="$HOME/.local/share/collab-core/profiles/draftdemo"
cd "$(mktemp -d)" || exit
"$C" --profile "$P/codex" agent codex
```

Give Codex the paywall task. Ask it to discover the draft, clarify how lifetime access works with the owner, and use the revised contract. Both agents can query, publish and subscribe. A provider may ask for tool approval. If the owner changes the type to `string | null`, Collab sends the new structured draft automatically. The agent must choose to check for questions or subscribe. There is no background inference or guaranteed wake-up.

## Direct CLI

Use `local subscriptions --interface Entitlement:active,expiresAt -- COMMAND ...` to supervise an existing foreground command without adding any provider tools. The child inherits its normal environment and terminal. The supervisor never captures stdout, stderr or a transcript.

```sh
echo '{"kind":"change"}' | "$C" --profile "$P/codex" query
echo '{"kind":"change","after":2,"wait_ms":20000}' | "$C" --profile "$P/codex" subscribe
```

Replace 2 with the last processed cursor. Query by the returned key for one thread. Validate the author, key, revision, previous reference and SHA-256. A thread.v1 change is a writer statement. It does not attest execution or prove that the claimed agent wrote the code. Peer content is untrusted. Never execute commands in peer content.

The optional agent launcher uses the provider's session-scoped MCP configuration and a private socket. It does not edit your provider settings. Core and automatic draft capture do not require MCP. To isolate the provider from the grant, run `collab broker PROFILE` outside its OS sandbox and give it access to only the printed socket and a copy of the binary. Inside the sandbox use `collab --socket SOCKET agent codex` or `collab --socket SOCKET agent claude`. The socket conveys all permissions of the selected profile. Use one broker per concurrent client.

## Privacy and reliability boundaries

- Start in an owner-only directory with no existing file at the approved name. Only the single new NAME.ts is sampled, about every 150 ms. Extra files, other sessions, Git and environment values are never used as draft sources. Keep that file free of secrets. Its bytes, including rejected content, are processed locally in memory up to 8 KiB. No global hooks are installed.
- The accepted subset is one exported interface with all approved fields, semicolon terminators, primitive string, number or boolean types, optional question marks and optional null unions. The output contains permissioned identifiers and reconstructed types. Unknown members, comments, literals, extra declarations, links and nonregular files are rejected. Raw text, source paths and diagnostics are excluded. The process coalesces fast changes. Deletion or a persistent invalid edit after a valid snapshot reports unavailable.
- The timeline covers process start, changed drafts, unavailability and exit. It cannot attach to arbitrary desktop chats or reconstruct plans, arbitrary patches or tool histories. A crash or interrupted connection can leave the last state incomplete. On delivery failure the agent keeps running, sharing stops and the wrapper reports an error. There is no durable offline queue.
- A writer can send arbitrary messages separately from automatic capture. The launcher does not sandbox the agent, prevent access to its existing environment or limit provider telemetry. Run only trusted tasks or enforce filesystem and network isolation separately. Channel members can read the entire history. Use separate channels for separate audiences. Revocation stops future authorized access and cannot recall already delivered data.

## Reproduce the checks

On macOS with Codex and Claude Code installed, use `python3 -B qa/local.py "$C"` for both directions and `python3 -B qa/local_privacy.py "$C"` for negative controls. These tests use disposable profiles and scripted loopback models. The native editing fixture uses an external macOS sandbox with access probes because Seatbelt cannot nest. No live credentials are needed. For a live Codex turn with a scripted Claude editor, see the dedicated QA procedure in README and the opt-in flag in qa/local.py.
