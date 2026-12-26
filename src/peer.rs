//! Desktop hook identity is per invocation. Never infer it from the MCP process.
#[path = "cursor.rs"]
mod cursor;
use super::*;
use access::{consent_path, digest, thread};
use std::os::fd::{AsFd, AsRawFd};

#[cfg(test)]
#[path = "reply_tests.rs"]
mod reply_tests;
#[path = "claude_wake.rs"]
mod wake;

const DENY: &str = "No verified chat approval";
const TTL: Duration = Duration::from_secs(30);

fn settings(app: &str) -> R<(&'static str, &'static str)> {
    match app {
        "cursor" => Ok((".cursor/mcp.json", ".cursor/hooks.json")),
        "claude" => Ok((".mcp.json", ".claude/settings.local.json")),
        "antigravity" => Ok((".agents/mcp_config.json", ".agents/hooks.json")),
        _ => Err(DENY.into()),
    }
}
fn cursor_prefix(folder: &str) -> String {
    format!("collab_{}_", &folder[..12])
}
fn config(profile: &Path, folder: &str, app: &str, wake_enabled: bool) -> R<[Value; 2]> {
    let exe = env::current_exe()?;
    let mut server = json!({"command":exe,"args":["--profile",profile,"thread-tools",app,folder]});
    let claude = app == "claude";
    let quote = |p: &Path| format!("'{}'", p.to_string_lossy().replace('\'', "'\"'\"'"));
    if app == "cursor" {
        let prefix = cursor_prefix(folder);
        let hook = |kind: &str| {
            format!(
                "{} --profile {} thread-hook cursor {folder} {kind}",
                quote(&exe),
                quote(profile)
            )
        };
        let rule = |op: &str, kind: &str| json!({"command":hook(kind),"matcher":format!("^MCP:(mcp_collab_)?{prefix}{op}$"),"failClosed":true,"timeout":5});
        return Ok([
            json!({"mcpServers":{"collab":server}}),
            json!({"version":1,"hooks":{
                "preToolUse":[rule("share_chat","share"),rule("(leave_chat|query|publish|subscribe)","call")],
                "afterFileEdit":[{"command":hook("notice"),"timeout":4}]
            }}),
        ]);
    }
    let (prefix, edit) = if claude {
        server["type"] = json!("stdio");
        ("mcp__collab__", "^(Write|Edit)$")
    } else {
        for op in ["share_chat", "leave_chat", "query", "publish", "subscribe"] {
            server["tools"][op] = json!({"eager":true});
        }
        ("mcp_collab_", "^(write_file|edit_file)$")
    };
    let entry = |matcher: String, kind: &str| {
        let command = format!(
            "{} --profile {} thread-hook {app} {folder} {kind}",
            quote(&exe),
            quote(profile)
        );
        json!({"matcher":matcher,"hooks":[{"type":"command","command":command,"timeout":15}]})
    };
    let mut rules = json!({"PreToolUse":[entry(format!("^{prefix}share_chat$"),"share"),entry(format!("^{prefix}(leave_chat|query|publish|subscribe)$"),"call")],"PostToolUse":[entry(edit.into(),"edit")]});
    if claude && wake_enabled {
        wake::register(&mut rules, &exe, profile, folder);
    }
    Ok([
        json!({"mcpServers":{"collab":server}}),
        if claude {
            json!({"hooks":rules})
        } else {
            json!({"collab":rules})
        },
    ])
}
pub(super) fn install(profile: &Path, project: &Path, app: &str) -> R<()> {
    let (tools, hooks) = settings(app)?;
    let [server, rules] = config(profile, &local::folder_id(project), app, true)?;
    let path = project.join(hooks);
    check(
        path.parent().unwrap().canonicalize()? == path.parent().unwrap(),
        DENY,
    )?;
    save(&path, &serde_json::to_vec(&rules)?)?;
    if let Err(e) = save(&project.join(tools), &serde_json::to_vec(&server)?) {
        if read(&path).ok() == Some(rules.to_string()) {
            let _ = fs::remove_file(path);
        }
        return Err(e);
    }
    Ok(())
}

