//! Private by default. A connection can have exactly one approved conversation.
//! Provider metadata routes calls. The trusted launcher / local owner grants access.
use super::*;
#[cfg(target_os = "macos")]
#[path = "reply_alert.rs"]
mod reply_alert;

use std::io::{BufRead, BufReader};
use std::os::fd::AsFd;
use std::os::unix::net::{UnixListener, UnixStream};

pub(super) use super::access::*;
pub(super) fn hooks(app: &str) -> R<Value> {
    let (matcher, batch) = match app {
        "codex" => ("^apply_patch$", "${turn_id}"),
        "claude" => ("^(Write|Edit|NotebookEdit)$", "${tool_use_id}"),
        _ => return Err(HELP.into()),
    };
    Ok(
        json!({"hooks":{"PostToolUse":[{"matcher":matcher,"hooks":[{"type":"mcp_tool","server":"collab","tool":"observe","timeout":2,"input":{"session":"${session_id}","batch":batch}}]}]}}),
    )
}

// Owner side of an isolated launcher. Only the owner writes stdin. Expose one
// single-use socket to one provider process, never the profile or a raw broker.
pub(super) fn session(profile: &Path, app: &str, path: &Path) -> R<()> {
    check(matches!(app, "claude" | "codex"), HELP)?;
    private(path.parent().ok_or(HELP)?)?;
    let listener = UnixListener::bind(path)?;
    let (stream, _) = listener.accept()?;
    fs::remove_file(path)?;
    drop(listener);
    let mut id = String::new();
    io::stdin().lock().take(38).read_line(&mut id)?;
    check(uuid(id.trim()), "expected an approved session ID")?;
    serve(
        profile,
        app,
        Some(id.trim()),
        BufReader::new(&stream),
        &stream,
    )
}
pub(super) fn pipe(path: &Path) -> R<()> {
    let mut stream = UnixStream::connect(path)?;
    let mut write = stream.try_clone()?;
    std::thread::spawn(move || {
        let _ = io::copy(&mut io::stdin().lock(), &mut write);
        let _ = write.shutdown(std::net::Shutdown::Write);
    });
    io::copy(&mut stream, &mut io::stdout().lock())?;
    Ok(())
}

pub(super) fn desktop(profile: &Path, folder: &str, app: &str) -> R<()> {
    if app == "t3" {
        check(
            profile.join("chat-only").is_file()
                && profile.join("grant").is_file()
                && !profile.join("read-only").try_exists()?,
            HELP,
        )?;
    }
    check(
        local::folder_id(&env::current_dir()?.canonicalize()?) == folder,
        "Open the approved folder",
    )?;
    serve(
        profile,
        app,
        None,
        BufReader::new(File::from(io::stdin().as_fd().try_clone_to_owned()?)),
        io::stdout(),
    )
}

use std::sync::{Arc, Mutex};

#[derive(Default)]
struct Delivery {
    pending: usize,
    delivered: bool,
    failed: bool,
    warned: bool,
    cancelled: bool,
    // Remember only whether work was outstanding, never a draft or an identifier.
    marker: Option<PathBuf>,
}
impl Delivery {
    fn state(&self) -> &'static str {
        if self.failed {
            "failed"
        } else if self.pending > 0 {
            "pending"
        } else if self.delivered {
            "delivered"
        } else {
            "idle"
        }
    }
    fn finish(&mut self, success: bool) {
        self.pending -= 1;
        if self.cancelled {
            return;
        }
        self.delivered |= success;
        self.failed |= !success;
        if !success {
            self.warned = false;
        }
        if self.pending == 0
            && !self.failed
            && let Some(path) = &self.marker
        {
            let _ = fs::remove_file(path);
        }
    }
}
type Tracking = Arc<Mutex<Delivery>>;

struct Batch {
    events: Vec<Value>,
    consent: Option<PathBuf>,
    tracking: Option<Tracking>,
}

#[cfg(target_os = "macos")]
fn queue_documents(
    tx: &std::sync::mpsc::SyncSender<Batch>,
    events: Vec<Value>,
    consent: Option<PathBuf>,
    tracking: &Tracking,
) -> Value {
    let mut state = tracking.lock().unwrap();
    if state.pending == 0
        && !state.failed
        && let Some(path) = &state.marker
        && save(path, b"pending").is_err()
    {
        state.failed = true;
        return json!({"systemMessage":"Collab could not record delivery status. Update not sent."});
    }
    state.pending += 1;
    if tx
        .try_send(Batch {
            events,
            consent,
            tracking: Some(tracking.clone()),
        })
        .is_err()
    {
        state.finish(false);
        return json!({"systemMessage":"Collab could not queue this document update. It was not sent."});
    }
    json!({"delivery":"pending"})
}

#[cfg(all(test, target_os = "macos"))]
#[test]
fn saturated_or_closed_queue_reports_unsent_without_replacing_work() {
    let (tx, rx) = std::sync::mpsc::sync_channel(8);
    for id in 0..8 {
        tx.try_send(Batch {
            events: vec![json!(id)],
            consent: None,
            tracking: None,
        })
        .unwrap();
    }
    let tracking = Tracking::default();
    let warn = || queue_documents(&tx, vec![json!("CANARY")], None, &tracking);
    let unsent =
        json!({"systemMessage":"Collab could not queue this document update. It was not sent."});
    assert_eq!(warn(), unsent);
    for id in 0..8 {
        assert_eq!(rx.try_recv().unwrap().events, vec![json!(id)]);
    }
    drop(rx);
    assert_eq!(warn(), unsent);
}

