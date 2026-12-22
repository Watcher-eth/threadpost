//! Codex Desktop. No transcript, filesystem watch, app server or model write tool.
//! Only the live, owner-approved MCP connection can receive projected edits.
use super::*;
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, HashSet};
use std::os::unix::net::{UnixListener, UnixStream};
use std::sync::{Arc, Mutex};

pub(super) fn hooks(profile: &Path, folder: &str) -> R<String> {
    let quote = |p: &Path| format!("'{}'", p.to_string_lossy().replace('\'', "'\"'\"'"));
    let command = format!(
        "{} --profile {} capture {}",
        quote(&env::current_exe()?),
        quote(profile),
        folder
    );
    Ok(format!(
        r#"
[[hooks.PostToolUse]]
matcher = "^apply_patch$"
[[hooks.PostToolUse.hooks]]
type = "command"
command = {}
timeout = 2

[[hooks.Stop]]
[[hooks.Stop.hooks]]
type = "mcp_tool"
server = "collab"
tool = "observe"
timeout = 2
input = {{ session = "${{session_id}}", batch = "${{turn_id}}" }}

[[hooks.PreToolUse]]
matcher = "^apply_patch$"
[[hooks.PreToolUse.hooks]]
type = "mcp_tool"
server = "collab"
tool = "observe"
timeout = 2
input = {{ session = "${{session_id}}", batch = "resume" }}
"#,
        json!(command)
    ))
}

fn socket(folder: &str, key: &str) -> PathBuf {
    let hash = format!("{:x}", Sha256::digest(format!("capture/{folder}/{key}")));
    Path::new("/tmp").join(format!("collab-{hash}.sock"))
}

// Never wrap hook stdin in BufReader. Read exactly through the routing ID.
// Unexpected field order, child metadata and unknown producers fail closed.
pub(super) fn route(r: &mut impl Read, field: &[u8]) -> Option<(String, Vec<u8>)> {
    let mut prefix = Vec::new();
    let mut raw = || {
        if prefix.len() >= 4096 {
            return None;
        }
        let mut b = [0];
        r.read_exact(&mut b).ok()?;
        prefix.push(b[0]);
        Some(b[0])
    };
    let mut byte = || loop {
        let b = raw()?;
        if !b.is_ascii_whitespace() {
            return Some(b);
        }
    };
    if byte()? != b'{' {
        return None;
    }
    loop {
        if byte()? != b'"' {
            return None;
        }
        let mut name = Vec::new();
        loop {
            let b = byte()?;
            if b == b'"' {
                break;
            }
            if !b.is_ascii_alphabetic() && b != b'_' {
                return None;
            }
            name.push(b)
        }
        if name != field
            && !matches!(
                name.as_slice(),
                b"cwd" | b"hook_event_name" | b"model" | b"permission_mode"
            )
        {
            return None;
        }
        if byte()? != b':' || byte()? != b'"' {
            return None;
        }
        if name == field {
            let mut id = String::new();
            for _ in 0..36 {
                id.push(char::from(byte()?))
            }
            if byte()? != b'"' || !chat::uuid(&id) {
                return None;
            }
            return Some((id, prefix));
        }
        loop {
            match byte()? {
                b'"' => break,
                b'\\' => {
                    byte()?;
                }
                _ => {}
            }
        }
        if byte()? != b',' {
            return None;
        }
    }
}

