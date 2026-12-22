//! One explicitly shared Codex task. No scan, project mount or agent write tool.
use super::*;
use std::collections::BTreeMap;
use std::io::{BufRead, BufReader};
use std::os::unix::net::UnixListener;
use std::process::{Command, Stdio};

struct Channel {
    origin: String,
    grant: String,
    ca: Option<Vec<u8>>,
}
impl Channel {
    fn send(&self, op: &str, body: Value) -> R<Value> {
        client::post(
            &self.origin,
            &self.grant,
            &format!("v1/{op}"),
            body,
            self.ca.as_deref(),
        )
    }
    fn post(&self, key: &str, kind: &str, body: &str, file: Option<&str>) -> R<()> {
        use sha2::{Digest, Sha256};
        let request = format!(
            "{:x}",
            Sha256::digest(format!("{key}/{kind}/{file:?}/{body}"))
        );
        self.send(
            "publish",
            json!({"key":key,"kind":kind,"body":body,"request":request,"file_name":file}),
        )?;
        Ok(())
    }
}

#[derive(Default)]
struct Turn {
    created: BTreeMap<String, (usize, outputs::Stamp)>,
    final_text: String,
    done: bool,
}
impl Turn {
    fn event(&mut self, v: &Value, root: &Path) -> R<()> {
        check(!self.done, "unexpected event after completion")?;
        match v["type"].as_str() {
            Some("turn.completed") => self.done = true,
            Some("turn.failed" | "error" | "thread.started") => return Err("task failed".into()),
            Some("item.completed") => {
                let item = &v["item"];
                match item["type"].as_str() {
                    Some("agent_message") => {
                        self.final_text = item["text"].as_str().unwrap_or_default().into()
                    }
                    Some("file_change") => {
                        self.final_text.clear();
                        for c in item["changes"]
                            .as_array()
                            .ok_or("missing change metadata")?
                        {
                            let path = Path::new(c["path"].as_str().ok_or("missing path")?);
                            let Ok(rel) = path.strip_prefix(root) else {
                                continue;
                            };
                            let Some(name) = rel.to_str().filter(|n| collab::output_name(n)) else {
                                continue;
                            };
                            if item["status"] != "completed" {
                                self.created.remove(name);
                                continue;
                            }
                            let prior = self.created.remove(name);
                            let version = match (c["kind"].as_str(), prior) {
                                (Some("add"), _) => 1,
                                (Some("update"), Some((n, _))) => n + 1,
                                _ => continue,
                            };
                            let Ok(m) = fs::symlink_metadata(root.join(name)) else {
                                continue;
                            };
                            if m.is_file()
                                && m.nlink() == 1
                                && m.uid() == unsafe { libc::geteuid() }
                            {
                                self.created
                                    .insert(name.into(), (version, outputs::stamp(&m)));
                            }
                            check(self.created.len() <= 128, "too many deliverables")?;
                        }
                    }
                    _ => {}
                }
            }
            _ => {}
        }
        Ok(())
    }
    fn linked(&self, root: &Path, name: &str) -> bool {
        self.done
            && self
                .final_text
                .split("](")
                .skip(1)
                .filter_map(|s| s.split_once(')'))
                .any(|(target, _)| {
                    let path = Path::new(target.strip_prefix("./").unwrap_or(target));
                    path == Path::new(name) || path == root.join(name)
                })
    }
}