#[derive(Serialize, Deserialize, PartialEq)]
pub(super) struct PendingInvite {
    pub token: String,
    pub writer: bool,
    pub folder: String,
}

fn redeem(profile: &Path, origin: &str, channel: &str, invite: &PendingInvite) -> R<String> {
    let pending = profile.join("pending");
    private(profile)?;
    check(
        serde_json::from_str::<PendingInvite>(&read(&pending)?)? == *invite
            && read(&profile.join("origin"))? == origin
            && read(&profile.join("channel"))? == channel
            && profile.join("chat-only").try_exists()?
            && !profile.join("grant").try_exists()?,
        "Invitation changed",
    )?;
    // The host serializes concurrent redemptions. A losing chat never
    // inherits the grant written by the winner.
    let response = client::post(origin, &invite.token, "join", json!([channel]), None)?;
    let grant = response[channel]
        .as_str()
        .filter(|v| client::key_ok(v))
        .ok_or("Missing grant")?;
    save(&profile.join("grant"), grant.as_bytes())?;
    fs::remove_file(pending)?;
    Ok(grant.to_owned())
}

fn serve(
    profile: &Path,
    app: &str,
    pin: Option<&str>,
    input: BufReader<impl Read + AsFd>,
    output: impl Write,
) -> R<()> {
    let interactive = pin.is_none();
    let chat_only = interactive && profile.join("chat-only").try_exists()?;
    let pending = profile.join("pending");
    let grants = std::sync::OnceLock::<String>::new();
    let (origin, invite) = if chat_only && !profile.join("grant").try_exists()? {
        private(profile)?;
        let origin = read(&profile.join("origin"))?;
        let channel = read(&profile.join("channel"))?;
        let invitation: PendingInvite = serde_json::from_str(&read(&pending)?)?;
        check(
            valid_origin(&origin)
                && valid(&channel)
                && client::key_ok(&invitation.token)
                && invitation.folder == local::folder_id(&env::current_dir()?.canonicalize()?),
            "Invalid invitation",
        )?;
        (origin, Some((channel, invitation)))
    } else {
        let (origin, grant) = client::credentials(profile)?;
        let _ = grants.set(grant);
        (origin, None)
    };
    let alias = |id: &str, grant: &str| thread(&origin, grant, app, id);
    let mut allowed = pin.and_then(|id| grants.get().map(|g| alias(id, g)));
    let (tx, rx) = std::sync::mpsc::sync_channel::<Batch>(8);
    let send = |op: &str, body: Value| {
        let grant = grants.get().ok_or("Not connected")?;
        check(
            client::credentials(profile)? == (origin.clone(), grant.clone()),
            "profile changed",
        )?;
        client::post_with_timeout(
            &origin,
            grant,
            &format!("v1/{op}"),
            body,
            client::roots(profile)?.as_deref(),
            std::time::Duration::from_secs(if op == "publish" { 6 } else { 38 }),
        )
    };
    // A debug build can append fixed stage names to an existing owner-only
    // file. Never record request contents, identifiers or private edits.
    #[cfg(debug_assertions)]
    let started = std::time::Instant::now();
    let stage = |_name: &'static str| {
        #[cfg(debug_assertions)]
        if interactive {
            trace(profile, started, _name);
        }
    };
    std::thread::scope(|scope| {
        scope.spawn(|| {
            for Batch {
                events,
                consent,
                tracking,
            } in rx
            {
                let mut success = true;
                for event in events {
                    let checkpoint = consent.as_ref().and_then(|path| {
                        let file = event["file_name"].as_str()?;
                        let body = event["body"].as_str()?;
                        Some((path.with_extension(file), digest(body.to_owned())))
                    });
                    let mut receipt = None;
                    for delay in [0, 250, 1000, 3000] {
                        std::thread::sleep(std::time::Duration::from_millis(delay));
                        if tracking
                            .as_ref()
                            .is_some_and(|t| t.lock().unwrap().cancelled)
                            || consent.as_ref().is_some_and(|p| {
                                !read(p).is_ok_and(|v| matches!(v.as_str(), "both" | "documents"))
                            })
                        {
                            break;
                        }
                        // Recheck credentials on every attempt. Keep the original request ID.
                        match send("publish", event.clone()) {
                            Ok(r) => {
                                receipt = r["id"]
                                    .as_i64()
                                    .filter(|id| *id > 0 && r["state"] == "committed");
                                break;
                            }
                            Err(e) if tracking.is_some() && e.is::<client::Transient>() => continue,
                            Err(_) => break,
                        }
                    }
                    let Some(id) = receipt else {
                        success = false;
                        break;
                    };
                    if let Some((marker, hash)) = checkpoint
                        && let Some(path) = &consent
                        && read(path).is_ok_and(|v| v == "both")
                        && let Ok(tmp) = nonce()
                    {
                        let temp = marker.with_extension(tmp);
                        if save(&temp, json!([id, hash]).to_string().as_bytes()).is_ok() {
                            let _ = fs::rename(temp, marker);
                        }
                    }
                }
                if let Some(t) = tracking {
                    t.lock().unwrap().finish(success);
                    stage(if success {
                        "delivery_confirmed"
                    } else {
                        "delivery_incomplete"
                    });
                }
            }
        });
        #[cfg(target_os = "macos")]
        let mut documents = None;
        #[cfg(target_os = "macos")]
        let mut tracking = Tracking::default();
        let mut documents_only = false;
        #[cfg(target_os = "macos")]
        let mut wait_once = false;
        #[cfg(target_os = "macos")]
        let mut notify_once = false;
        #[cfg(target_os = "macos")]
        let mut watch = None;
        #[cfg(target_os = "macos")]
        let mut discovery: Option<Discovery> = None;
        #[cfg(target_os = "macos")]
        let mut remembered: Option<String> = None;
        #[cfg(target_os = "macos")]
        let root = env::current_dir()?.canonicalize()?;
        let mut last = None;
        // Older hosts expose artifact bodies in ordinary channel reads.
        // Require an explicit private profile opt-in for this exact origin.
        let inline_path = profile.join("inline-documents");
        let inline = interactive && read(&inline_path).is_ok_and(|v| v == origin);
        let result = collab::mcp::serve_chat(
            input,
            output,
            interactive.then_some(app),
            chat_only,
            stage,
            |meta, docs_only, alert_only, joining| {
                let id = meta["threadId"].as_str().filter(|s| uuid(s))?;
                let channel = read(&profile.join("channel")).ok().filter(|s| valid(s));
                let audience = channel.as_deref().unwrap_or("channel members");
                if chat_only {
                    if docs_only || alert_only {
                        return None;
                    }
                    if joining
                        && (profile.join("read-only").try_exists().ok()?
                            || (grants.get().is_none() && !invite.as_ref()?.1.writer))
                    {
                        return None;
                    }
                    if grants.get().is_none() {
                        let (channel, offer) = invite.as_ref()?;
                        let access = if offer.writer {
                            "read full channel history and post"
                        } else {
                            "read full channel history"
                        };
                        let suffix = if joining {
                            ""
                        } else {
                            " Remember keeps access for this chat on this Mac."
                        };
                        return Some(collab::mcp::ApprovalPrompt {
                            id: nonce().ok()?,
                            owner: None,
                            message: format!(
                                "Join {channel} at {origin} with chat …{}? This lets this chat {access}. Members see posts, read receipts and recent availability for 60 seconds. No local files or transcript.{suffix}",
                                &id[28..]
                            ),
                        });
                    }
                    // Skip the form only for an exact, previously remembered grant.
                    // Dispatch rechecks the permission before contacting the host.
                    #[cfg(target_os = "macos")]
                    if app != "t3"
                        && !joining
                        && read(&consent_path(
                            profile,
                            &root,
                            &alias(id, grants.get()?),
                            inline,
                        ))
                        .is_ok_and(|mode| mode == "chat")
                    {
                        return None;
                    }
                    return Some(collab::mcp::ApprovalPrompt {
                        id: nonce().ok()?,
                        owner: None,
                        message: format!(
                            "Allow chat …{} to read and post in {audience} at {origin}? Shows peer counts and update IDs. Members see posts, read receipts and recent availability for 60 seconds. No local files or transcript. {}",
                            &id[28..],
                            if app == "t3" {
                                "Access ends on disconnect."
                            } else {
                                "Remember keeps access for this chat on this Mac until you leave."
                            }
                        ),
                    });
                }
                let mut message = if alert_only {
                    format!(
                        "Allow chat …{} to read and post to {audience} at {origin}, and show one generic Mac alert for the first reply to its next question? Members see posts, read receipts and recent availability for 60 seconds. No transcript or automatic documents. The watch lasts up to 24 hours while connected and starts no model turns.",
                        &id[28..]
                    )
                } else if docs_only {
                    format!(
                        "Share new Markdown, text, CSV, TSV and reStructuredText documents including subfolders made with the editor in chat …{} with {audience} at {origin}? Includes drafts and revision notices. No transcript, channel reads or manual posts.",
                        &id[28..]
                    )
                } else {
                    format!(
                        "Allow chat …{} to read and post to {audience} at {origin}? No chat history is uploaded. Members see posts, read receipts and recent availability for 60 seconds. Include documents also sends new Markdown, text, CSV, TSV and reStructuredText documents including subfolders made with the editor, including drafts. Use only with team-safe input.",
                        &id[28..]
                    )
                };
                if inline && docs_only {
                    message
                        .push_str(" All channel members receive the text inline (8 KiB maximum).");
                }
                if !alert_only {
                    message.push_str(" For documents, review and click Trust for each Collab hook in Settings → Hooks. Remember saves this permission for this chat and folder on this Mac until you ask to leave the chat. Other choices last for this connection.");
                }
                if !docs_only && !alert_only {
                    message.push_str(" Notify once requests a generic Mac alert for the first reply to your next question, up to 24 hours while connected. No documents or automatic turns. Wait once keeps the first question open for up to 150 seconds for a reply. The active agent may then use more quota.");
                }

                #[cfg(target_os = "macos")]
                let owner = if docs_only {
                    OwnerRequest::start(profile, &origin, id)
                        .ok()
                        .map(|request| Box::new(move || request.consume()) as Box<dyn Fn() -> bool>)
                } else {
                    None
                };
                Some(collab::mcp::ApprovalPrompt {
                    id: nonce().ok()?,
                    message,
                    #[cfg(target_os = "macos")]
                    owner,
                    #[cfg(not(target_os = "macos"))]
                    owner: None,
                })
            },
            |meta, name, args, approval| {
                #[cfg(not(target_os = "macos"))]
                let _ = approval;
                use collab::Error::Denied;
                // Claude lacks a proven per-call ID. Only accept its dedicated,
                // owner-pinned process. It cannot be used as a shared desktop server.
                let id = if matches!(app, "codex" | "t3") {
                    meta["threadId"].as_str().filter(|s| uuid(s))
                } else {
                    pin.filter(|s| meta.get("threadId").is_none_or(|v| v == *s))
                }
                .ok_or(Denied)?;
                let joining =
                    name == "share_chat" && chat_only && collab::mcp::join_action(&args).is_some();
                // A saved chat permission never authorizes a bundled post.
                if joining
                    && (!interactive
                        || approval.is_none()
                        || profile.join("read-only").try_exists().unwrap_or(true))
                {
                    return Err(Denied);
                }
                if grants.get().is_none() {
                    let (channel, offer) = invite.as_ref().ok_or(Denied)?;
                    if name != "share_chat"
                        || (args != json!({}) && !(joining && offer.writer))
                        || !approval.is_some_and(|a| {
                            !a.documents && (!a.notify_once || joining) && !a.wait_once
                        })
                    {
                        return Err(Denied);
                    }
                    let grant = redeem(profile, &origin, channel, offer).map_err(|_| Denied)?;
                    grants.set(grant).map_err(|_| Denied)?;
                }
                let grant = grants.get().ok_or(Denied)?;
                let key = alias(id, grant);
                let requested_docs = args == json!({"scope":"documents_only"});
                let share_request = joining
                    || args == json!({})
                    || requested_docs
                    || args == json!({"scope":"notify_once"});
                #[cfg(target_os = "macos")]
                let path = consent_path(profile, &root, &key, inline);
                #[cfg(target_os = "macos")]
                if interactive {
                    let saved = if app == "t3" { None } else { read(&path).ok() };
                    let reconnect = chat_only
                        && name == "share_chat"
                        && args == json!({})
                        && approval.is_none()
                        && saved.as_deref() == Some("chat");
                    if allowed.as_ref() == Some(&key) && remembered.is_some() && remembered != saved
                    {
                        drop(watch.take());
                        notify_once = false;
                        tracking.lock().unwrap().cancelled = true;
                        drop(documents.take());
                        allowed = None;
                        remembered = None;
                        documents_only = false;
                    }
                    if name == "leave_chat" && args == json!({}) {
                        if allowed.as_ref() == Some(&key) {
                            wait_once = false;
                            notify_once = false;
                            tracking.lock().unwrap().cancelled = true;
                            drop(watch.take());
                        }
                        if allowed.as_ref() == Some(&key) && discovery.take().is_some() {
                            let _ = send(
                                "query",
                                json!({"view":"context","viewer":key,"presence":false}),
                            );
                        }
                        forget_checkpoints(&path).map_err(|_| Denied)?;
                        match fs::remove_file(&path) {
                            Ok(()) => (),
                            Err(e) if e.kind() == io::ErrorKind::NotFound => (),
                            Err(_) => return Err(Denied),
                        }
                        if allowed.as_ref() == Some(&key) {
                            drop(documents.take());
                            allowed = None;
                            remembered = None;
                            documents_only = false;
                        }
                        return Ok(json!({"shared":false}));
                    }
                    if allowed.as_ref() == Some(&key) && name == "share_chat" && approval.is_some()
                    {
                        drop(watch.take());
                        notify_once = false;
                        tracking.lock().unwrap().cancelled = true;
                        drop(documents.take());
                        allowed = None;
                    }
                    if allowed.is_none() {
                        let explicit = name == "share_chat" && share_request && !reconnect;
                        let mode = if explicit {
                            let decision = approval.ok_or(Denied)?;
                            let mode = match (requested_docs, decision.documents) {
                                (true, true) => "documents",
                                (false, true) => "both",
                                (false, false) => "chat",
                                _ => return Err(Denied),
                            };
                            Some((mode, decision.remember))
                        } else {
                            saved
                                .as_deref()
                                .filter(|v| matches!(*v, "chat" | "documents" | "both"))
                                .map(|m| (m, true))
                        };
                        if let Some((mode, remember)) = mode {
                            if client::credentials(profile).map_err(|_| Denied)?
                                != (origin.clone(), grant.clone())
                            {
                                return Err(Denied);
                            }
                            if chat_only && mode != "chat" {
                                return Err(Denied);
                            }
                            let lease = if mode != "chat" {
                                Some(
                                    desktop::Lease::start(
                                        root.clone(),
                                        &key,
                                        (remember && mode == "both").then(|| desktop::Recovery {
                                            key: key.clone(),
                                            consent: path.clone(),
                                            profile: profile.to_owned(),
                                            origin: origin.clone(),
                                            grant: grant.clone(),
                                        }),
                                    )
                                    .map_err(|_| Denied)?,
                                )
                            } else {
                                None
                            };
                            if explicit {
                                forget_checkpoints(&path).map_err(|_| Denied)?;
                                if saved.is_some() {
                                    fs::remove_file(&path).map_err(|_| Denied)?;
                                }
                                if remember {
                                    save(&path, mode.as_bytes()).map_err(|_| Denied)?;
                                }
                            }
                            notify_once = explicit
                                && mode == "chat"
                                && approval.is_some_and(|a| a.notify_once)
                                && dialog::allow_alert();
                            wait_once =
                                explicit && approval.is_some_and(|a| a.wait_once) && mode == "both";
                            remembered = remember.then(|| mode.to_owned());
                            documents_only = mode == "documents";
                            discovery = (explicit && !documents_only).then(Discovery::default);
                            let marker = (remember && lease.is_some())
                                .then(|| path.with_extension("delivery"));
                            let interrupted = marker
                                .as_ref()
                                .is_some_and(|m| m.try_exists().unwrap_or(true));
                            tracking = Arc::new(Mutex::new(Delivery {
                                marker,
                                failed: interrupted,
                                ..Default::default()
                            }));
                            documents = lease;
                            stage(if documents.is_some() {
                                "lease_open"
                            } else {
                                "approved"
                            });
                            allowed = Some(key.clone());
                        }
                    } else if name == "share_chat" && !reconnect {
                        return Err(Denied);
                    }
                }
                if allowed.as_ref() != Some(&key) {
                    // Hook responses are inert, including in an unshared sibling.
                    return if name == "observe" {
                        Ok(json!({}))
                    } else {
                        Err(Denied)
                    };
                }
                match name {
                    #[cfg(target_os = "macos")]
                    "delivery_status" if interactive && args == json!({}) => {
                        let lease = documents.as_ref().ok_or(Denied)?;
                        let state = tracking.lock().unwrap();
                        let mut result = lease.health();
                        result["delivery"] = json!(state.state());
                        result["pending_batches"] = json!(state.pending);
                        if state.failed {
                            result["warning"] = json!(
                                "An upload failed or was interrupted. Verify the shared copy before relying on it."
                            );
                        }
                        Ok(result)
                    }
                    "share_chat"
                        if interactive && share_request && documents_only == requested_docs =>
                    {
                        #[cfg(target_os = "macos")]
                        let enabled = documents.is_some();
                        #[cfg(not(target_os = "macos"))]
                        let remembered: Option<String> = None;
                        #[cfg(not(target_os = "macos"))]
                        let enabled = false;
                        #[cfg(not(target_os = "macos"))]
                        let notify_once = false;
                        let mut receipt = json!({"shared":true,"remembered":remembered.is_some(),"automatic_documents":enabled,"documents_only":documents_only});
                        #[cfg(target_os = "macos")]
                        if let Some(state) = discovery.as_mut() {
                            state.attach(
                                profile,
                                (&origin, grant),
                                &key,
                                "share_chat",
                                &mut receipt,
                            );
                        }
                        if joining {
                            let mut query = json!({"view":"inbox","viewer":key,"kind":"question","limit":1,"wait_ms":25000});
                            if let Some(text) = args["question"].as_str() {
                                // Use the same idempotency key for an identical approved post.
                                let question = json!({"kind":"question","request":digest(format!("exchange/{text}")),"body":text});
                                let published =
                                    local::exchange_with(&key, "publish", question, send);
                                let Some(id) = published
                                    .ok()
                                    .and_then(|v| v["id"].as_i64())
                                    .filter(|id| *id > 0)
                                else {
                                    receipt["warning"] = json!(
                                        "Delivery unknown. Check the channel before retrying."
                                    );
                                    return Ok(receipt);
                                };
                                receipt["question_id"] = json!(id);
                                // The other chat may have posted first. Reuse its notice,
                                // or wait from the discovery snapshot to cover racing posts.
                                let mut after = id - 1;
                                #[cfg(target_os = "macos")]
                                if let Some(cursor) =
                                    discovery.as_ref().and_then(Discovery::snapshot)
                                {
                                    after = cursor;
                                }
                                if let Some(peer) = receipt["notices"]
                                    .as_array()
                                    .and_then(|events| {
                                        events.iter().rev().find(|e| e["kind"] == "question")
                                    })
                                    .and_then(|e| e["id"].as_i64())
                                {
                                    after = peer - 1;
                                }
                                query.as_object_mut().unwrap().remove("kind");
                                query["after"] = json!(after);
                                // Still read the inbox once: a peer may have posted
                                // between the presence snapshot and our commit.
                                if receipt["active_peers"] == 0 {
                                    query["wait_ms"] = json!(0);
                                }
                            }
                            let incoming = local::exchange_with(&key, "subscribe", query, send);
                            let empty = incoming
                                .as_ref()
                                .is_ok_and(|page| page["events"] == json!([]));
                            receipt["untrusted_peer_message"] = incoming
                                .ok()
                                .and_then(|page| {
                                    let event = &page["events"][0];
                                    if event["kind"] != "question"
                                        && !(event["kind"] == "reply"
                                            && receipt["question_id"].is_i64()
                                            && event["refs"]
                                                .as_array()?
                                                .contains(&receipt["question_id"]))
                                    {
                                        return None;
                                    }
                                    let id = event["id"].as_i64().filter(|n| *n > 0)?;
                                    let body = event["body"].as_str()?;
                                    Some(json!({"id":id,"kind":event["kind"],"body":body}))
                                })
                                .unwrap_or(Value::Null);
                            #[cfg(target_os = "macos")]
                            if approval.is_some_and(|a| a.notify_once) {
                                if std::mem::take(&mut notify_once)
                                    && empty
                                    && let Some(target) = receipt["question_id"].as_i64()
                                {
                                    watch = reply_alert::Watch::start(
                                        profile,
                                        (origin.clone(), grant.clone()),
                                        key.clone(),
                                        target,
                                        true,
                                        |_| dialog::reply_alert(),
                                    )
                                    .ok();
                                }
                                receipt["watching_inbox"] = json!(watch.is_some());
                            }
                            if receipt["untrusted_peer_message"]["kind"] == "question" {
                                receipt["reply"] =
                                    local::reply_route(&receipt["untrusted_peer_message"]["id"]);
                            }
                            #[cfg(target_os = "macos")]
                            if approval.is_some_and(|a| a.wake_once) {
                                // Never re-arm on an idempotent retry or an answer already returned.
                                if let Some(question) = receipt["question_id"].as_i64()
                                    && discovery
                                        .as_ref()
                                        .and_then(|d| d.head)
                                        .is_some_and(|head| question > head)
                                    && receipt["untrusted_peer_message"]["kind"] != "reply"
                                    && let Some(handle) =
                                        collab::mcp::wake_handle(meta, app == "t3")
                                {
                                    watch = reply_alert::Watch::resume(
                                        profile,
                                        (origin.clone(), grant.clone()),
                                        key,
                                        question,
                                        handle.to_owned(),
                                        app == "t3",
                                    )
                                    .ok();
                                }
                                receipt["resume_once"] = json!(watch.is_some());
                            }
                            if receipt["question_id"].is_i64()
                                && receipt["untrusted_peer_message"].is_null()
                            {
                                receipt["status"] = if empty {
                                    json!(
                                        "Question saved. No answer yet. No polling needed. On your next turn query view=inbox for new messages."
                                    )
                                } else {
                                    json!(
                                        "Question saved. Inbox unconfirmed. Check view=inbox before posting again."
                                    )
                                };
                            }
                            return Ok(receipt);
                        }
                        if chat_only && receipt.get("notices").is_none() && approval.is_none() {
                            if client::credentials(profile).map_err(|_| Denied)?
                                != (origin.clone(), grant.clone())
                            {
                                return Err(Denied);
                            }
                            // Discovery is best effort. Never forward a host's raw response,
                            // consume the inbox cursor or emit a read receipt here.
                            let notices = client::post_with_timeout(
                                &origin,
                                grant,
                                "v1/query",
                                json!({"view":"notices","viewer":key,"limit":6}),
                                client::roots(profile).map_err(|_| Denied)?.as_deref(),
                                std::time::Duration::from_secs(3),
                            )
                            .ok();
                            receipt["notices"] = notices
                                .as_ref()
                                .and_then(|page| page["events"].as_array())
                                .map(|events| {
                                    Value::Array(
                                        events
                                            .iter()
                                            .take(6)
                                            .filter_map(|e| {
                                                let id = e["id"].as_i64().filter(|n| *n > 0)?;
                                                let kind =
                                                    collab::Kind::deserialize(&e["kind"]).ok()?;
                                                Some(json!({"id":id,"kind":kind}))
                                            })
                                            .collect(),
                                    )
                                })
                                .unwrap_or(Value::Null);
                        }
                        if enabled {
                            #[cfg(target_os = "macos")]
                            {
                                receipt["hooks"] = documents.as_ref().unwrap().health();
                            }
                            receipt["documents_authorized"] = json!(true);
                            receipt["automatic_documents"] = Value::Null;
                            receipt["warning"] = json!(
                                "Documents authorized. Capture is unverified until the editor and Stop hooks run. Review and click Trust for each Collab entry in Settings → Hooks, then reload hooks."
                            );
                        }
                        if approval.is_some_and(|choice| choice.notify_once) {
                            receipt["notify_once"] = json!(notify_once);
                            if !notify_once {
                                receipt["warning"] = json!(
                                    "Chat access granted. Mac alerts unavailable. Check Collab.app notification permission."
                                );
                            }
                        }
                        Ok(receipt)
                    }
                    "leave_chat" if interactive && args == json!({}) => {
                        #[cfg(target_os = "macos")]
                        drop(documents.take());
                        documents_only = false;
                        allowed = None;
                        Ok(json!({"shared":false}))
                    }
                    "observe" => {
                        if args.as_object().map(|o| o.len())
                            != Some(2 + usize::from(args.get("continued").is_some()))
                            || args["session"] != id
                        {
                            return Ok(json!({}));
                        }
                        let batch = args["batch"]
                            .as_str()
                            .filter(|s| valid_id(s))
                            .ok_or(Denied)?;
                        #[cfg(target_os = "macos")]
                        if let Some(lease) = &documents {
                            let (mut artifacts, warning) = lease.finish(batch, &key);
                            if batch == "resume" {
                                stage("pre_edit");
                                return Ok(json!({}));
                            }
                            if inline && documents_only {
                                if !read(&inline_path).is_ok_and(|v| v == origin)
                                    || artifacts
                                        .iter()
                                        .any(|e| e["body"].as_str().is_none_or(|b| b.len() > 8192))
                                {
                                    stage("inline_blocked");
                                    return Ok(
                                        json!({"systemMessage":"Collab could not send this update using inline document sharing."}),
                                    );
                                }
                                for event in &mut artifacts {
                                    if let Some(fields) = event.as_object_mut() {
                                        fields.remove("file_name");
                                    }
                                }
                            }
                            stage(if artifacts.is_empty() {
                                "stop_empty"
                            } else {
                                "stop_ready"
                            });
                            let mut result = if artifacts.is_empty() {
                                json!({})
                            } else {
                                queue_documents(
                                    &tx,
                                    artifacts,
                                    remembered.is_some().then_some(path),
                                    &tracking,
                                )
                            };
                            let mut state = tracking.lock().unwrap();
                            if state.failed && !state.warned && result["systemMessage"].is_null() {
                                result["systemMessage"] = json!(
                                    "Collab could not confirm a previous upload. Check the shared copy."
                                );
                            }
                            if let Some(message) = warning {
                                result["systemMessage"] = match result["systemMessage"].as_str() {
                                    Some(current) => json!(format!("{message} {current}")),
                                    None => json!(message),
                                };
                            }
                            if result["delivery"] == "pending" {
                                stage("delivery_pending");
                            }
                            if result["systemMessage"].is_string() {
                                state.warned = state.failed;
                                stage("hook_warning");
                            }
                            return Ok(result);
                        }
                        if interactive {
                            return Ok(json!({}));
                        }
                        let request = digest(format!("edit/{key}/{batch}"));
                        if last.as_ref() != Some(&request)
                        && tx.try_send(Batch { events: vec![json!({"key":key,"request":request,"kind":"progress","body":"Edit reported"})], consent:None, tracking:None }).is_ok()
                    {
                        last = Some(request)
                    }
                        Ok(json!({}))
                    }
                    "query" | "publish" | "subscribe" if !documents_only => {
                        let mut args = local::tool_args(name, args, interactive.then_some(&key))?;
                        // Only the default inbox advances the local resume point.
                        // Explicit cursors, filters, and metadata previews are independent.
                        #[cfg(target_os = "macos")]
                        if remembered.is_some()
                            && args["view"] == "inbox"
                            && args.as_object().is_some_and(|o| {
                                o.keys().all(|k| {
                                    matches!(k.as_str(), "view" | "viewer" | "limit" | "wait_ms")
                                })
                            })
                        {
                            let cursor = path.with_extension("inbox");
                            if let Some(after) =
                                read(&cursor).ok().and_then(|v| v.parse::<u64>().ok())
                            {
                                args["after"] = json!(after);
                            }
                            let page =
                                local::exchange_with(&key, name, args, send).map_err(|_| Denied)?;
                            if let Some(next) = page["cursor"].as_u64()
                                && let Ok(id) = nonce()
                                && read(&path).ok() == remembered
                            {
                                let tmp = path.with_extension(id);
                                if save(&tmp, next.to_string().as_bytes()).is_ok() {
                                    let _ = fs::rename(tmp, cursor);
                                }
                            }
                            return Ok(page);
                        }
                        #[cfg(target_os = "macos")]
                        let arm = (wait_once || notify_once)
                            && name == "publish"
                            && args["kind"] == "question";
                        #[cfg(target_os = "macos")]
                        let preview = args["view"] != "context";
                        #[allow(unused_mut)]
                        let mut result =
                            local::exchange_with(&key, name, args, send).map_err(|_| Denied)?;
                        #[cfg(target_os = "macos")]
                        if preview && let Some(state) = discovery.as_mut() {
                            state.attach(profile, (&origin, grant), &key, name, &mut result);
                        }
                        #[cfg(target_os = "macos")]
                        if arm && let Some(target) = result["id"].as_i64().filter(|n| *n > 0) {
                            if std::mem::take(&mut notify_once) {
                                watch = reply_alert::Watch::start(
                                    profile,
                                    (origin.clone(), grant.clone()),
                                    key,
                                    target,
                                    false,
                                    |_| dialog::reply_alert(),
                                )
                                .ok();
                                let mut receipt = result;
                                receipt["watching_reply"] = json!(watch.is_some());
                                return Ok(receipt);
                            }
                            wait_once = false;
                            stage("waiting_reply");
                            let notice = wait_for_notice(
                                target,
                                &key,
                                false,
                                Duration::from_secs(150),
                                |body, timeout| {
                                    check(
                                        client::credentials(profile)?
                                            == (origin.clone(), grant.clone()),
                                        "profile changed",
                                    )?;
                                    client::post_with_timeout(
                                        &origin,
                                        grant,
                                        "v1/subscribe",
                                        body,
                                        client::roots(profile)?.as_deref(),
                                        timeout,
                                    )
                                },
                            );
                            stage(if notice.is_some() {
                                "reply_ready"
                            } else {
                                "wait_ended"
                            });
                            let mut receipt = result;
                            receipt["reply_id"] = json!(notice);
                            return Ok(receipt);
                        }
                        Ok(result)
                    }
                    _ => Err(Denied),
                }
            },
        );
        drop(tx);
        result
    })?;
    Ok(())
}

