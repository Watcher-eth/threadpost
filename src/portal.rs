//! Optional private-network transport. The host is trusted with all content.
use crate::{Error, Kind, Result, Store, mcp, valid_id};
use rusqlite::{OptionalExtension, TransactionBehavior, params};
use serde::Deserialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::{io::Read, path::Path, sync::Arc};
use tiny_http::{Header, Method, Request, Response, Server};

fn secret() -> Result<String> {
    let mut bytes = [0u8; 32];
    std::fs::File::open("/dev/urandom")
        .and_then(|mut f| f.read_exact(&mut bytes))
        .map_err(|_| Error::Storage)?;
    Ok(format!("{:x}", Sha256::digest(bytes)))
}
fn hash(s: &str) -> String {
    format!("{:x}", Sha256::digest(s.as_bytes()))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Offer {
    name: String,
    role: String,
    scopes: Vec<String>,
    artifact: Option<String>,
}

fn scopes_ok(v: &[String]) -> bool {
    (1..=12).contains(&v.len())
        && v.iter().enumerate().all(|(i, s)| {
            valid_id(s) && s.as_bytes()[0].is_ascii_alphanumeric() && !v[..i].contains(s)
        })
}
fn parse(s: &str) -> Result<Vec<String>> {
    serde_json::from_str(s).map_err(|_| Error::Storage)
}

// Leave four of the twelve workers available for writes, reads and revocation.
static WAITERS: AtomicUsize = AtomicUsize::new(0);
struct WaitSlot;
impl WaitSlot {
    fn acquire() -> Result<Self> {
        WAITERS
            .fetch_update(Ordering::Relaxed, Ordering::Relaxed, |n| {
                (n < 8).then_some(n + 1)
            })
            .map_err(|_| Error::Busy)?;
        Ok(Self)
    }
}
impl Drop for WaitSlot {
    fn drop(&mut self) {
        WAITERS.fetch_sub(1, Ordering::Relaxed);
    }
}

// Only a process already holding the private database can perform owner operations locally.
pub fn local(db: &Path, path: &str, body: Value) -> Result<Value> {
    if !matches!(path, "/invite" | "/list" | "/revoke") || !db.is_file() {
        return Err(Error::Denied);
    }
    api(Store::open(db)?, path, None, body)
}
pub fn redeem_local(db: &Path, code: &str, scope: &str) -> Result<Value> {
    api(Store::open(db)?, "/join", Some(code), json!([scope]))
}
fn api(mut store: Store, path: &str, token: Option<&str>, body: Value) -> Result<Value> {
    let digest = token.map(hash);
    if matches!(path, "/mcp" | "/v1/query" | "/v1/publish" | "/v1/subscribe") {
        let (scope, actor): (String, String) = store
            .0
            .query_row(
                "SELECT scope,actor FROM access WHERE digest=?",
                [digest],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .map_err(|_| Error::Denied)?;
        let mut session = store.bind(&scope, &actor)?;
        if session.role == "source" {
            if path != "/v1/publish" {
                return Err(Error::Denied);
            }
            let p: crate::Publication = serde_json::from_value(body).map_err(|_| Error::Invalid)?;
            if p.key.is_some() || p.refs.len() > 1 {
                return Err(Error::Invalid);
            }
            if matches!(p.kind, Kind::Check | Kind::Artifact) {
                let parent = p.refs.first().ok_or(Error::Invalid)?;
                let expected = if p.kind == Kind::Check {
                    "progress"
                } else {
                    "check"
                };
                let status: String=session.db.query_row(
                    "SELECT json_extract(content,'$.body') FROM event WHERE scope=? AND seq=? AND actor=? AND kind=?
                     AND json_extract(content,'$.revision')=?",
                    params![scope,parent,actor,expected,p.revision],|r|r.get(0)).optional()?.ok_or(Error::Denied)?;
                let allowed = if p.kind == Kind::Check {
                    status == "started"
                } else {
                    let policy: Option<String> = session.db.query_row(
                        "SELECT digest FROM source_policy WHERE actor=?",
                        [actor],
                        |r| r.get(0),
                    )?;
                    let policy = policy.ok_or(Error::Denied)?;
                    match crate::reports::names(&policy) {
                        Some(names) => crate::reports::valid(
                            &names,
                            &p.body,
                            p.revision.ok_or(Error::Invalid)?,
                            &status,
                        ),
                        None => status == "pass" && hash(&p.body) == policy,
                    }
                };
                if !allowed {
                    return Err(Error::Denied);
                }
            }
            return session.publish(p);
        }
        if !body.is_object() {
            return Err(Error::Invalid);
        }
        let waiting =
            path == "/v1/subscribe" || (path == "/mcp" && body["params"]["name"] == "subscribe");
        let _slot = waiting.then(WaitSlot::acquire).transpose()?;
        if let Some(op) = path.strip_prefix("/v1/") {
            return session.call(op, body);
        }
        if body.get("id").is_none() {
            return Ok(Value::Null);
        }
        return Ok(mcp::handle(&mut session, &body));
    }
    if matches!(path, "/offer" | "/join") {
        // Reserve the writer lock before checking expiry. Only one redemption can commit.
        let tx = store
            .0
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let (actor,name,role,list,expires):(String,String,String,String,i64)=tx.query_row(
            "SELECT actor,name,role,scopes,expires FROM invitation WHERE digest=? AND expires>unixepoch() AND state='pending'",
            [&digest],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?,r.get(4)?))).map_err(|_|Error::Denied)?;
        let offered = parse(&list)?;
        if path == "/offer" {
            let mut offer = json!({"name":name,"role":role,"scopes":offered,"expires":expires});
            if role == "source" {
                let pin: Option<String> = tx.query_row(
                    "SELECT digest FROM source_policy WHERE actor=?",
                    [&actor],
                    |r| r.get(0),
                )?;
                offer["artifact"] = json!(pin);
            }
            return Ok(offer);
        }
        let chosen: Vec<String> = serde_json::from_value(body).map_err(|_| Error::Invalid)?;
        if !scopes_ok(&chosen) || chosen.iter().any(|s| !offered.contains(s)) {
            return Err(Error::Denied);
        }
        let mut credentials = json!({});
        for scope in &chosen {
            let key = secret()?;
            tx.execute(
                "INSERT INTO member VALUES(?,?,?,1)",
                params![scope, actor, role],
            )?;
            tx.execute(
                "INSERT INTO access VALUES(?,?,?)",
                params![hash(&key), actor, scope],
            )?;
            credentials[scope] = json!(key);
        }
        tx.execute(
            "UPDATE invitation SET state='joined',digest=NULL,scopes=? WHERE actor=?",
            params![json!(chosen).to_string(), actor],
        )?;
        tx.commit()?;
        return Ok(credentials);
    }
    let tx = store
        .0
        .transaction_with_behavior(TransactionBehavior::Immediate)?;
    if token.is_some()
        && !tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM owner WHERE digest=? AND expires>unixepoch())",
            [digest],
            |r| r.get::<_, bool>(0),
        )?
    {
        return Err(Error::Denied);
    }
    let result = match path {
        "/list" => {
            let mut stmt=tx.prepare("SELECT actor,name,role,scopes,CASE WHEN state='pending' AND expires<=unixepoch() THEN 'expired' ELSE state END FROM invitation WHERE state!='revoked' ORDER BY rowid DESC")?;
            let mut rows = stmt.query([])?;
            let mut items = vec![];
            while let Some(r) = rows.next()? {
                let s = |i: usize| r.get::<_, String>(i);
                items.push(json!({"actor":s(0)?,"name":s(1)?,"role":s(2)?,"scopes":parse(&s(3)?)?,"state":s(4)?}));
            }
            json!(items)
        }
        "/invite" => {
            let Offer {
                name,
                role,
                scopes,
                artifact,
            } = serde_json::from_value(body).map_err(|_| Error::Invalid)?;
            if !valid_id(&name)
                || name.len() > 40
                || !scopes_ok(&scopes)
                || !(matches!(role.as_str(), "reader" | "writer")
                    || (role == "source" && token.is_none() && scopes.len() == 1))
                || artifact.as_ref().is_some_and(|s| {
                    role != "source"
                        || (crate::reports::names(s).is_none()
                            && (s.len() != 64 || !s.bytes().all(|c| c.is_ascii_hexdigit())))
                })
            {
                return Err(Error::Invalid);
            }
            let token = secret()?;
            // Distinct immutable actor IDs even if a display name is reused.
            let actor = format!("web.{}.{}", name, &secret()?[..16]);
            tx.execute(
                "INSERT INTO invitation VALUES(?,?,?,?,?,unixepoch()+86400,'pending')",
                params![actor, name, role, json!(scopes).to_string(), hash(&token)],
            )?;
            if role == "source" {
                tx.execute(
                    "INSERT INTO source_policy VALUES(?,?)",
                    params![actor, artifact.map(|s| s.to_ascii_lowercase())],
                )?;
            }
            json!({"code":token})
        }
        "/revoke" => {
            let actor = body.as_str().ok_or(Error::Invalid)?;
            if tx.execute("UPDATE invitation SET state='revoked',digest=NULL WHERE actor=? AND state!='revoked'",[actor])?!=1{return Err(Error::Denied)}
            tx.execute("DELETE FROM access WHERE actor=?", [actor])?;
            tx.execute(
                "UPDATE member SET role='revoked',generation=generation+1 WHERE actor=?",
                [actor],
            )?;
            json!({"revoked":true})
        }
        _ => return Err(Error::Invalid),
    };
    tx.commit()?;
    if path == "/revoke" {
        crate::changed();
    }
    Ok(result)
}

