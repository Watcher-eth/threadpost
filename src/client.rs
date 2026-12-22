use super::*;
use sha2::{Digest, Sha256};
use std::os::unix::net::{UnixListener, UnixStream};

pub(super) fn key_ok(key: &str) -> bool {
    key.len() == 64 && key.bytes().all(|b| b.is_ascii_hexdigit())
}
// Only idempotent document uploads retry these transport outcomes.
#[derive(Debug)]
pub(super) struct Transient(&'static str);
impl std::fmt::Display for Transient {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.0)
    }
}
impl std::error::Error for Transient {}
pub(super) fn post(
    origin: &str,
    key: &str,
    path: &str,
    body: Value,
    ca: Option<&[u8]>,
) -> R<Value> {
    post_with_timeout(origin, key, path, body, ca, Duration::from_secs(38))
}
pub(super) fn post_with_timeout(
    origin: &str,
    key: &str,
    path: &str,
    body: Value,
    ca: Option<&[u8]>,
    timeout: Duration,
) -> R<Value> {
    check(
        valid_origin(origin) && key_ok(key),
        "invalid client profile",
    )?;
    let payload = serde_json::to_vec(&body)?;
    check(payload.len() <= 65536, "request too large")?;
    let mut tls = ureq::tls::TlsConfig::builder();
    if let Some(pem) = ca {
        check(origin.starts_with("https://"), "custom CA requires HTTPS")?;
        let cert = ureq::tls::Certificate::from_pem(pem).map_err(|_| "invalid CA certificate")?;
        tls = tls.root_certs(ureq::tls::RootCerts::new_with_certs(&[cert]));
    }
    let client: ureq::Agent = ureq::Agent::config_builder()
        .tls_config(tls.build())
        .max_redirects(0)
        .proxy(None)
        .http_status_as_error(false)
        .timeout_global(Some(timeout))
        .build()
        .into();
    let mut res=client.post(format!("{origin}/{path}"))
        .header("Authorization",format!("Bearer {key}")).header("Content-Type","application/json")
        .send(payload.as_slice()).map_err(|_|Transient("connection failed or response unknown. Retry publications with their original request ID"))?;
    match res.status().as_u16() {
        200 => {
            let data = res
                .body_mut()
                .with_config()
                .limit(1024 * 1024)
                .read_to_vec()
                .map_err(|_| Transient("invalid response"))?;
            Ok(serde_json::from_slice(&data).map_err(|_| Transient("invalid response"))?)
        }
        409 => {
            let b = res
                .body_mut()
                .with_config()
                .limit(256)
                .read_to_string()
                .unwrap_or_default();
            if b.contains("id_reused") {
                Err("id_reused".into())
            } else {
                Err("conflict".into())
            }
        }
        401 | 403 => Err("access denied or expired".into()),
        429 => Err(Transient("busy, retry with backoff").into()),
        400 => Err("invalid request".into()),
        500..=599 => Err(Transient("server unavailable").into()),
        _ => Err("unexpected response".into()),
    }
}
pub(super) fn profile(p: &Path, origin: &str, key: &str, mcp: Option<&str>) -> R<()> {
    check(valid_origin(origin) && key_ok(key), "invalid grant")?;
    directory(p)?;
    let path = match mcp {
        Some("codex") => {
            save(&p.join("config.toml"),format!("[mcp_servers.collab]\nurl = \"{origin}/mcp\"\nhttp_headers = {{ Authorization = \"Bearer {key}\" }}\n").as_bytes())?;
            p.join("config.toml")
        }
        Some("claude") => {
            let config = json!({"mcpServers":{"collab":{"type":"http","url":format!("{origin}/mcp"),"headers":{"Authorization":format!("Bearer {key}")}}}});
            save(&p.join("claude.json"), &serde_json::to_vec(&config)?)?;
            p.join("claude.json")
        }
        _ => {
            save(&p.join("origin"), origin.as_bytes())?;
            save(&p.join("grant"), key.as_bytes())?;
            symlink(env::current_exe()?, p.join("collab"))?;
            p.join("collab")
        }
    };
    println!("Private profile: {}", path.display());
    Ok(())
}