struct Connection<'a> {
    app: &'a str,
    profile: &'a Path,
    root: PathBuf,
    origin: String,
    grant: String,
}
impl<'a> Connection<'a> {
    fn open(profile: &'a Path, app: &'a str, folder: &str) -> R<Self> {
        let root = env::current_dir()?.canonicalize()?;
        check(
            local::folder_id(&root) == folder && !profile.starts_with(&root),
            DENY,
        )?;
        let (origin, grant) = client::credentials(profile)?;
        let c = Self {
            app,
            profile,
            root,
            origin,
            grant,
        };
        c.verify()?;
        Ok(c)
    }
    fn verify(&self) -> R<()> {
        let (tools, hooks) = settings(self.app)?;
        let folder = local::folder_id(&self.root);
        let configs = config(self.profile, &folder, self.app, true)?;
        for (rel, want) in [tools, hooks].into_iter().zip(configs) {
            let path = self.root.join(rel);
            check(path.canonicalize()? == path, DENY)?;
            let actual = read(&path)?;
            // Previously installed profiles retain their exact hooks and normal chat access.
            if actual.as_bytes() != serde_json::to_vec(&want)? {
                check(
                    self.app == "claude"
                        && rel == hooks
                        && actual.as_bytes()
                            == serde_json::to_vec(
                                &config(self.profile, &folder, self.app, false)?[1],
                            )?,
                    DENY,
                )?;
            }
        }
        check(
            client::credentials(self.profile)? == (self.origin.clone(), self.grant.clone()),
            DENY,
        )
    }
    fn consent(&self, key: &str) -> PathBuf {
        consent_path(self.profile, &self.root, key, false)
    }
    fn key(&self, id: &str) -> String {
        thread(&self.origin, &self.grant, self.app, id)
    }
    fn approve(
        &self,
        key: &str,
        suffix: &str,
        choose: impl FnOnce(&str, &str) -> R<String>,
    ) -> R<Value> {
        let path = self.consent(key);
        let channel = read(&self.profile.join("channel"))?;
        check(valid(&channel), DENY)?;
        if !path.try_exists()? {
            let reader = self.profile.join("read-only").try_exists()?;
            let wake = !reader && self.app == "claude" && self.has_wake_hooks()?;
            let wait = !reader && matches!(self.app, "antigravity" | "cursor");
            let buttons = if reader {
                "Cancel|Chat only"
            } else if self.app == "cursor" {
                "Cancel|Chat only|Chat + edit notices|Chat + wait prompts"
            } else if wake {
                "Cancel|Chat only|Chat + documents|Chat + wake prompts"
            } else if wait {
                "Cancel|Chat only|Chat + documents|Chat + wait prompts"
            } else {
                "Cancel|Chat only|Chat + documents"
            };
            let note = if reader {
                "Read full channel history only."
            } else if self.app == "cursor" {
                "Chat can read channel history and post. Members see receipts and recent availability. Edit notices send only “Edit reported” once per editing turn. No file names or contents."
            } else {
                "Chat can read history and send messages and receipts. Members see availability for 60 seconds after use. Documents also sends new supported text drafts and revisions automatically. Use team-safe input."
            };
            let hint = if wake {
                " With wake prompts you review each question before sending and can allow one automatic follow-up. No documents in this mode."
            } else if wait {
                " With wait prompts you review each question and can keep the tool open for a reply for up to two minutes. No documents or automatic wake."
            } else {
                ""
            };
            let choice = choose(
                buttons,
                &format!(
                    "Remember {} chat …{suffix} on this Mac?\n{}\n{channel} at {}\n\n{note}{hint} Stop anytime in Collab → Chat access.",
                    self.app,
                    self.root.display(),
                    self.origin
                ),
            )?;
            let mode = match choice.as_str() {
                "Chat only" => "chat",
                "Chat + wait prompts" if wait => "wait",
                "Chat + wake prompts" if wake => "ask",
                "Chat + edit notices" if !reader && self.app == "cursor" => "progress",
                "Chat + documents" if !reader && self.app != "cursor" => "both",
                _ => return Err(DENY.into()),
            };
            self.verify()?;
            check(read(&self.profile.join("channel"))? == channel, DENY)?;
            access::forget_checkpoints(&path)?;
            let label = path.with_extension("access");
            if label.try_exists()? {
                fs::remove_file(&label)?;
            }
            save(
                &label,
                json!([self.app, suffix, local::folder_id(&self.root)])
                    .to_string()
                    .as_bytes(),
            )?;
            save(&path, mode.as_bytes())?;
        }
        Ok(json!({"access":mode(&path)?,"remembered":true}))
    }
    fn question_head(&self) -> R<i64> {
        // A retry can return a prior commit. Never arm on a historical reply.
        let page = client::post(
            &self.origin,
            &self.grant,
            "v1/query",
            json!({"view":"context","limit":1}),
            client::roots(self.profile)?.as_deref(),
        )?;
        let head = page[if page["more"] == false {
            "cursor"
        } else {
            "head"
        }]
        .as_i64()
        .filter(|v| *v >= 0)
        .ok_or(DENY)?;
        Ok(head)
    }