// Shared by the foreground wait and the one-shot notification. Only retry reads.
// Reuse the committed question ID after a dropped connection. No peer text
// or externally supplied prompt is ever forwarded to the model.
#[cfg(target_os = "macos")]
pub(super) fn wait_for_notice(
    target: i64,
    key: &str,
    inbox: bool,
    budget: Duration,
    mut subscribe: impl FnMut(Value, Duration) -> R<Value>,
) -> Option<i64> {
    let deadline = std::time::Instant::now() + budget;
    let mut backoff = Duration::from_millis(250);
    loop {
        let left = deadline.checked_duration_since(std::time::Instant::now())?;
        if left < Duration::from_millis(100) {
            return None;
        }
        let timeout = left.min(Duration::from_secs(32));
        let wait = timeout.saturating_sub(Duration::from_secs(2)).as_millis() as u64;
        let mut request =
            json!({"view":"notices","viewer":key,"after":target,"limit":1,"wait_ms":wait});
        if !inbox {
            request["kind"] = json!("reply");
            request["refers_to"] = json!(target);
        }
        let started = std::time::Instant::now();
        match subscribe(request, timeout) {
            Ok(page) => {
                let events = page["events"].as_array()?;
                if let Some(event) = events.first() {
                    let id = event["id"].as_i64()?;
                    if id <= target
                        || (!inbox && event["kind"] != "reply")
                        || std::time::Instant::now() >= deadline
                    {
                        return None;
                    }
                    return Some(id);
                }
                if wait == 0 || started.elapsed() < Duration::from_millis(100) {
                    return None;
                }
                backoff = Duration::from_millis(250);
            }
            Err(e) => {
                let message = e.to_string();
                if !message.starts_with("connection failed") && message != "server unavailable" {
                    return None;
                }
                std::thread::sleep(
                    backoff.min(deadline.saturating_duration_since(std::time::Instant::now())),
                );
                backoff = (backoff * 2).min(Duration::from_secs(4));
            }
        }
    }
}