pub(super) fn credentials(p: &Path) -> R<(String, String)> {
    private(p)?;
    let origin = read(&p.join("origin"))?.trim().to_owned();
    let key = if p.join("grant").exists() {
        read(&p.join("grant"))?
    } else {
        // Read only the old exact header format, never arbitrary curl options.
        read(&p.join("access.conf"))?
            .trim()
            .strip_prefix("header = \"Authorization: Bearer ")
            .and_then(|k| k.strip_suffix('"'))
            .ok_or("invalid legacy profile")?
            .to_owned()
    };
    check(key_ok(&key) && valid_origin(&origin), "invalid profile")?;
    Ok((origin, key))
}
fn data(op: &str) -> bool {
    matches!(op, "query" | "publish" | "subscribe")
}
pub(super) fn roots(profile: &Path) -> R<Option<Vec<u8>>> {
    let p = profile.join("ca.pem");
    if p.try_exists()? {
        Ok(Some(read(&p)?.into_bytes()))
    } else {
        Ok(None)
    }
}
pub(super) fn invoke(profile: &Path, op: &str, body: Value) -> R<Value> {
    check(data(op), "invalid operation")?;
    let (origin, key) = credentials(profile)?;
    post(
        &origin,
        &key,
        &format!("v1/{op}"),
        body,
        roots(profile)?.as_deref(),
    )
}

// One bounded JSON line per connection. Never wait for the peer to close
// before processing a complete request.
fn receive(stream: &UnixStream, limit: u64) -> R<Value> {
    use std::io::BufRead;
    let mut data = Vec::new();
    io::BufReader::new(stream)
        .take(limit + 1)
        .read_until(b'\n', &mut data)?;
    check(data.len() as u64 <= limit, "frame too large")?;
    Ok(serde_json::from_slice(&data)?)
}
fn send(stream: &mut UnixStream, value: &Value) -> R<()> {
    let mut data = serde_json::to_vec(value)?;
    data.push(b'\n');
    Ok(stream.write_all(&data)?)
}
pub(super) fn private_broker(profile: &Path) -> R<()> {
    let dir = Path::new("/tmp").join(format!("collab-{}", nonce()?));
    fs::create_dir(&dir)?;
    broker(profile, &dir.join("bus"))
}

// One owner-controlled process per isolated runner. Only data operations reach the host.
pub(super) fn broker(profile: &Path, path: &Path) -> R<()> {
    private(path.parent().ok_or("missing socket directory")?)?;
    credentials(profile)?;
    invoke(profile, "query", json!({"after":i64::MAX}))?;
    let listener = UnixListener::bind(path)?;
    eprintln!(
        "Agent access ready. Keep this process open and expose only this socket to the sandbox."
    );
    eprintln!("collab --socket {} query", path.display());
    relay(profile, listener)
}
pub(super) fn relay(profile: &Path, listener: UnixListener) -> R<()> {
    for incoming in listener.incoming() {
        let mut stream = incoming?;
        stream.set_read_timeout(Some(Duration::from_secs(3)))?;
        stream.set_write_timeout(Some(Duration::from_secs(3)))?;
        let result = (|| -> R<Value> {
            let v: Value = receive(&stream, 66000)?;
            if v["op"] == "binding" {
                return bind_local(profile, &v["body"]);
            }
            invoke(
                profile,
                v["op"].as_str().ok_or("method")?,
                v["body"].clone(),
            )
        })();
        let reply = match result {
            Ok(v) => json!({"ok":v}),
            Err(_) => json!({"error":"denied"}),
        };
        let _ = send(&mut stream, &reply);
    }
    Ok(())
}
// Local bookkeeping only. No path, credential or delivery state crosses the network.
fn bind_local(profile: &Path, body: &Value) -> R<Value> {
    let label = body["label"].as_str().ok_or("missing label")?;
    check(
        valid(label) && label.len() <= 32,
        "invalid public thread label",
    )?;
    let (origin, grant) = credentials(profile)?;
    let id = format!(
        "{:x}",
        Sha256::digest(format!("collab-thread/{origin}/{grant}/{label}"))
    );
    let key = format!("thread.{label}.{}", &id[..24]);
    let db = rusqlite::Connection::open(profile.join("checkpoints.db"))?;
    db.execute_batch(
        "CREATE TABLE IF NOT EXISTS inbox(thread TEXT PRIMARY KEY, seen INTEGER NOT NULL)",
    )?;
    if let Some(n) = body["seen"].as_i64() {
        check(n > 0, "invalid inbox cursor")?;
        db.execute("INSERT INTO inbox VALUES(?1,?2) ON CONFLICT(thread) DO UPDATE SET seen=max(seen,excluded.seen)",rusqlite::params![key,n])?;
    }
    let seen: i64 = db.query_row(
        "SELECT coalesce(max(seen),0) FROM inbox WHERE thread=?",
        [&key],
        |r| r.get(0),
    )?;
    Ok(json!({"thread":key,"seen":seen}))
}

pub(super) fn binding(socket: &Path, label: &str, seen: Option<i64>) -> R<(String, i64)> {
    let v = roundtrip(socket, "binding", json!({"label":label,"seen":seen}))?;
    Ok((
        v["thread"].as_str().ok_or("missing thread")?.to_owned(),
        v["seen"].as_i64().ok_or("missing cursor")?,
    ))
}