fn accept(profile: &Path, folder: &str, r: &mut impl Read) -> R<()> {
    let Some((id, mut bytes)) = route(r, b"session_id") else {
        return Ok(());
    };
    let (origin, grant) = client::credentials(profile)?;
    let key = chat::thread(&origin, &grant, "codex", &id);
    let Ok(mut stream) = UnixStream::connect(socket(folder, &key)) else {
        return Ok(());
    };
    stream.set_read_timeout(Some(Duration::from_secs(1)))?;
    stream.set_write_timeout(Some(Duration::from_secs(1)))?;
    let mut ok = [0];
    stream.read_exact(&mut ok)?;
    check(ok == [1], "no lease")?;
    #[cfg(debug_assertions)]
    let started = std::time::Instant::now();
    #[cfg(debug_assertions)]
    chat::trace(profile, started, "leased_edit");
    bytes.extend(input(r, 131072)?);
    let v: Value = serde_json::from_slice(&bytes)?;
    let root = env::current_dir()?.canonicalize()?;
    check(
        v["session_id"] == id
            && v["agent_id"].is_null()
            && v["agent_type"].is_null()
            && v["hook_event_name"] == "PostToolUse"
            && v["tool_name"] == "apply_patch"
            && v["tool_target_is_remote"] != true
            && local::folder_id(&root) == folder
            && v["cwd"] == json!(root),
        "wrong scope",
    )?;
    let patch = v["tool_input"]["command"].as_str().ok_or("missing patch")?;
    let response = v["tool_response"]
        .as_str()
        .or_else(|| v["tool_response"]["output"].as_str())
        .unwrap_or_default();
    let success = response
        .lines()
        .any(|line| line == "Success. Updated the following files:");
    #[cfg(debug_assertions)]
    chat::trace(
        profile,
        started,
        if success {
            "edit_success"
        } else {
            "missing_success"
        },
    );
    let event =
        json!({"turn":v["turn_id"],"call":v["tool_use_id"],"patch":patch,"success":success});
    stream.write_all(&serde_json::to_vec(&event)?)?;
    stream.shutdown(std::net::Shutdown::Write)?;
    stream.read_exact(&mut ok)?;
    Ok(())
}
pub(super) fn capture(profile: &Path, folder: &str) {
    // Duplicate fd 0 without std::io::stdin's read-ahead.
    use std::os::fd::AsFd;
    if let Ok(fd) = io::stdin().as_fd().try_clone_to_owned() {
        let mut input = File::from(fd);
        let _ = accept(profile, folder, &mut input);
    }
    println!("{{}}");
}

#[derive(Default)]
struct Batch {
    turn: String,
    calls: HashSet<String>,
    docs: BTreeMap<String, (usize, String)>,
    dirty: HashSet<String>,
    blocked: bool,
    saw_pre: bool,
    saw_stop: bool,
    awaiting_edit: bool,
    missed_stop: bool,
    recovery: Option<Recovery>,
}
impl Batch {
    fn apply(&mut self, root: &Path, event: Value) -> Option<()> {
        let turn = event["turn"].as_str().filter(|s| chat::uuid(s))?;
        if self.turn != turn {
            // Only reuse previously completed projections. Never reopen workspace files.
            self.missed_stop |= !self.dirty.is_empty();
            if self.blocked || !self.dirty.is_empty() {
                self.docs.clear();
            }
            self.turn = turn.into();
            self.calls.clear();
            self.dirty.clear();
            self.blocked = false;
        }
        self.awaiting_edit = false;
        let call = event["call"].as_str()?;
        if self.blocked || self.calls.len() >= 128 || call.is_empty() {
            return None;
        }
        if !self.calls.insert(call.into()) {
            return Some(());
        }
        if event["success"] != true {
            return None;
        }
        let mut lines = event["patch"].as_str()?.lines().peekable();
        if lines.next()? != "*** Begin Patch" {
            return None;
        }
        while let Some(header) = lines.next() {
            if header == "*** End Patch" {
                return lines.next().is_none().then_some(());
            }
            let (op, path) = header.split_once(": ")?;
            let p = Path::new(path);
            let name = p.strip_prefix(root).unwrap_or(p).to_str()?;
            let mut changes = Vec::new();
            while lines.peek().is_some_and(|s| !s.starts_with("*** ")) {
                changes.push(lines.next()?)
            }
            if !document_path(name) {
                continue;
            }
            // A replacement or deletion ends the prior document's provenance.
            if matches!(op, "*** Add File" | "*** Delete File")
                && let Some(recovery) = &self.recovery
            {
                let marker = recovery.consent.with_extension(alias(&recovery.key, name));
                if marker.try_exists().ok()? {
                    fs::remove_file(marker).ok()?;
                }
            }
            match op {
                "*** Add File" => {
                    let mut body = String::new();
                    for line in changes {
                        body.push_str(line.strip_prefix('+')?);
                        body.push('\n')
                    }
                    self.docs.remove(name);
                    if collab::output_text(&body) {
                        self.dirty.insert(name.into());
                        self.docs.insert(name.into(), (1, body));
                    }
                }
                "*** Update File" => {
                    if !self.docs.contains_key(name)
                        && let Some(recovery) = &self.recovery
                        && let Some(prior) = recovery.restore(name)
                    {
                        self.docs.insert(name.into(), prior);
                    }
                    if let Some((version, body)) = self.docs.get_mut(name) {
                        *body = revise(body, &changes)?;
                        *version += 1;
                        self.dirty.insert(name.into());
                    }
                }
                "*** Delete File" => {
                    self.dirty.remove(name);
                    self.docs.remove(name);
                }
                _ => return None,
            }
            if self.docs.len() > 16 {
                return None;
            }
        }
        None
    }
}

