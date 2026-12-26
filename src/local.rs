//! One shared channel per audience, one timeline per foreground agent.
//! No transcript, terminal or environment capture.
use super::*;
use sha2::{Digest, Sha256};

use std::os::unix::net::UnixListener;
use std::process::Command;

// An optional process-scoped bridge. No grant in the arguments, child
// environment or provider config. Give a sandbox only the socket when possible.
struct Bridge(PathBuf);
impl Bridge {
    fn start(profile: &Path) -> R<Self> {
        client::invoke(profile, "query", json!({"after":i64::MAX}))?;
        let dir = Path::new("/tmp").join(format!("collab-{}", nonce()?));
        fs::create_dir(&dir)?;
        let bridge = Self(dir.join("bus"));
        let listener = UnixListener::bind(&bridge.0)?;
        let profile = profile.to_owned();
        std::thread::spawn(move || {
            if client::relay(&profile, listener).is_err() {
                eprintln!("collab: agent connection stopped");
            }
        });
        Ok(bridge)
    }
}
impl Drop for Bridge {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
        let _ = fs::remove_dir(self.0.parent().unwrap());
    }
}

fn provider(socket: &Path, args: &[String], thread: Option<(&str, bool)>) -> R<Command> {
    let program = args.first().ok_or(HELP)?;
    let mut cmd = Command::new(program);
    let exe = env::current_exe()?;
    let mut bridge = json!({"command":exe,"args":["--socket",socket,"mcp"]});
    if let Some((key, outputs)) = thread {
        let args = bridge["args"].as_array_mut().unwrap();
        args.push(json!(key));
        if outputs {
            args.push(json!("--outputs"));
        }
    }
    match program.as_str() {
        "codex" => {
            for field in ["command", "args"] {
                cmd.arg("-c")
                    .arg(format!("mcp_servers.collab.{field}={}", bridge[field]));
            }
        }
        "claude" => {
            cmd.arg("--mcp-config")
                .arg(json!({"mcpServers":{"collab":bridge}}).to_string());
        }
        _ => return Err("expected codex or claude".into()),
    }
    cmd.args(&args[1..]);
    Ok(cmd)
}

pub(super) fn agent(path: &Path, via_socket: bool, args: &[String]) -> R<()> {
    let bridge;
    let socket = if via_socket {
        path
    } else {
        bridge = Bridge::start(path)?;
        &bridge.0
    };
    if !via_socket {
        client::follow(path);
    }
    check(
        provider(socket, args, None)?.status()?.success(),
        "agent exited unsuccessfully",
    )
}

// The public label identifies a logical stream, not a provider process.
// The broker derives its suffix locally, even for an isolated socket client.
fn timeline(socket: &Path, label: &str, outputs: bool, run: impl FnOnce() -> R<()>) -> R<()> {
    let (thread, _) = client::binding(socket, label, None)?;
    let session = nonce()?;
    let activity = |status: &str| {
        client::socket(
            socket,
            "publish",
            json!({
                "kind":"activity", "key":thread, "request":format!("{session}.{status}"), "body":status
            }),
        )
    };
    let mut out = outputs
        .then(|| outputs::Outputs::open(&thread))
        .transpose()?;
    activity("started")?;
    let result = std::thread::scope(|scope| {
        let (stop, rx) = std::sync::mpsc::channel::<()>();
        let worker = scope.spawn(|| {
            let rx = rx;
            let tick = Duration::from_millis(if outputs { 500 } else { 20000 });
            let mut last = std::time::Instant::now();
            while rx.recv_timeout(tick) == Err(std::sync::mpsc::RecvTimeoutError::Timeout) {
                if last.elapsed() >= Duration::from_secs(20) {
                    last = std::time::Instant::now();
                    if activity("heartbeat").is_err() {
                        eprintln!("Collab presence renewal failed.");
                    }
                }
                if let Some(o) = &mut out
                    && o.scan(socket, &thread).is_err()
                {
                    eprintln!("Collab output sync failed. Retrying.");
                }
            }
            if let Some(o) = &mut out {
                o.scan(socket, &thread).map_err(|e| e.to_string())?;
                std::thread::sleep(tick);
                o.scan(socket, &thread).map_err(|e| e.to_string())?;
            }
            Ok::<_, String>(())
        });
        let result = run();
        drop(stop);
        worker.join().map_err(|_| "Sharing stopped")??;
        result
    });
    activity(if result.is_ok() { "ended" } else { "failed" })?;
    result
}

pub(super) fn folder_id(folder: &Path) -> String {
    use sha2::{Digest, Sha256};
    format!(
        "{:x}",
        Sha256::digest(folder.as_os_str().as_encoded_bytes())
    )
}