    fn review_wait(
        &self,
        args: &Value,
        suffix: &str,
        choose: impl FnOnce(&str, &str) -> R<String>,
    ) -> R<Option<i64>> {
        let channel = read(&self.profile.join("channel"))?;
        let text = args["body"].as_str().ok_or(DENY)?;
        check(
            valid(&channel)
                && !self.profile.join("read-only").try_exists()?
                && collab::mcp::join_action(&json!({"question":text})).is_some(),
            DENY,
        )?;
        let answer = choose(
            "Cancel|Send only|Send + wait once",
            &format!(
                "{} chat …{suffix} · {channel} at {}\n\nSend to all members?\n“{text}”\n\nWait once keeps this tool open for up to two minutes for a direct reply. The chat can continue using model quota when the tool returns, even on timeout. No later wake.",
                if self.app == "cursor" {
                    "Cursor"
                } else {
                    "Antigravity"
                },
                self.origin
            ),
        )?;
        self.verify()?;
        check(
            read(&self.profile.join("channel"))? == channel
                && !self.profile.join("read-only").try_exists()?,
            DENY,
        )?;
        match answer.as_str() {
            "Send only" => Ok(None),
            "Send + wait once" => self.question_head().map(Some),
            _ => Err(DENY.into()),
        }
    }