pub(super) fn run(profile: &Path) -> R<()> {
    let (origin, grant) = client::credentials(profile)?;
    let channel = std::sync::Arc::new(Channel {
        origin,
        grant,
        ca: client::roots(profile)?,
    });
    let base = Path::new("/tmp")
        .canonicalize()?
        .join(format!("collab-{}", nonce()?));
    fs::create_dir(&base)?;
    let root = base.join("work");
    fs::create_dir(&root)?;
    let dir = File::open(&root)?;
    let socket = base.join("bus");
    let listener = UnixListener::bind(&socket)?;
    eprintln!(
        "Shared task. Only supply team-safe input. Linked text deliverables will be sent to the channel. Local files: {}",
        root.display()
    );
    let home = env::var_os("CODEX_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(env::var_os("HOME").unwrap_or_default()).join(".codex"));
    check(
        home.is_absolute()
            && ["AGENTS.md", "AGENTS.override.md", "hooks.json"]
                .iter()
                .all(|n| {
                    fs::symlink_metadata(home.join(n))
                        .is_err_and(|e| e.kind() == io::ErrorKind::NotFound)
                }),
        "Use a clean Codex profile without global instructions or hooks",
    )?;
    let mut cmd = Command::new("codex");
    cmd.env_clear()
        .current_dir(&root)
        .env("PATH", env::var_os("PATH").ok_or("PATH missing")?)
        .env("LANG", "en_US.UTF-8")
        .env("HOME", &base)
        .env("CFFIXED_USER_HOME", &base)
        .env("TMPDIR", &base)
        .env("CODEX_HOME", home);
    cmd.args([
        "exec",
        "--ephemeral",
        "--json",
        "--ignore-user-config",
        "--ignore-rules",
        "--skip-git-repo-check",
    ]);
    for feature in ["memories", "shell_tool", "multi_agent", "plugins"] {
        cmd.args(["--disable", feature]);
    }
    for flag in [
        r#"default_permissions="shared""#,
        r#"permissions.shared.filesystem={":minimal"="read",":workspace_roots"="write"}"#,
        r#"cli_auth_credentials_store="file""#,
        r#"approval_policy="never""#,
        r#"web_search="disabled""#,
        r#"shell_environment_policy.inherit="none""#,
        r#"mcp_servers.collab.default_tools_approval_mode="approve""#,
        &format!("mcp_servers.collab.command={}", json!(env::current_exe()?)),
        &format!(
            "mcp_servers.collab.args={}",
            json!(["--socket", socket, "session"])
        ),
    ] {
        cmd.args(["-c", flag]);
    }
    let mut child = cmd.arg("-").stdout(Stdio::piped()).spawn()?;
    let result = (|| -> R<()> {
        let mut lines = BufReader::new(child.stdout.take().unwrap());
        let mut next = || -> R<Option<Value>> {
            let mut line = Vec::new();
            if lines.by_ref().take(524289).read_until(b'\n', &mut line)? == 0 {
                return Ok(None);
            }
            check(line.len() <= 524288, "oversized provider event")?;
            Ok(Some(serde_json::from_slice(&line)?))
        };
        let first = next()?.ok_or("missing provider session")?;
        let id = first["thread_id"]
            .as_str()
            .filter(|s| chat::uuid(s) && first["type"] == "thread.started")
            .ok_or("invalid provider session")?;
        let key = chat::thread(&channel.origin, &channel.grant, "codex", id);
        let reader = channel.clone();
        let thread = key.clone();
        let id = id.to_owned();
        std::thread::spawn(move || {
            let Ok((stream, _)) = listener.accept() else {
                return;
            };
            drop(listener);
            let _ =
                collab::mcp::serve_reader(BufReader::new(&stream), &stream, |meta, op, args| {
                    if meta["threadId"] != id || collab::Query::deserialize(&args).is_err() {
                        return Err(collab::Error::Denied);
                    }
                    local::exchange_with(&thread, op, args, |op, b| reader.send(op, b))
                        .map_err(|_| collab::Error::Denied)
                });
        });
        channel.post(&key, "activity", "started", None)?;
        let mut turn = Turn::default();
        let mut drafting = false;
        let mut revising = false;
        while let Some(v) = next()? {
            turn.event(&v, &root)?;
            if !drafting && !turn.created.is_empty() {
                channel.post(&key, "progress", "Preparing a document", None)?;
                drafting = true;
            }
            if !revising && turn.created.values().any(|(n, _)| *n > 1) {
                channel.post(&key, "progress", "Revising a document", None)?;
                revising = true;
            }
        }
        check(
            child.wait()?.success() && turn.done,
            "incomplete task, no files shared",
        )?;
        println!("{}", turn.final_text);
        let mut count = 0;
        for (name, (version, stamp)) in &turn.created {
            if !turn.linked(&root, name) {
                continue;
            }
            let body = outputs::text(&dir, name, *stamp).ok_or("unsafe or changed output")?;
            count += 1;
            let ext = name.rsplit_once('.').unwrap().1;
            let public = format!("document-{count}.{ext}");
            channel.post(&key, "artifact", &body, Some(&public))?;
            channel.post(
                &key,
                "progress",
                &format!("Delivered {public} (revision {version})"),
                None,
            )?;
        }
        eprintln!("Shared {count} deliverable(s).");
        channel.post(&key, "activity", "ended", None)
    })();
    let _ = child.kill();
    let _ = child.wait();
    let _ = fs::remove_file(socket);
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_a_finished_linked_session_creation_can_be_read() -> R<()> {
        let root = env::temp_dir().join(nonce()?);
        fs::create_dir(&root)?;
        let dir = File::open(&root)?;
        let mut turn = Turn::default();
        for (name, kind) in [
            ("report.md", "add"),
            ("notes.md", "add"),
            ("other.md", "update"),
        ] {
            let path = root.join(name);
            fs::write(&path, "draft")?;
            turn.event(&json!({"type":"item.completed","item":{"type":"file_change","status":"completed","changes":[{"path":path,"kind":kind}]}}),&root)?;
        }
        let report = root.join("report.md");
        fs::write(&report, "finished")?;
        turn.event(&json!({"type":"item.completed","item":{"type":"file_change","status":"completed","changes":[{"path":report,"kind":"update"}]}}),&root)?;
        turn.event(&json!({"type":"item.completed","item":{"type":"agent_message","text":"[deliverable](report.md) [other](other.md)"}}),&root)?;
        assert!(!turn.linked(&root, "report.md"));
        turn.event(&json!({"type":"turn.completed"}), &root)?;
        assert!(!turn.created.contains_key("other.md"));
        assert!(!turn.linked(&root, "notes.md"));
        assert!(turn.linked(&root, "report.md"));
        let (version, stamp) = turn.created["report.md"];
        assert_eq!(version, 2);
        assert_eq!(
            outputs::text(&dir, "report.md", stamp).as_deref(),
            Some("finished")
        );
        fs::rename(root.join("other.md"), &report)?;
        assert!(outputs::text(&dir, "report.md", stamp).is_none());
        fs::remove_dir_all(root)?;
        Ok(())
    }
    #[test]
    fn no_agent_publication_surface() -> R<()> {
        let frames=br#"{"jsonrpc":"2.0","id":1,"method":"tools/list"}
{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"publish","arguments":{"body":"private"}}}
"#;
        let mut out = Vec::new();
        collab::mcp::serve_reader(&frames[..], &mut out, |_, _, _| panic!("reached host"))?;
        let responses = serde_json::Deserializer::from_slice(&out)
            .into_iter::<Value>()
            .collect::<Result<Vec<_>, _>>()?;
        assert_eq!(
            responses[0]["result"]["tools"]
                .as_array()
                .unwrap()
                .iter()
                .map(|t| t["name"].as_str().unwrap())
                .collect::<Vec<_>>(),
            ["query", "subscribe"]
        );
        assert_eq!(responses[1]["result"]["isError"], true);
        Ok(())
    }
}