pub(super) fn desktop(profile: &Path, label: &str, folder: Option<&str>, mode: &str) -> R<()> {
    if let Some(id) = folder {
        check(
            folder_id(&env::current_dir()?.canonicalize()?) == id,
            "Open the approved folder to connect",
        )?;
    }
    let bridge = Bridge::start(profile)?;
    let mut args = vec!["mcp".into(), label.into()];
    if mode == "outputs" {
        args.push("--outputs".into());
    }
    let run = || client::call(&bridge.0, args, true);
    if mode != "tools" {
        timeline(&bridge.0, label, mode == "outputs", run)
    } else {
        run()
    }
}

pub(super) fn share(path: &Path, via_socket: bool, args: &[String]) -> R<()> {
    let [label, provider_args @ ..] = args else {
        return Err(HELP.into());
    };
    let bridge;
    let socket = if via_socket {
        path
    } else {
        bridge = Bridge::start(path)?;
        &bridge.0
    };
    let outputs = provider_args.first().is_some_and(|s| s == "--outputs");
    let mut cmd = provider(
        socket,
        &provider_args[usize::from(outputs)..],
        Some((label, outputs)),
    )?;
    timeline(socket, label, outputs, || {
        check(cmd.status()?.success(), "agent exited unsuccessfully")
    })
}

// Keep routing and capture-only event fields out of model arguments even
// when the desktop client skips schema validation.
pub(super) fn tool_args(
    name: &str,
    mut body: Value,
    viewer: Option<&str>,
) -> Result<Value, collab::Error> {
    use collab::Error::Denied;
    match name {
        "publish" => {
            let event = collab::Publication::deserialize(&body).map_err(|_| Denied)?;
            if body.get("file_name").is_some()
                || matches!(event.kind, collab::Kind::Activity | collab::Kind::Check)
            {
                return Err(Denied);
            }
        }
        "query" | "subscribe" => {
            collab::Query::deserialize(&body).map_err(|_| Denied)?;
            if body.get("viewer").is_some() || body.get("presence").is_some() {
                return Err(Denied);
            }
            if let Some(key) = viewer
                && matches!(body["view"].as_str(), Some("inbox" | "notices" | "context"))
            {
                body["viewer"] = json!(key);
            }
        }
        _ => return Err(Denied),
    }
    Ok(body)
}

// Only trace shared data that was actually returned. No prompts, provider
// input, worktree paths, terminal output or private tool payloads enter here.
pub(super) fn exchange(socket: &Path, thread: &str, op: &str, body: Value) -> R<Value> {
    exchange_with(thread, op, body, |op, body| {
        client::socket(socket, op, body)
    })
}

// Only routing data copied from a delivered event. The agent chooses the answer.
pub(super) fn reply_route(id: &Value) -> Value {
    json!({"kind":"reply","refs":[id]})
}

pub(super) fn exchange_with(
    thread: &str,
    op: &str,
    mut body: Value,
    mut send: impl FnMut(&str, Value) -> R<Value>,
) -> R<Value> {
    if op == "publish" {
        let obj = body.as_object_mut().ok_or("invalid publication")?;
        check(
            !obj.contains_key("key") && !obj.contains_key("expected"),
            "thread already bound",
        )?;
        let req = obj
            .get("request")
            .and_then(Value::as_str)
            .ok_or("missing request")?;
        check(valid_id(req), "invalid request")?;
        let id = format!("{:x}", Sha256::digest(format!("{thread}/{req}")));
        obj.insert("request".into(), json!(id));
        obj.insert("key".into(), json!(thread));
    }
    let mut result = send(op, body)?;
    if let Some(events) = result["events"].as_array() {
        let ids = events
            .iter()
            .filter(|e| {
                e.get("body").is_some()
                    && e["key"] != thread
                    && matches!(
                        e["kind"].as_str(),
                        Some("question" | "reply" | "artifact" | "decision" | "progress")
                    )
            })
            .filter_map(|e| e["id"].as_i64())
            .take(16)
            .collect::<Vec<_>>();
        // A read receipt does not send an answer. Keep this local and never
        // put peer text in a tool instruction.
        let replies: Vec<_> = events
            .iter()
            .filter(|e| {
                e["kind"] == "question"
                    && e["body"].is_string()
                    && e["key"] != thread
                    && e["id"].as_i64().is_some_and(|id| id > 0)
            })
            .map(|e| reply_route(&e["id"]))
            .collect();
        if !replies.is_empty() {
            result["peer_question"] = json!(
                "Local answers stay private. To answer, publish the matching route with body and unique request. Include any follow-up in that reply."
            );
            result["reply_routes"] = Value::Array(replies);
        }
        if !ids.is_empty() {
            let id = format!("{:x}", Sha256::digest(format!("{thread}:{ids:?}")));
            // A read receipt is best effort. A failed receipt cannot invalidate the read.
            let _ = send(
                "publish",
                json!({"key":thread,"kind":"activity","request":id,"body":"received","refs":ids}),
            );
        }
    }
    Ok(result)
}