    // Never put profile credentials, chat IDs or arguments in the tool proof.
    fn ticket(&self, token: &str) -> PathBuf {
        self.profile.join(format!(
            "call-{}",
            digest(format!(
                "{}/{}/{token}",
                self.app,
                local::folder_id(&self.root)
            ))
        ))
    }
    fn issue(&self, id: &str, op: &str, args: &Value, tool_id: &str) -> R<String> {
        let key = self.key(id);
        let generation = if op == "share_chat" {
            0
        } else {
            generation(&self.consent(&key))?
        };
        let token = format!("{}{}", nonce()?, nonce()?);
        if self.app == "claude"
            && op == "publish"
            && args["kind"] == "question"
            && mode(&self.consent(&key))? == "ask"
        {
            wake::prepare(&self.consent(&key), &token, tool_id, generation)?;
        }
        let record = json!([
            key,
            &id[28..],
            generation,
            digest(json!([op, args]).to_string())
        ]);
        save(&self.ticket(&token), record.to_string().as_bytes())?;
        Ok(token)
    }
    fn call(
        &self,
        op: &str,
        mut args: Value,
        live: &mut std::collections::HashMap<String, access::Discovery>,
        choose: impl FnOnce(&str, &str) -> R<String>,
    ) -> R<Value> {
        let started = std::time::Instant::now();
        self.verify()?;
        let token = args
            .as_object_mut()
            .and_then(|a| a.remove("collab_proof"))
            .ok_or(DENY)?;
        let token = token.as_str().ok_or(DENY)?;
        let file = self.ticket(token);
        let record = read(&file)?;
        let age = file.metadata()?.modified()?.elapsed()?;
        fs::remove_file(file)?; // Only one racing consumer can succeed.
        let (key, suffix, issued, hash): (String, String, u64, String) =
            serde_json::from_str(&record)?;
        check(
            age < TTL && hash == digest(json!([op, args]).to_string()),
            DENY,
        )?;
        if op == "share_chat" && args == json!({}) {
            let fresh = !self.consent(&key).try_exists()?;
            let mut receipt = self.approve(&key, &suffix, choose)?;
            if fresh && !self.profile.join("read-only").try_exists()? {
                let path = self.consent(&key);
                let before = generation(&path)?;
                live.entry(key.clone()).or_default().attach(
                    self.profile,
                    (&self.origin, &self.grant),
                    &key,
                    op,
                    &mut receipt,
                );
                check(generation(&path)? == before, DENY)?;
            }
            return Ok(receipt);
        }
        let path = self.consent(&key);
        check(generation(&path)? == issued, DENY)?;
        if op == "leave_chat" && args == json!({}) {
            revoke(&path)?;
            if live.remove(&key).is_some() {
                let _ = client::post_with_timeout(
                    &self.origin,
                    &self.grant,
                    "v1/query",
                    json!({"view":"context","viewer":key,"presence":false}),
                    client::roots(self.profile)?.as_deref(),
                    Duration::from_secs(1),
                );
            }
            return Ok(json!({"access":"private"}));
        }
        let body = local::tool_args(op, args, Some(&key)).map_err(|_| DENY)?;
        let mut pending = None;
        let mut wait_after = None;
        if op == "publish" && body["kind"] == "question" {
            match (self.app, mode(&path)?.as_str()) {
                ("claude", "ask") => {
                    pending = self.review_wake(&path, token, &body, &suffix, choose)?
                }
                ("antigravity" | "cursor", "wait") => {
                    wait_after = self.review_wait(&body, &suffix, choose)?
                }
                _ => {}
            }
        }
        let preview = body["view"] != "context";
        let mut result = local::exchange_with(&key, op, body, |name, payload| {
            self.verify()?;
            check(generation(&path)? == issued, DENY)?;
            let response = client::post(
                &self.origin,
                &self.grant,
                &format!("v1/{name}"),
                payload,
                client::roots(self.profile)?.as_deref(),
            )?;
            self.verify()?;
            check(generation(&path)? == issued, DENY)?;
            Ok(response)
        })?;
        if let Some(head) = wait_after {
            // Inline only. Keep the committed receipt even on timeout or lost access.
            // Skip discovery so only a numeric reply ID can accompany it.
            let authorized = || -> R<()> {
                self.verify()?;
                check(
                    generation(&path)? == issued
                        && mode(&path)? == "wait"
                        && !self.profile.join("read-only").try_exists()?,
                    DENY,
                )
            };
            let mut reply = None;
            if result["state"] == "committed"
                && let Some(q) = result["id"].as_i64().filter(|id| *id > head)
            {
                let budget = Duration::from_secs(120).saturating_sub(started.elapsed());
                reply = chat::wait_for_notice(q, &key, false, budget, |request, timeout| {
                    authorized()?;
                    client::post_with_timeout(
                        &self.origin,
                        &self.grant,
                        "v1/subscribe",
                        request,
                        client::roots(self.profile)?.as_deref(),
                        timeout,
                    )
                })
                .filter(|_| authorized().is_ok());
            }
            result["reply_id"] = json!(reply);
            return Ok(result);
        }
        if let Some(pending) = pending {
            result["resume_once"] = json!(pending.commit(&result).is_ok());
        }
        if self.app == "claude" && matches!(op, "query" | "subscribe") {
            wake::cancel_if_read(&path, &result);
        }
        if preview && let Some(state) = live.get_mut(&key) {
            state.attach(
                self.profile,
                (&self.origin, &self.grant),
                &key,
                op,
                &mut result,
            );
            check(generation(&path)? == issued, DENY)?;
        }
        Ok(result)
    }
}
pub(super) fn revoke(path: &Path) -> R<()> {
    fs::remove_file(path)?;
    let _ = fs::remove_file(path.with_extension("wake"));
    let _ = fs::remove_file(path.with_extension("access"));
    access::forget_checkpoints(path)
}
fn mode(path: &Path) -> R<String> {
    let v = read(path)?;
    check(
        matches!(v.as_str(), "chat" | "both" | "ask" | "wait" | "progress"),
        DENY,
    )?;
    Ok(v)
}
fn generation(path: &Path) -> R<u64> {
    mode(path)?;
    let m = path.metadata()?;
    Ok(m.ino() ^ (m.ctime() as u64).rotate_left(32) ^ m.ctime_nsec() as u64)
}
pub(super) fn serve(profile: &Path, app: &str, folder: &str) -> R<()> {
    let c = Connection::open(profile, app, folder)?;
    for f in fs::read_dir(profile)? {
        let f = f?;
        if f.file_name().to_string_lossy().starts_with("call-")
            && f.metadata()?
                .modified()?
                .elapsed()
                .is_ok_and(|age| age >= TTL)
        {
            let _ = fs::remove_file(f.path());
        }
    }
    let mut live = std::collections::HashMap::new();
    let prefix = if app == "cursor" {
        cursor_prefix(folder)
    } else {
        String::new()
    };
    collab::mcp::serve_gated(
        &prefix,
        |name, args| {
            c.call(name, args, &mut live, dialog::dialog)
                .map_err(|_| collab::Error::Denied)
        },
        io::stdin().lock(),
        io::stdout().lock(),
    )?;
    Ok(())
}