// Validate each component without resolving or reading the workspace.
pub(super) fn document_path(name: &str) -> bool {
    let mut parts = name.rsplit('/');
    let file = parts.next().unwrap_or_default();
    let mut depth = 0;
    let file = file
        .strip_suffix(".rst")
        .or_else(|| file.strip_suffix(".tsv"))
        .map(|stem| format!("{stem}.txt"))
        .unwrap_or_else(|| file.to_owned());
    collab::output_name(&file)
        && parts.all(|segment| {
            depth += 1;
            depth <= 8 && collab::output_name(&format!("{segment}.txt"))
        })
}

// Only exact, unique hunks against this lease's own creations.
fn revise(before: &str, changes: &[&str]) -> Option<String> {
    let old: Vec<_> = before.lines().collect();
    let mut result = Vec::new();
    let mut pos = 0;
    for hunk in changes
        .split(|line| line.starts_with("@@"))
        .filter(|h| !h.is_empty())
    {
        let mut from = Vec::new();
        let mut to = Vec::new();
        for line in hunk {
            let (op, s) = line.split_at_checked(1)?;
            match op {
                " " => {
                    from.push(s);
                    to.push(s)
                }
                "-" => from.push(s),
                "+" => to.push(s),
                _ => return None,
            }
        }
        if from.is_empty() {
            return None;
        }
        let mut matches = old[pos..]
            .windows(from.len())
            .enumerate()
            .filter(|(_, w)| *w == from);
        let start = pos + matches.next()?.0;
        if matches.next().is_some() {
            return None;
        }
        result.extend_from_slice(&old[pos..start]);
        result.extend(to);
        pos = start + from.len();
    }
    result.extend_from_slice(&old[pos..]);
    let body = result.join("\n") + "\n";
    collab::output_text(&body).then_some(body)
}

pub(super) fn alias(key: &str, name: &str) -> String {
    let ext = match name.rsplit_once('.').unwrap().1 {
        "rst" | "tsv" => "txt",
        ext => ext,
    };
    format!(
        "document-{}.{ext}",
        &format!("{:x}", Sha256::digest(format!("{key}/{name}")))[..24]
    )
}

pub(super) fn events(key: &str, id: &str, name: &str, version: usize, body: &str) -> [Value; 2] {
    let token = format!("{:x}", Sha256::digest(format!("{key}/{id}/{name}")));
    let alias = alias(key, name);
    [
        json!({"request":token,"key":key,"kind":"artifact","file_name":alias,"body":body,"revision":version}),
        json!({"request":format!("revision-{}",&token[..32]),"key":key,"kind":"progress","body":format!("{alias} · revision {version}")}),
    ]
}

// Save only the acknowledged event ID and digest under an opaque name.
// No workspace reads, transcript access or document bodies on disk.
pub(super) struct Recovery {
    pub profile: PathBuf,
    pub consent: PathBuf,
    pub key: String,
    pub origin: String,
    pub grant: String,
}
impl Recovery {
    pub(super) fn restore(&self, name: &str) -> Option<(usize, String)> {
        let file = alias(&self.key, name);
        let marker = self.consent.with_extension(&file);
        if read(&self.consent).ok()? != "both" {
            return None;
        }
        let (id, hash): (i64, String) = serde_json::from_str(&read(&marker).ok()?).ok()?;
        let (origin, grant) = client::credentials(&self.profile).ok()?;
        if origin != self.origin || grant != self.grant {
            return None;
        }
        let page = client::post_with_timeout(
            &origin,
            &grant,
            "v1/query",
            json!({"key":self.key,"id":id}),
            client::roots(&self.profile).ok()?.as_deref(),
            Duration::from_millis(850),
        )
        .ok()?;
        let item = &page["events"][0];
        let body = item["body"].as_str()?;
        let revision = usize::try_from(item["revision"].as_u64()?).ok()?;
        if item["id"] != id
            || item["key"] != self.key
            || item["file_name"] != file
            || !collab::output_text(body)
            || format!("{:x}", Sha256::digest(body.as_bytes())) != hash
            || revision == 0
            || revision >= i64::MAX as usize
            || read(&self.consent).ok()? != "both"
        {
            return None;
        }
        Some((revision, body.to_owned()))
    }
}