fn header<'a>(req: &'a Request, name: &'static str) -> Option<&'a str> {
    req.headers()
        .iter()
        .find(|h| h.field.equiv(name))
        .map(|h| h.value.as_str())
}
fn send(req: Request, status: u16, mime: &str, data: &str) {
    let mut response = Response::from_string(data).with_status_code(status);
    for (name, value) in [
        ("Content-Type", mime),
        ("Referrer-Policy", "no-referrer"),
        ("Cache-Control", "no-store"),
        ("X-Content-Type-Options", "nosniff"),
        ("X-Frame-Options", "DENY"),
        (
            "Content-Security-Policy",
            "default-src 'none'; script-src 'self'; style-src 'self'; connect-src 'self'; frame-ancestors 'none'; base-uri 'none'; form-action 'none'",
        ),
    ] {
        response.add_header(Header::from_bytes(name, value).unwrap());
    }
    let _ = req.respond(response);
}
// One-minute per-grant request budget. Only authenticated hashes enter this bounded map.
fn admit(token: &str) -> bool {
    use std::{
        collections::HashMap,
        sync::{LazyLock, Mutex},
        time::Instant,
    };
    type Window = HashMap<String, (Instant, u32)>;
    static WINDOWS: LazyLock<Mutex<Window>> = LazyLock::new(|| Mutex::new(HashMap::new()));
    let mut windows = WINDOWS.lock().unwrap_or_else(|e| e.into_inner());
    let key = hash(token);
    if windows.len() >= 4096 && !windows.contains_key(&key) {
        windows.retain(|_, (time, _)| time.elapsed().as_secs() < 60);
        if windows.len() >= 4096 {
            return false;
        }
    }
    let entry = windows.entry(key).or_insert((Instant::now(), 0));
    if entry.0.elapsed().as_secs() >= 60 {
        *entry = (Instant::now(), 0)
    }
    if entry.1 >= 600 {
        return false;
    }
    entry.1 += 1;
    true
}
fn serve(mut req: Request, db: &str, origin: &str) {
    const JSON: &str = "application/json";
    if header(&req, "Host") != origin.split_once("://").map(|(_, h)| h)
        || header(&req, "Origin").is_some_and(|s| s != origin)
    {
        return send(req, 403, JSON, "{}");
    }
    if req.method() == &Method::Get {
        return match req.url() {
            "/" => send(
                req,
                200,
                "text/html; charset=utf-8",
                include_str!("../portal/index.html"),
            ),
            "/app.js" => send(
                req,
                200,
                "text/javascript",
                include_str!("../portal/app.js"),
            ),
            "/app.css" => send(req, 200, "text/css", include_str!("../portal/app.css")),
            "/mcp" => send(req, 405, JSON, "{}"),
            _ => send(req, 404, JSON, "{}"),
        };
    }
    if req.method() != &Method::Post
        || header(&req, "Content-Type").is_none_or(|s| s.split(';').next() != Some(JSON))
    {
        return send(req, 400, JSON, "{}");
    }
    let Some(token) = header(&req, "Authorization")
        .and_then(|s| s.strip_prefix("Bearer "))
        .filter(|s| s.len() == 64)
        .map(str::to_owned)
    else {
        return send(req, 401, JSON, "{}");
    };
    // Check access before asking the HTTP library for an application body.
    // The transaction in api() still rechecks the grant before applying any effect.
    let store = match Store::open(Path::new(db)) {
        Ok(s) => s,
        Err(_) => return send(req, 503, JSON, "{}"),
    };
    let auth = match req.url() {
        "/mcp" | "/v1/publish" | "/v1/query" | "/v1/subscribe" => {
            "SELECT EXISTS(SELECT 1 FROM access WHERE digest=?)"
        }
        "/offer" | "/join" => {
            "SELECT EXISTS(SELECT 1 FROM invitation WHERE digest=? AND expires>unixepoch() AND state='pending')"
        }
        "/invite" | "/revoke" | "/list" => {
            "SELECT EXISTS(SELECT 1 FROM owner WHERE digest=? AND expires>unixepoch())"
        }
        _ => return send(req, 404, JSON, "{}"),
    };
    if !store
        .0
        .query_row(auth, [hash(&token)], |row| row.get::<_, bool>(0))
        .unwrap_or(false)
    {
        return send(req, 403, JSON, "{}");
    }
    if req.body_length().is_some_and(|n| n > 65536) {
        return send(req, 413, JSON, "{}");
    }
    if matches!(
        req.url(),
        "/v1/publish" | "/mcp" | "/v1/query" | "/v1/subscribe"
    ) && !admit(&token)
    {
        return send(req, 429, JSON, "{}");
    }
    let mut buf = vec![];
    if req.as_reader().take(65537).read_to_end(&mut buf).is_err() || buf.len() > 65536 {
        return send(req, 413, JSON, "{}");
    }
    if buf.is_empty() && matches!(req.url(), "/v1/query" | "/v1/subscribe") {
        buf.extend_from_slice(b"{}");
    }
    let Ok(body) = serde_json::from_slice(&buf) else {
        return send(req, 400, JSON, "{}");
    };
    match api(store, req.url(), Some(&token), body) {
        Ok(Value::Null) => send(req, 202, JSON, ""),
        Ok(v) => send(req, 200, JSON, &v.to_string()),
        Err(Error::Busy) => send(req, 429, JSON, r#"{"error":"busy"}"#),
        Err(e @ (Error::Conflict | Error::IdReuse)) => {
            send(req, 409, JSON, &json!({"error":e.code()}).to_string())
        }
        Err(Error::Storage) => send(req, 503, JSON, "{}"),
        Err(Error::Invalid) => send(req, 400, JSON, "{}"),
        Err(_) => send(req, 403, JSON, "{}"),
    }
}

pub fn run(db: &str, action: &str, origin: &str) -> Result<()> {
    run_bound(db, action, origin, None)
}
pub fn run_bound(db: &str, action: &str, origin: &str, native_port: Option<u16>) -> Result<()> {
    let local_port = origin
        .strip_prefix("http://127.0.0.1:")
        .and_then(|s| s.parse::<u16>().ok())
        .filter(|p| *p >= 1024);
    if local_port.is_none()
        && !origin.strip_prefix("https://").is_some_and(|s| {
            !s.is_empty()
                && s.bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b".-:".contains(&b))
        })
    {
        return Err(Error::Invalid);
    }
    let store = Store::open(Path::new(db))?;
    store.0.execute_batch("CREATE TABLE IF NOT EXISTS owner(id INTEGER PRIMARY KEY,digest TEXT,expires INTEGER);
    CREATE TABLE IF NOT EXISTS invitation(actor TEXT PRIMARY KEY,name TEXT,role TEXT,scopes TEXT,digest TEXT UNIQUE,expires INTEGER,state TEXT);
    CREATE TABLE IF NOT EXISTS source_policy(actor TEXT PRIMARY KEY,digest TEXT);
    CREATE TABLE IF NOT EXISTS access(digest TEXT PRIMARY KEY, actor TEXT,scope TEXT);")?;
    if action == "init" {
        return Ok(());
    }
    if action == "admin" {
        let token = secret()?;
        store.0.execute(
            "INSERT OR REPLACE INTO owner VALUES(1,?,unixepoch()+1800)",
            [hash(&token)],
        )?;
        println!("{origin}/#admin={token}");
        return Ok(());
    }
    if action != "serve" {
        return Err(Error::Invalid);
    }
    drop(store);
    let bind = if let Some(port) = native_port {
        format!("127.0.0.1:{port}")
    } else if std::env::var("COLLAB_CONTAINER").as_deref() == Ok("1") {
        "0.0.0.0:8787".to_string()
    } else {
        format!("127.0.0.1:{}", local_port.unwrap_or(8787))
    };
    let server = Arc::new(Server::http(bind).map_err(|_| Error::Storage)?);
    std::thread::scope(|s| {
        for _ in 0..12 {
            let srv = server.clone();
            s.spawn(move || {
                for req in srv.incoming_requests() {
                    serve(req, db, origin)
                }
            });
        }
    });
    Ok(())
}