// Deserialize only the hook envelope and tool fields. Never project transcripts,
// prompts, stdout, or the provider's general context into a channel event.
#[derive(Deserialize)]
struct Event {
    cwd: PathBuf,
    #[serde(alias = "conversationId")]
    session_id: String,
    #[serde(alias = "hookEventName")]
    hook_event_name: String,
    agent_id: Option<String>,
    agent_type: Option<String>,
    #[serde(rename = "rootConversationId")]
    root: Option<String>,
    #[serde(rename = "workspacePaths")]
    workspaces: Option<Vec<PathBuf>>,
    tool_name: Option<String>,
    tool_input: Option<Value>,
    tool_use_id: Option<String>,
    tool_response: Option<WriteResult>,
    #[serde(rename = "toolCall")]
    call: Option<Call>,
    error: Option<String>,
}
#[derive(Deserialize)]
struct Call {
    name: String,
    args: Value,
    id: String,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct WriteResult {
    #[serde(rename = "type")]
    kind: Option<String>,
    file_path: String,
    original_file: Option<String>,
    content: Option<String>,
}
pub(super) fn hook(profile: &Path, app: &str, folder: &str, kind: &str) {
    if app == "claude" && matches!(kind, "wake" | "cancel") {
        wake::run(profile, folder, kind);
        return;
    }
    let run = || -> R<Value> {
        let c = Connection::open(profile, app, folder)?;
        // Unbuffered until the identity gate. A private edit body stays unread.
        let mut r = File::from(io::stdin().as_fd().try_clone_to_owned()?);
        c.process(&mut r, kind)
    };
    match run() {
        Ok(v) => println!("{v}"),
        Err(_) if matches!(kind, "notice" | "edit") => println!("{{}}"),
        Err(_) if app == "cursor" => println!(
            "{}",
            json!({"permission":"deny","user_message":"Collab requires approval of this chat and its local hooks."})
        ),
        Err(_) if app == "claude" => println!(
            "{}",
            json!({"hookSpecificOutput":{"hookEventName":"PreToolUse","permissionDecision":"deny","permissionDecisionReason":"Private chat or missing hook. Ask to share this chat in Collab."}})
        ),
        Err(_) => println!(
            "{}",
            json!({"decision":"deny","reason":"Private chat or missing hook. Ask to share this chat in Collab."})
        ),
    }
}
impl Connection<'_> {
    fn process(&self, r: &mut impl Read, kind: &str) -> R<Value> {
        if self.app == "cursor" {
            return self.cursor_hook(r, kind);
        }
        let claude = self.app == "claude";
        let (id, head) = desktop::route(
            r,
            if claude {
                b"session_id"
            } else {
                b"conversationId"
            },
        )
        .ok_or(DENY)?;
        let key = self.key(&id);
        let path = self.consent(&key);
        match kind {
            "share" => (),
            "call" => {
                mode(&path)?;
            }
            "edit" => check(mode(&path)? == "both", DENY)?,
            _ => return Err(DENY.into()),
        }
        let stream = head.as_slice().chain(r).take(262145);
        let mut reader = io::BufReader::new(stream);
        let e: Event = serde_json::from_reader(&mut reader)?;
        check(
            reader.get_ref().limit() > 0
                && e.cwd == self.root
                && e.session_id == id
                && e.agent_id.is_none()
                && e.agent_type.is_none(),
            DENY,
        )?;
        let mut call = if claude {
            check(e.call.is_none() && e.root.is_none(), DENY)?;
            Call {
                name: e.tool_name.ok_or(DENY)?,
                args: e.tool_input.ok_or(DENY)?,
                id: e.tool_use_id.ok_or(DENY)?,
            }
        } else {
            check(
                e.root.as_deref() == Some(&id)
                    && e.workspaces.as_deref() == Some(std::slice::from_ref(&self.root)),
                DENY,
            )?;
            e.call.ok_or(DENY)?
        };
        check(
            !call.id.is_empty() && call.id.len() <= 256 && call.args.is_object(),
            DENY,
        )?;
        if kind == "edit" {
            check(
                e.hook_event_name == "PostToolUse" && e.error.as_deref().is_none_or(str::is_empty),
                DENY,
            )?;
            self.edit(&key, call, e.tool_response)?;
            return Ok(json!({}));
        }
        let op = call
            .name
            .strip_prefix(if claude {
                "mcp__collab__"
            } else {
                "mcp_collab_"
            })
            .ok_or(DENY)?;
        check(
            e.hook_event_name == "PreToolUse"
                && call.args.get("collab_proof").is_none()
                && match op {
                    "share_chat" => kind == "share" && call.args == json!({}),
                    "leave_chat" | "query" | "publish" | "subscribe" => kind == "call",
                    _ => false,
                },
            DENY,
        )?;
        let proof = self.issue(&id, op, &call.args, &call.id)?;
        Ok(if claude {
            call.args["collab_proof"] = json!(proof);
            json!({"hookSpecificOutput":{"hookEventName":"PreToolUse","updatedInput":call.args}})
        } else {
            json!({"overwrite":{"collab_proof":proof}})
        })
    }
    fn edit(&self, key: &str, call: Call, response: Option<WriteResult>) -> R<()> {
        let consent = self.consent(key);
        let issued = generation(&consent)?;
        let a = &call.args;
        let claude = self.app == "claude";
        let raw = a[if claude { "file_path" } else { "Path" }]
            .as_str()
            .ok_or(DENY)?;
        let name = Path::new(raw)
            .strip_prefix(&self.root)?
            .to_str()
            .ok_or(DENY)?;
        check(
            desktop::document_path(name)
                && self.root.join(name).as_os_str() == raw
                && a.get("ArtifactMetadata").is_none(),
            DENY,
        )?;
        let recovery = desktop::Recovery {
            profile: self.profile.into(),
            consent: consent.clone(),
            key: key.into(),
            origin: self.origin.clone(),
            grant: self.grant.clone(),
        };
        let marker = consent.with_extension(desktop::alias(key, name));
        // Serialize revisions per chat. Never hold the lock while waiting for owner approval.
        let lock = File::open(&consent)?;
        check(
            unsafe { libc::flock(lock.as_fd().as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) } == 0,
            DENY,
        )?;
        check(generation(&consent)? == issued, DENY)?;
        let (version, body) = match (claude, call.name.as_str()) {
            (true, "Write") => {
                let out = response.ok_or(DENY)?;
                let text = a["content"].as_str().ok_or(DENY)?;
                check(
                    out.kind.as_deref() == Some("create")
                        && out.original_file.is_none()
                        && out.file_path == raw
                        && out.content.as_deref().is_none_or(|s| s == text),
                    DENY,
                )?;
                (1, text.to_owned())
            }
            (false, "write_file") => {
                check(a["Overwrite"] == false && a["Append"] == false, DENY)?;
                (1, a["Content"].as_str().ok_or(DENY)?.to_owned())
            }
            (true, "Edit") | (false, "edit_file") => {
                let (n, prev) = recovery.restore(name).ok_or(DENY)?;
                let (old, new) = if claude {
                    let out = response.ok_or(DENY)?;
                    check(
                        out.file_path == raw
                            && out.original_file.as_deref() == Some(&prev)
                            && a.get("replace_all").is_none_or(|v| v == false),
                        DENY,
                    )?;
                    ("old_string", "new_string")
                } else {
                    ("Target", "Replacement")
                };
                let from = a[old].as_str().ok_or(DENY)?;
                let to = a[new].as_str().ok_or(DENY)?;
                check(
                    !from.is_empty()
                        && from != to
                        && prev.contains(from)
                        && prev.find(from) == prev.rfind(from),
                    DENY,
                )?;
                (n + 1, prev.replacen(from, to, 1))
            }
            _ => return Err(DENY.into()),
        };
        check(
            collab::output_text(&body) && (version != 1 || !marker.try_exists()?),
            DENY,
        )?;
        let publish = |event: Value| -> R<i64> {
            self.verify()?;
            check(
                generation(&consent)? == issued && mode(&consent)? == "both",
                DENY,
            )?;
            let result = client::post_with_timeout(
                &self.origin,
                &self.grant,
                "v1/publish",
                event,
                client::roots(self.profile)?.as_deref(),
                Duration::from_secs(4),
            )?;
            result["id"]
                .as_i64()
                .filter(|v| *v > 0 && result["state"] == "committed")
                .ok_or(DENY.into())
        };
        let [artifact, notice] = desktop::events(key, &call.id, name, version, &body);
        let id = publish(artifact)?;
        let tmp = marker.with_extension(nonce()?);
        save(&tmp, json!([id, digest(body)]).to_string().as_bytes())?;
        fs::rename(tmp, marker)?;
        publish(notice)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn private_hook_leaves_payload_unread() -> R<()> {
        for (app, field) in [
            ("cursor", "conversation_id"),
            ("claude", "session_id"),
            ("antigravity", "conversationId"),
        ] {
            let c = Connection {
                app,
                profile: Path::new("/nonexistent"),
                root: "/qa".into(),
                origin: "local".into(),
                grant: "test".into(),
            };
            let prefix = format!("{{\"{field}\":\"11111111-2222-3333-4444-555555555555\"");
            let payload = format!("{prefix},\"lastUserInput\":\"PRIVATE\",\"tool_input\":{{}}}}");
            for action in ["call", "edit"] {
                let mut stream = io::Cursor::new(payload.as_bytes());
                assert!(c.process(&mut stream, action).is_err());
                assert_eq!(stream.position() as usize, prefix.len());
            }
            let mut first = io::Cursor::new(br#"{"lastUserInput":"PRIVATE"}"#);
            assert!(c.process(&mut first, "edit").is_err());
            assert!(first.position() < 18);
        }
        Ok(())
    }
    #[test]
    fn owner_choice_and_revocation() -> R<()> {
        use std::os::unix::fs::PermissionsExt;
        let dir = env::temp_dir().canonicalize()?.join(nonce()?);
        fs::create_dir(&dir)?;
        let project = dir.join("project");
        let p = dir.join("profile");
        fs::create_dir(&project)?;
        fs::create_dir(&p)?;
        let restrict = |p: &Path| {
            fs::set_permissions(
                p,
                fs::Permissions::from_mode(if p.is_dir() { 0o700 } else { 0o600 }),
            )
        };
        restrict(&project)?;
        restrict(&p)?;
        let origin = "http://127.0.0.1:32100";
        let grant = "d".repeat(64);
        for (name, data) in [("origin", origin), ("grant", &grant), ("channel", "group")] {
            save(&p.join(name), data.as_bytes())?;
            restrict(&p.join(name))?;
        }
        for app in ["claude", "antigravity", "cursor"] {
            let (tools, hooks) = settings(app)?;
            fs::create_dir(project.join(hooks).parent().unwrap())?;
            install(&p, &project, app)?;
            restrict(&project.join(hooks))?;
            restrict(&project.join(tools))?;
            let c = Connection {
                app,
                profile: &p,
                root: project.clone(),
                origin: origin.into(),
                grant: grant.clone(),
            };
            let key = c.key("test");
            let path = c.consent(&key);
            assert!(
                c.approve(&key, "12345678", |_, _| Err("cancelled".into()))
                    .is_err()
            );
            assert!(!path.exists());
            let response = c.approve(&key, "12345678", |buttons, text| {
                assert!(
                    buttons.starts_with("Cancel|")
                        && text.contains("group")
                        && text.contains("12345678")
                );
                assert_eq!(buttons.contains("Chat + wake prompts"), app == "claude");
                assert_eq!(
                    buttons.contains("Chat + wait prompts"),
                    matches!(app, "antigravity" | "cursor")
                );
                Ok(if app == "cursor" {
                    "Chat + edit notices"
                } else {
                    "Chat + documents"
                }
                .into())
            })?;
            assert_eq!(
                response["access"],
                if app == "cursor" { "progress" } else { "both" }
            );
            assert!(path.exists());
            revoke(&path)?;
            assert!(!path.exists() && !path.with_extension("access").exists());
            if app == "claude" {
                let legacy = config(&p, &local::folder_id(&project), app, false)?;
                fs::write(project.join(hooks), serde_json::to_vec(&legacy[1])?)?;
                c.verify()?;
                assert!(!c.has_wake_hooks()?);
            }
        }
        fs::remove_dir_all(dir)?;
        Ok(())
    }
}