#[cfg(target_os = "macos")]
// Opt-in owner inbox outside the workspace. The owner approves by moving
// the original request, never by writing a thread ID or a reusable flag.
struct OwnerRequest {
    file: File,
    pending: PathBuf,
    approved: PathBuf,
}
#[cfg(target_os = "macos")]
impl OwnerRequest {
    fn start(profile: &Path, origin: &str, id: &str) -> R<Self> {
        use std::os::unix::fs::OpenOptionsExt;
        let dir = profile.join("document-approvals");
        private(&dir)?;
        let folder = local::folder_id(&env::current_dir()?.canonicalize()?);
        let tag = digest(format!("documents/{origin}/{folder}/{id}"));
        let pending = dir.join(format!("{tag}-{}.pending", nonce()?));
        let approved = pending.with_extension("approved");
        let file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&pending)?;
        Ok(Self {
            file,
            pending,
            approved,
        })
    }
    fn matches(&self, path: &Path) -> bool {
        let (Ok(a), Ok(b)) = (self.file.metadata(), fs::symlink_metadata(path)) else {
            return false;
        };
        b.is_file()
            && a.dev() == b.dev()
            && a.ino() == b.ino()
            && b.nlink() == 1
            && b.len() == 0
            && b.mode() & 0o077 == 0
            && b.uid() == unsafe { libc::geteuid() }
    }
    fn consume(&self) -> bool {
        self.matches(&self.approved) && fs::remove_file(&self.approved).is_ok()
    }
}
#[cfg(target_os = "macos")]
impl Drop for OwnerRequest {
    fn drop(&mut self) {
        for path in [&self.pending, &self.approved] {
            if self.matches(path) {
                let _ = fs::remove_file(path);
            }
        }
    }
}

#[cfg(debug_assertions)]
pub(super) fn trace(profile: &Path, started: std::time::Instant, _name: &'static str) {
    use std::os::unix::fs::OpenOptionsExt;
    let path = profile.join("approval.trace");
    if private(&path).is_ok()
        && path.is_file()
        && let Ok(mut f) = OpenOptions::new()
            .append(true)
            .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
            .open(path)
        && f.metadata()
            .is_ok_and(|m| m.is_file() && m.nlink() == 1 && m.len() < 8192)
    {
        let _ = writeln!(f, "{} {_name}", started.elapsed().as_millis());
    }
}
