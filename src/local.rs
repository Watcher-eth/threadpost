//! One shared channel per audience, one timeline per foreground agent.
//! No transcript, terminal or environment capture.
use super::*;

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

fn provider(socket: &Path, args: &[String], thread: Option<&str>) -> R<Command> {
    let program = args.first().ok_or(HELP)?;
    let mut cmd = Command::new(program);
    let exe = env::current_exe()?;
    let mut bridge = json!({"command":exe,"args":["--socket",socket,"mcp"]});
    if let Some(key) = thread {
        bridge["args"].as_array_mut().unwrap().push(json!(key));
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

fn thread_key(label: &str) -> R<String> {
    check(
        valid(label) && label.len() <= 32,
        "use a public thread label of at most 32 characters",
    )?;
    Ok(format!("thread.{label}.{}", nonce()?))
}

// Desktop controls the stdio process lifetime. Tool discovery alone must
// never publish a start event or imply that a private chat is shared.
pub(super) fn desktop(profile: &Path, label: &str) -> R<()> {
    let thread = thread_key(label)?;
    let bridge = Bridge::start(profile)?;
    client::call(&bridge.0, vec!["mcp".into(), thread], true)
}

pub(super) fn share(path: &Path, via_socket: bool, args: &[String]) -> R<()> {
    let [label, provider_args @ ..] = args else {
        return Err(HELP.into());
    };
    let thread = thread_key(label)?;
    let bridge;
    let socket = if via_socket {
        path
    } else {
        bridge = Bridge::start(path)?;
        &bridge.0
    };
    let mut cmd = provider(socket, provider_args, Some(&thread))?;
    let state = |status: &str| {
        client::socket(
            socket,
            "publish",
            json!({
                "kind":"activity","key":thread,"request":format!("{thread}.{status}"),"body":status
            }),
        )
    };
    state("started")?;
    eprintln!("Shared {thread} · activity and shared outputs visible to channel members");
    if !via_socket {
        client::follow(path);
    }
    let result = cmd.status();
    let ok = result.as_ref().is_ok_and(|s| s.success());
    state(if ok { "ended" } else { "failed" })?;
    check(result?.success(), "agent exited unsuccessfully")
}

// Only trace shared data that was actually returned. No prompts, provider
// input, worktree paths, terminal output or private tool payloads enter here.
pub(super) fn exchange(socket: &Path, thread: &str, op: &str, mut body: Value) -> R<Value> {
    use sha2::{Digest, Sha256};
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
    let result = client::socket(socket, op, body)?;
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
        if !ids.is_empty() {
            let id = format!("{:x}", Sha256::digest(format!("{thread}:{ids:?}")));
            // A read receipt is best effort. A failed receipt cannot invalidate the read.
            let _ = client::socket(
                socket,
                "publish",
                json!({"key":thread,"kind":"activity","request":id,"body":"received","refs":ids}),
            );
        }
    }
    Ok(result)
}