// A killed adapter cannot unlink its socket. Never replace a live endpoint,
// a regular file, a symlink, or another user's socket.
fn bind_capture(path: &Path) -> R<UnixListener> {
    use std::os::unix::fs::FileTypeExt;
    let err = match UnixListener::bind(path) {
        Ok(listener) => return Ok(listener),
        Err(e) if e.kind() == io::ErrorKind::AddrInUse => e,
        Err(e) => return Err(e.into()),
    };
    let old = fs::symlink_metadata(path)?;
    if !old.file_type().is_socket() || old.uid() != unsafe { libc::geteuid() } || old.nlink() != 1 {
        return Err(err.into());
    }
    if !matches!(UnixStream::connect(path), Err(e) if e.kind()==io::ErrorKind::ConnectionRefused) {
        return Err(err.into());
    }
    let now = fs::symlink_metadata(path)?;
    check(
        (old.dev(), old.ino()) == (now.dev(), now.ino()),
        "socket changed",
    )?;
    fs::remove_file(path)?;
    Ok(UnixListener::bind(path)?)
}

pub(super) struct Lease {
    path: PathBuf,
    batch: Arc<Mutex<Batch>>,
    closed: Arc<std::sync::atomic::AtomicBool>,
}
impl Lease {
    pub(super) fn start(root: PathBuf, key: &str, recovery: Option<Recovery>) -> R<Self> {
        let path = socket(&local::folder_id(&root), key);
        let listener = bind_capture(&path)?;
        let batch = Arc::new(Mutex::new(Batch {
            recovery,
            ..Default::default()
        }));
        let weak = Arc::downgrade(&batch);
        let closed = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let shutdown = closed.clone();
        std::thread::spawn(move || {
            for incoming in listener.incoming() {
                if shutdown.load(std::sync::atomic::Ordering::Acquire) {
                    break;
                }
                let Some(state) = weak.upgrade() else { break };
                let Ok(mut stream) = incoming else { break };
                let _ = stream.set_read_timeout(Some(Duration::from_secs(1)));
                if stream.write_all(&[1]).is_err() {
                    continue;
                }
                let input = input(&mut stream, 131072);
                if matches!(&input,Ok(bytes) if bytes.is_empty()) {
                    continue;
                }
                let event = input.ok().and_then(|b| serde_json::from_slice(&b).ok());
                let Ok(mut state) = state.lock() else { break };
                if event.and_then(|e| state.apply(&root, e)).is_none() {
                    state.blocked = true;
                    state.docs.clear()
                }
                let _ = stream.write_all(&[1]);
            }
        });
        Ok(Self {
            path,
            batch,
            closed,
        })
    }
    // Only observed callbacks prove execution. Do not inspect global trust settings.
    pub(super) fn health(&self) -> Value {
        let batch = self.batch.lock().unwrap();
        let mut status =
            json!({"pre_edit":batch.saw_pre,"edit":!batch.turn.is_empty(),"stop":batch.saw_stop});
        let mut missing = Vec::new();
        if !batch.saw_pre {
            missing.push("PreToolUse");
        }
        if batch.turn.is_empty() {
            missing.push("PostToolUse");
        }
        if !batch.saw_stop {
            missing.push("Stop");
        }
        if !missing.is_empty() {
            status["action"] = json!(format!(
                "Not observed yet: {}. After an editor turn, check Settings → Hooks → From Projects. Reload hooks, review and click Trust for the missing Collab entries, then reload and open a fresh chat.",
                missing.join(", ")
            ));
        }
        status
    }
    pub(super) fn finish(&self, id: &str, key: &str) -> (Vec<Value>, Option<&'static str>) {
        let Ok(mut batch) = self.batch.lock() else {
            return (vec![], Some("Collab could not check document capture."));
        };
        // PreToolUse runs before each edit, including on a remembered connection.
        if id == "resume" {
            batch.saw_pre = true;
            batch.awaiting_edit = true;
            return (vec![], None);
        }
        batch.saw_stop = true;
        if std::mem::take(&mut batch.awaiting_edit) {
            // A missing edit may invalidate even an earlier projection in this turn.
            batch.docs.clear();
            batch.dirty.clear();
            return (
                vec![],
                Some(
                    "Collab missed an edit. Check the PostToolUse hook in Desktop settings. No documents sent for this turn.",
                ),
            );
        }
        if batch.turn != id || batch.blocked {
            return (vec![], None);
        }
        let warning = std::mem::take(&mut batch.missed_stop)
            .then_some("Collab missed a previous Stop hook. An earlier update was not sent.");
        let mut out = vec![];
        let dirty = std::mem::take(&mut batch.dirty);
        for (name, (version, body)) in &batch.docs {
            if !dirty.contains(name) {
                continue;
            }
            out.extend(events(key, id, name, *version, body));
        }
        (out, warning)
    }
}
impl Drop for Lease {
    fn drop(&mut self) {
        self.closed
            .store(true, std::sync::atomic::Ordering::Release);
        let _ = UnixStream::connect(&self.path);
        let _ = fs::remove_file(&self.path);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;
    #[test]
    fn native_gate_and_revision() -> R<()> {
        let home = env::temp_dir().join(nonce()?);
        fs::create_dir(&home)?;
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&home, fs::Permissions::from_mode(0o700))?;
        let grant = "a".repeat(64);
        let origin = "http://127.0.0.1:31000";
        for (f, data) in [("origin", origin), ("grant", &grant)] {
            let path = home.join(f);
            save(&path, data.as_bytes())?;
            fs::set_permissions(path, fs::Permissions::from_mode(0o600))?;
        }
        let root = env::current_dir()?.canonicalize()?;
        let folder = local::folder_id(&root);
        let id = "11111111-2222-4333-8444-555555555555";
        let other = "11111111-2222-4333-8444-666666666666";
        let key = chat::thread(origin, &grant, "codex", id);
        let path = socket(&folder, &key);
        drop(UnixListener::bind(&path)?);
        let lease = Lease::start(root.clone(), &key, None)?;
        assert!(Lease::start(root.clone(), &key, None).is_err());
        assert!(
            lease.health()["action"]
                .as_str()
                .unwrap()
                .contains("PreToolUse, PostToolUse, Stop")
        );
        let make = |session: &str, call: &str, patch: &str| {
            json!({"session_id":session,"cwd":root,"turn_id":id,"hook_event_name":"PostToolUse","tool_name":"apply_patch","tool_use_id":call,"tool_input":{"command":patch},"tool_response":"Success. Updated the following files:\nA note.md"}).to_string()
        };
        let data = make(other, "private", "PRIVATE");
        let mut private = Cursor::new(data.as_bytes());
        accept(&home, &folder, &mut private)?;
        assert!((private.position() as usize) < data.find("tool_input").unwrap());
        for (call, patch) in [
            (
                "a",
                "*** Begin Patch\n*** Add File: note.md\n+one\n+draft\n*** End Patch",
            ),
            (
                "b",
                "*** Begin Patch\n*** Update File: note.md\n@@\n one\n-draft\n+done\n*** End Patch",
            ),
        ] {
            accept(&home, &folder, &mut Cursor::new(make(id, call, patch)))?;
        }
        let (docs, warning) = lease.finish(id, &key);
        let health = lease.health();
        let action = health["action"].as_str().unwrap();
        assert!(
            action.contains("PreToolUse")
                && !action.contains("PostToolUse")
                && !action.contains("Stop")
        );
        assert_eq!(warning, None);
        assert_eq!(docs.len(), 2);
        assert_eq!(docs[0]["body"], "one\ndone\n");
        assert!(lease.finish(id, &key).0.is_empty());
        let mut next = Batch::default();
        for path in [
            "../note.md",
            "/outside.txt",
            "private/a.tsv",
            ".git/a.md",
            "a/.env",
            "a/secret.txt",
            "env/b.md",
            "a//b.md",
        ] {
            assert!(!document_path(path));
        }
        assert!(document_path("project/reports/week.tsv"));
        assert!(document_path("team/brief.rst"));
        let update = json!({"turn":other,"call":"second","success":true,"patch":"*** Begin Patch\n*** Update File: note.md\n@@\n-done\n+updated\n*** End Patch"});
        assert!(next.apply(&root, update.clone()).is_some());
        assert!(next.docs.is_empty());
        lease.batch.lock().unwrap().apply(&root, update).unwrap();
        let later = lease.finish(other, &key).0;
        assert_eq!(later[0]["body"], "one\nupdated\n");
        assert_eq!(later[0]["file_name"], docs[0]["file_name"]);
        assert!(later[1]["body"].as_str().unwrap().contains("revision 3"));
        drop(lease);
        let mut unshared = Cursor::new(data.as_bytes());
        accept(&home, &folder, &mut unshared)?;
        assert!((unshared.position() as usize) < data.find("tool_input").unwrap());
        fs::remove_dir_all(home)?;
        Ok(())
    }
}