pub(super) fn socket(path: &Path, op: &str, body: Value) -> R<Value> {
    check(data(op), "invalid operation")?;
    roundtrip(path, op, body)
}
fn roundtrip(path: &Path, op: &str, body: Value) -> R<Value> {
    let mut stream = UnixStream::connect(path)?;
    stream.set_read_timeout(Some(Duration::from_secs(42)))?;
    stream.set_write_timeout(Some(Duration::from_secs(3)))?;
    send(&mut stream, &json!({"op":op,"body":body}))?;
    stream.shutdown(std::net::Shutdown::Write)?;
    let mut reply: Value = receive(&stream, 131072)?;
    check(
        reply.get("ok").is_some(),
        "broker denied request or upstream unavailable",
    )?;
    Ok(reply["ok"].take())
}

fn checkpoint(dir: &Path, name: &str, op: &str, mut body: Value) -> R<Value> {
    check(valid(name) && body.is_object(), "invalid checkpoint")?;
    let (origin, key) = credentials(dir)?;
    let id = format!("{:x}", Sha256::digest(format!("{origin}/{key}")));
    let mut db = rusqlite::Connection::open(dir.join("checkpoints.db"))?;
    db.execute_batch("PRAGMA synchronous=FULL;CREATE TABLE IF NOT EXISTS checkpoint(
       grant_id TEXT,name TEXT,filter TEXT,committed INTEGER,pending INTEGER, PRIMARY KEY(grant_id,name));")?;
    if op == "ack" {
        let n = body["cursor"].as_i64().ok_or("invalid cursor")?;
        check(db.execute("UPDATE checkpoint SET committed=?3 WHERE grant_id=?1 AND name=?2 AND pending=?3 AND committed<=?3",
         rusqlite::params![id,name,n])?==1,"cursor was not delivered or has been superseded")?;
        return Ok(json!({"acknowledged":n}));
    }
    check(
        matches!(op, "query" | "subscribe") && body.get("after").is_none(),
        "checkpoint controls after",
    )?;
    let mut filter = body.clone();
    for k in ["limit", "wait_ms"] {
        filter.as_object_mut().unwrap().remove(k);
    }
    let hash = format!("{:x}", Sha256::digest(filter.to_string()));
    db.execute(
        "INSERT OR IGNORE INTO checkpoint VALUES(?1,?2,?3,0,0)",
        rusqlite::params![id, name, hash],
    )?;
    let (prior, after): (String, i64) = db.query_row(
        "SELECT filter,committed FROM checkpoint WHERE grant_id=? AND name=?",
        rusqlite::params![id, name],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?;
    check(prior == hash, "checkpoint filter changed. Use a new name")?;
    body["after"] = json!(after);
    let response = post(
        &origin,
        &key,
        &format!("v1/{op}"),
        body,
        roots(dir)?.as_deref(),
    )?;
    let cursor = response["cursor"].as_i64().ok_or("missing cursor")?;
    let tx = db.transaction()?;
    check(
        cursor >= after
            && tx.execute(
                "UPDATE checkpoint SET pending=? WHERE grant_id=? AND name=? AND committed=?",
                rusqlite::params![cursor, id, name, after],
            )? == 1,
        "stale checkpoint",
    )?;
    tx.commit()?;
    Ok(response)
}
pub(super) fn call(path: &Path, mut args: Vec<String>, via_socket: bool) -> R<()> {
    let op = args.remove(0);
    let mut outputs = args.len() == 2 && args[1] == "--outputs";
    if via_socket && op == "mcp" && (args.len() <= 1 || outputs) {
        use std::cell::{Cell, RefCell};
        let label = args.first();
        let bound = label.map(|l| binding(path, l, None)).transpose()?;
        let cursor = Cell::new(bound.as_ref().map_or(0, |b| b.1));
        let delivered = RefCell::new(Vec::new());
        let next = Cell::new(0);
        let mut last_hint = 0;
        let mut active = Vec::new();
        let mut last_update = 0;
        collab::mcp::serve_with(
            |name, mut body| {
                if bound.is_some() && body["view"] == "inbox" && body.get("after").is_none() {
                    body["after"] = json!(cursor.get());
                }
                let page = match &bound {
                    Some((thread, _)) => local::exchange(path, thread, name, body),
                    None => socket(path, name, body),
                }
                .map_err(|_| collab::Error::Denied)?;
                *delivered.borrow_mut() = page["events"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter(|e| e.get("body").is_some())
                    .filter_map(|e| e["id"].as_i64())
                    .collect();
                Ok(page)
            },
            || {
                let mut hints = Vec::new();
                if std::mem::take(&mut outputs) {
                    hints.push("Collab Outputs/ automatically shares saved .txt, .md and .csv files with the channel. Keep private data outside.".to_string());
                }
                let page = socket(
                    path,
                    "query",
                    json!({"view":"context","after":cursor.get(),"limit":32}),
                )
                .ok()?;
                if let Some(peers) = page["active"].as_array()
                    && *peers != active
                {
                    active = peers.clone();
                    hints.push(format!("Active peer threads: {}", json!(active)));
                }
                let mut high = last_update;
                let mut updates = Vec::new();
                for pair in page["updates"].as_array()? {
                    let id = pair[0].as_i64()?;
                    if id > last_update {
                        updates.push(format!("{} #{id}", pair[1].as_str()?));
                        high = high.max(id);
                    }
                }
                last_update = high;
                if !updates.is_empty() {
                    hints.push(format!("Peer updates: {}", updates.join(", ")))
                }
                let read = delivered.take();
                // Never advance past a gap, a filtered result or a metadata-only read.
                let pending = page["events"].as_array()?;
                let n = pending
                    .iter()
                    .take_while(|e| e["id"].as_i64().is_some_and(|id| read.contains(&id)))
                    .count();
                if n > 0 {
                    next.set(pending[n - 1]["id"].as_i64()?);
                }
                let start = pending
                    .partition_point(|e| e["id"].as_i64().is_some_and(|id| id <= last_hint))
                    .max(n);
                let end = (start + 8).min(pending.len());
                if start < end {
                    hints.push(notice(&json!({"events":&pending[start..end]}))?);
                    last_hint = pending[end - 1]["id"].as_i64()?;
                }
                (!hints.is_empty()).then(|| hints.join(". "))
            },
            || {
                let seen = next.replace(0);
                if seen > 0 {
                    if let Some(l) = label {
                        let _ = binding(path, l, Some(seen));
                    }
                    cursor.set(seen);
                }
            },
            bound.is_some(),
            io::stdin().lock(),
            io::stdout().lock(),
        )?;
        return Ok(());
    }
    if matches!(op.as_str(), "threads" | "inbox") && args.is_empty() {
        let q = json!({"view":op});
        let v = if via_socket {
            socket(path, "query", q)?
        } else {
            invoke(path, "query", q)?
        };
        println!("{v}");
        return Ok(());
    }
    let result = if op == "ack" && args.len() == 2 && !via_socket {
        checkpoint(
            path,
            &args[0],
            &op,
            json!({"cursor":args[1].parse::<i64>()?}),
        )?
    } else {
        let mark = option(&mut args, "--checkpoint")?;
        check(
            data(&op) && args.is_empty(),
            "expected query, publish or subscribe",
        )?;
        let bytes = if io::stdin().is_terminal() {
            vec![]
        } else {
            input(io::stdin(), 65536)?
        };
        let body = if bytes.is_empty() {
            json!({})
        } else {
            serde_json::from_slice(&bytes)?
        };
        if let Some(name) = mark {
            check(!via_socket, "checkpoints require a profile")?;
            checkpoint(path, &name, &op, body)?
        } else if via_socket {
            socket(path, &op, body)?
        } else {
            invoke(path, &op, body)?
        }
    };
    println!("{result}");
    Ok(())
}

// Never include peer-controlled text in tool descriptions or terminal hints.
pub(super) fn notice(page: &Value) -> Option<String> {
    let mut ids = vec![];
    for event in page["events"].as_array()? {
        let kind = event["kind"].as_str()?;
        ids.push(format!("{kind} #{}", event["id"].as_i64()?));
    }
    (!ids.is_empty()).then(|| format!("Collab updates (query by id): {}", ids.join(", ")))
}

pub(super) fn follow(profile: &Path) {
    let path = profile.to_owned();
    std::thread::spawn(move || {
        let mut cursor = 0;
        let mut fallback = 0;
        loop {
            let page = if fallback > 0 {
                std::thread::sleep(Duration::from_secs(3));
                fallback -= 1;
                invoke(&path, "query", json!({"view":"notices","after":cursor}))
            } else {
                invoke(
                    &path,
                    "subscribe",
                    json!({"view":"notices","after":cursor,"wait_ms":20000}),
                )
            };
            match page {
                Ok(page) => {
                    let Some(next) = page["cursor"].as_i64() else {
                        break;
                    };
                    cursor = next;
                    if let Some(hint) = notice(&page) {
                        eprintln!("{hint}");
                    }
                }
                Err(e) if e.to_string().contains("busy") => {
                    fallback = 10;
                }
                Err(_) => {
                    eprintln!("collab: live notifications unavailable, check inbox on reconnect");
                    break;
                }
            }
        }
    });
}
