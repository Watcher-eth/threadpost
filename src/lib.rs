//! Single-host authority. Only the trusted supervisor can open or enroll sessions.
use rusqlite::{Connection, OptionalExtension, TransactionBehavior, params};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    path::Path,
    sync::{Condvar, Mutex},
    time::{Duration, Instant},
};

pub mod mcp;
pub mod providers;

#[derive(Debug, PartialEq, Eq)]
pub enum Error {
    Denied,
    Invalid,
    Conflict,
    IdReuse,
    Storage,
    Busy,
}
impl Error {
    pub fn code(&self) -> &'static str {
        match self {
            Self::Denied => "unavailable",
            Self::Invalid => "invalid",
            Self::Conflict => "conflict",
            Self::IdReuse => "id_reused",
            Self::Busy => "busy",
            Self::Storage => "storage_error",
        }
    }
}
impl From<rusqlite::Error> for Error {
    fn from(_: rusqlite::Error) -> Self {
        Self::Storage
    }
}
type Result<T> = std::result::Result<T, Error>;
pub fn valid_id(s: &str) -> bool {
    (1..=64).contains(&s.len())
        && s.bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"._-".contains(&c))
}

#[derive(Deserialize, Serialize, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Message,
    Question,
    Reply,
    Change,
    Progress,
    Decision,
    Activity,
    Check,
    Artifact,
}
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Publication {
    pub request: String,
    pub kind: Kind,
    pub body: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub file_name: Option<String>,
    #[serde(default)]
    pub refs: Vec<i64>,
    pub key: Option<String>,
    pub expected: Option<i64>,
    pub revision: Option<i64>,
}
#[derive(Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Query {
    // Desktop-only opt-in. Absent for ordinary reads and older clients.
    pub presence: Option<bool>,
    // Optional routing filter, never an identity or authorization credential.
    pub viewer: Option<String>,
    pub after: Option<i64>,
    pub view: Option<String>,
    pub id: Option<i64>,
    pub kind: Option<Kind>,
    pub refers_to: Option<i64>,
    pub key: Option<String>,
    pub limit: Option<u8>,
    pub wait_ms: Option<u64>,
}

fn name(k: Kind) -> &'static str {
    match k {
        Kind::Message => "message",
        Kind::Question => "question",
        Kind::Reply => "reply",
        Kind::Change => "change",
        Kind::Artifact => "artifact",
        Kind::Decision => "decision",
        Kind::Activity => "activity",
        Kind::Progress => "progress",
        Kind::Check => "check",
    }
}

// This counter is a wake hint only. The database is the durable queue.
// Capture it before reading to close the commit-between-query-and-wait race.
static CHANGES: (Mutex<u64>, Condvar) = (Mutex::new(0), Condvar::new());
fn changed() {
    let mut epoch = CHANGES.0.lock().unwrap_or_else(|e| e.into_inner());
    *epoch = epoch.wrapping_add(1);
    CHANGES.1.notify_all();
}

pub struct Store(Connection);
pub struct Session {
    db: Connection,
    scope: String,
    actor: String,
    generation: i64,
    role: String,
}
impl Store {
    pub fn open(path: &Path) -> Result<Self> {
        let db = Connection::open(path)?;
        db.busy_timeout(Duration::from_secs(3))?;
        db.execute_batch("PRAGMA journal_mode=WAL; PRAGMA synchronous=FULL;")?;
        // Bound each authority to 512 MiB of database pages on stock SQLite.
        db.execute_batch("PRAGMA max_page_count=131072;")?;
        match db.pragma_query_value(None, "user_version", |r| r.get::<_, i64>(0))? {
            2 => return Ok(Self(db)),
            0 | 1 => {}
            _ => return Err(Error::Storage),
        }
        db.execute_batch(
            "PRAGMA journal_mode=WAL; BEGIN IMMEDIATE;
 CREATE TABLE IF NOT EXISTS member(
 scope TEXT,actor TEXT,role TEXT NOT NULL,generation INTEGER NOT NULL,
 PRIMARY KEY(scope,actor)) WITHOUT ROWID;
 CREATE TABLE IF NOT EXISTS event(
 scope TEXT,seq INTEGER,actor TEXT NOT NULL,request TEXT NOT NULL,kind TEXT NOT NULL,
 item TEXT,version INTEGER,content TEXT NOT NULL,digest TEXT NOT NULL,
 PRIMARY KEY(scope,seq), UNIQUE(scope,actor,request)) WITHOUT ROWID;
 CREATE INDEX IF NOT EXISTS by_key ON event(scope,item,version);
 CREATE INDEX IF NOT EXISTS by_kind ON event(scope,kind,seq);
 CREATE INDEX IF NOT EXISTS by_item ON event(scope,item,seq);
 CREATE TABLE IF NOT EXISTS event_ref(scope TEXT,target INTEGER,seq INTEGER,
 PRIMARY KEY(scope,target,seq)) WITHOUT ROWID;
 INSERT OR IGNORE INTO event_ref SELECT e.scope,j.value,e.seq FROM event e,json_each(e.content,'$.refs') j;
 CREATE TRIGGER IF NOT EXISTS index_refs AFTER INSERT ON event BEGIN
 INSERT OR IGNORE INTO event_ref SELECT new.scope,j.value,new.seq FROM json_each(new.content,'$.refs') j;
 END;
 CREATE TABLE IF NOT EXISTS blob(scope TEXT,digest TEXT,data TEXT NOT NULL,PRIMARY KEY(scope,digest)) WITHOUT ROWID;
 CREATE TABLE IF NOT EXISTS presence(scope TEXT,actor TEXT,generation INTEGER,item TEXT,session TEXT,started INTEGER,expires INTEGER,
 PRIMARY KEY(scope,actor,item,session)) WITHOUT ROWID;
 CREATE INDEX IF NOT EXISTS by_expiry ON presence(expires);
 PRAGMA user_version=2;
 COMMIT;",
        )?;
        Ok(Self(db))
    }
    pub fn grant(&self, scope: &str, actor: &str, role: &str) -> Result<()> {
        if !valid_id(scope) || !valid_id(actor) || !matches!(role, "reader" | "writer" | "revoked")
        {
            return Err(Error::Invalid);
        }
        self.0.execute(
            "INSERT INTO member VALUES (?,?,?,1)
 ON CONFLICT(scope,actor) DO UPDATE SET role=excluded.role,generation=generation+1",
            params![scope, actor, role],
        )?;
        changed();
        Ok(())
    }
    pub fn bind(self, scope: &str, actor: &str) -> Result<Session> {
        let (generation, role) = self
            .0
            .query_row(
                "SELECT generation,role FROM member WHERE scope=? AND actor=? AND role IN ('reader','writer')",
                [scope, actor],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?
            .ok_or(Error::Denied)?;
        Ok(Session {
            db: self.0,
            scope: scope.into(),
            actor: actor.into(),
            generation,
            role,
        })
    }
}
fn authorize(db: &Connection, s: &str, a: &str, g: i64) -> Result<()> {
    let ok:bool=db.query_row("SELECT EXISTS(SELECT 1 FROM member WHERE scope=? AND actor=? AND generation=? AND role IN ('reader','writer'))",params![s,a,g],|r|r.get(0))?;
    if ok { Ok(()) } else { Err(Error::Denied) }
}

pub fn output_text(text: &str) -> bool {
    !text.is_empty()
        && text.len() <= 49152
        && !text.contains('\0')
        && serde_json::to_string(text).is_ok_and(|s| s.len() <= 56000)
}
pub fn output_name(name: &str) -> bool {
    let Some((stem, ext)) = name.rsplit_once('.') else {
        return false;
    };
    valid_id(name)
        && !stem.is_empty()
        && !matches!(
            stem.to_ascii_lowercase().as_str(),
            "env" | "environment" | "id_rsa" | "id_ed25519"
        )
        && !stem.contains('.')
        && matches!(ext, "txt" | "md" | "csv")
        && ![
            "secret",
            "password",
            "credential",
            "token",
            "private",
            "keychain",
            "passwd",
        ]
        .iter()
        .any(|w| stem.to_ascii_lowercase().contains(w))
}

impl Session {
    pub fn publish(&mut self, mut p: Publication) -> Result<Value> {
        // Older check records remain readable. Retired grants cannot publish or read.
        if self.role != "writer" || p.kind == Kind::Check {
            return Err(Error::Denied);
        }
        let thread = p.key.as_deref().is_some_and(|s| s.starts_with("thread."));
        let file = if let Some(filename) = &p.file_name {
            if p.kind != Kind::Artifact
                || !thread
                || !output_name(filename)
                || !output_text(&p.body)
            {
                return Err(Error::Invalid);
            }
            Some(std::mem::replace(&mut p.body, filename.clone()))
        } else {
            None
        };
        if !valid_id(&p.request)
            || !(1..=8192).contains(&p.body.len())
            || p.refs.len() > 16
            || p.refs.iter().any(|id| *id < 1)
            || p.key.as_deref().is_some_and(|s| !valid_id(s))
            || (!thread && p.key.is_some() != p.expected.is_some())
            || p.expected.is_some_and(|v| !(0..i64::MAX).contains(&v))
            || p.revision.is_some_and(|r| r < 1)
            || (p.kind == Kind::Activity
                && (!thread
                    || !matches!(
                        p.body.as_str(),
                        "started" | "ended" | "failed" | "received" | "heartbeat"
                    )))
            || (p.kind == Kind::Reply && p.refs.is_empty())
        {
            return Err(Error::Invalid);
        }
        let tx = self
            .db
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        authorize(&tx, &self.scope, &self.actor, self.generation)?;
        // A renewal only touches an existing lease. It cannot reopen an ended run.
        if p.kind == Kind::Activity && p.body == "heartbeat" {
            let session = p.request.strip_suffix(".heartbeat").ok_or(Error::Invalid)?;
            if tx.execute("UPDATE presence SET expires=unixepoch()+60 WHERE scope=? AND actor=? AND generation=? AND item=? AND session=?",
                params![self.scope,self.actor,self.generation,p.key,session])?!=1 {return Err(Error::Denied)}
            tx.commit()?;
            return Ok(json!({"state":"renewed"}));
        }
        let digest = format!(
            "{:x}",
            Sha256::digest(file.as_deref().unwrap_or(&p.body).as_bytes())
        );
        let content = serde_json::to_string(&p).map_err(|_| Error::Invalid)?;
        let receipt = |seq: i64, version: Option<i64>| json!({"state":"committed","id":seq,"version":version});
        let prior: Option<(i64, Option<i64>, String,String)> = tx
            .query_row(
                "SELECT seq,version,content,digest FROM event WHERE scope=? AND actor=? AND request=?",
                params![self.scope, self.actor, p.request],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?,r.get(3)?)),
            )
            .optional()?;
        if let Some((id, v, b, d)) = prior {
            return if b == content && d == digest {
                Ok(receipt(id, v))
            } else {
                Err(Error::IdReuse)
            };
        }
        for id in &p.refs {
            if !tx.query_row(
                "SELECT EXISTS(SELECT 1 FROM event WHERE scope=? AND seq=?)",
                params![self.scope, id],
                |r| r.get::<_, bool>(0),
            )? {
                return Err(Error::Denied);
            }
        }
        let version = if let Some(k) = &p.key {
            if thread
                && tx.query_row(
                    "SELECT EXISTS(SELECT 1 FROM event WHERE scope=? AND item=? AND actor<>?)",
                    params![self.scope, k, self.actor],
                    |r| r.get::<_, bool>(0),
                )?
            {
                return Err(Error::Denied);
            }
            let head: i64 = tx.query_row(
                "SELECT coalesce(max(version),0) FROM event WHERE scope=? AND item=?",
                params![self.scope, k],
                |r| r.get(0),
            )?;
            if p.expected.is_some_and(|expected| head != expected) {
                return Err(Error::Conflict);
            }
            Some(head + 1)
        } else {
            None
        };
        let id: i64 = tx.query_row(
            "SELECT coalesce(max(seq),0)+1 FROM event WHERE scope=?",
            [&self.scope],
            |r| r.get(0),
        )?;
        if let Some(text) = file {
            tx.execute(
                "INSERT OR IGNORE INTO blob VALUES(?,?,?)",
                params![self.scope, digest, text],
            )?;
        }
        if p.kind == Kind::Activity
            && let Some((session, status)) = p.request.rsplit_once('.')
            && status == p.body
        {
            match status {
                "started" => {
                    tx.execute("DELETE FROM presence WHERE expires<unixepoch()-3600", [])?;
                    tx.execute(
                        "INSERT INTO presence VALUES(?,?,?,?,?,?,unixepoch()+60)",
                        params![self.scope, self.actor, self.generation, p.key, session, id],
                    )?;
                }
                "ended" | "failed" => {
                    tx.execute(
                        "DELETE FROM presence WHERE scope=? AND actor=? AND item=? AND session=?",
                        params![self.scope, self.actor, p.key, session],
                    )?;
                }
                _ => {}
            }
        }
        tx.execute(
            "INSERT INTO event VALUES (?,?,?,?,?,?,?,?,?)",
            params![
                self.scope,
                id,
                self.actor,
                p.request,
                name(p.kind),
                p.key,
                version,
                content,
                digest
            ],
        )?;
        tx.commit()?;
        changed();
        Ok(receipt(id, version))
    }
    fn presence(&mut self, key: &str, available: bool) -> Result<()> {
        if self.role != "writer" {
            return Ok(());
        }
        let tx = self
            .db
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        authorize(&tx, &self.scope, &self.actor, self.generation)?;
        // Reserved session cannot collide with valid launcher request IDs.
        tx.execute(
            "DELETE FROM presence WHERE session='@' AND expires<=unixepoch()",
            [],
        )?;
        let change = if available {
            tx.execute("INSERT INTO presence VALUES(?,?,?,?,'@',0,unixepoch()+60)
                ON CONFLICT(scope,actor,item,session) DO UPDATE SET generation=excluded.generation, expires=excluded.expires
                WHERE generation<>excluded.generation OR expires<=unixepoch()+40",
                params![self.scope,self.actor,self.generation,key])?
        } else {
            tx.execute("DELETE FROM presence WHERE scope=? AND actor=? AND generation=? AND item=? AND session='@'",params![self.scope,self.actor,self.generation,key])?
        };
        tx.commit()?;
        if change > 0 {
            changed()
        }
        Ok(())
    }
    fn page(&mut self, q: &Query, after: i64, follow: bool) -> Result<Value> {
        let tx = self.db.transaction()?;
        authorize(&tx, &self.scope, &self.actor, self.generation)?;
        let compact = matches!(q.view.as_deref(), Some("index" | "notices" | "context"));
        let fields = if follow && q.view.as_deref() == Some("context") {
            "kind,item,json_extract(content,'$.file_name'),json_extract(content,'$.revision')"
        } else if compact {
            "kind,item"
        } else {
            "content,digest"
        };
        let mut sql =
            format!("SELECT seq,actor,version,{fields} FROM event WHERE scope=?1 AND seq>?2");
        // Only constant predicates enter SQL. All query values are bound.
        let mut values: Vec<rusqlite::types::Value> = vec![self.scope.clone().into(), after.into()];
        if let Some(id) = q.id {
            sql.push_str(" AND seq=?");
            values.push(id.into());
        }
        if let Some(k) = q.kind {
            sql.push_str(" AND kind=?");
            values.push(name(k).to_string().into());
        }
        if let Some(k) = &q.key {
            sql.push_str(" AND item=?");
            values.push(k.clone().into());
        }
        if let Some(id) = q.refers_to {
            sql.push_str(
                " AND seq IN (SELECT seq FROM event_ref WHERE scope=?1 AND target=? AND seq>?2)",
            );
            values.push(id.into());
        }
        // References address a writer without a second routing or membership table.
        let threads = "event.item GLOB 'thread.*' AND NOT EXISTS
            (SELECT 1 FROM event newer WHERE newer.scope=event.scope AND newer.item=event.item
             AND newer.actor=event.actor AND newer.seq>event.seq)";
        match q.view.as_deref() {
            Some("threads") => sql.push_str(&format!(" AND ({threads})")),
            Some("inbox" | "notices" | "context") => {
                // A question addresses the referenced authors. A response can
                // carry the requested artifact directly. Receipts never ping.
                let updates = follow && q.view.as_deref() == Some("context");
                sql.push_str(
                    " AND (event.actor<>? OR (? IS NOT NULL AND event.item GLOB 'thread.*' AND event.item<>?)) AND event.kind<>'activity' AND (
                    ");
                if updates {
                    sql.push_str(" (event.kind IN ('progress','decision','artifact','change') AND NOT (event.kind='progress' AND event.request GLOB 'revision-*' AND EXISTS (
                        SELECT 1 FROM event doc WHERE doc.scope=event.scope AND doc.actor=event.actor
                        AND doc.item=event.item AND doc.kind='artifact' AND doc.seq<event.seq
                        AND event.request='revision-'||substr(doc.request,1,32)
                        AND json_extract(doc.content,'$.revision') IS NOT NULL))) OR ");
                }
                sql.push_str("(event.kind='question' AND json_array_length(event.content,'$.refs')=0) OR EXISTS
                    (SELECT 1 FROM json_each(event.content,'$.refs') r JOIN event origin
                     ON origin.scope=event.scope AND origin.seq=r.value WHERE origin.actor=? AND (? IS NULL OR origin.item=?)
                     AND (event.kind='question' OR origin.kind='question'
                          OR event.kind='reply')))",
                );
                let viewer = rusqlite::types::Value::from(q.viewer.clone());
                values.extend([
                    self.actor.clone().into(),
                    viewer.clone(),
                    viewer.clone(),
                    self.actor.clone().into(),
                    viewer.clone(),
                    viewer,
                ]);
            }
            None | Some("index") => {}
            _ => return Err(Error::Invalid),
        }
        sql.push_str(" ORDER BY seq LIMIT 33");
        let mut stmt = tx.prepare(&sql)?;
        let mut rows = stmt.query(rusqlite::params_from_iter(values))?;
        let mut page = Vec::new();
        let mut cursor = after;
        let mut size = 0;
        let mut more = false;
        while let Some(row) = rows.next()? {
            if page.len() >= q.limit.unwrap_or(16) as usize {
                more = true;
                break;
            }
            let id: i64 = row.get(0)?;
            let author: String = row.get(1)?;
            let version: Option<i64> = row.get(2)?;
            let item = if compact {
                let kind: String = row.get(3)?;
                if matches!(q.view.as_deref(), Some("notices" | "context")) {
                    let mut hint = json!({"id":id,"kind":kind});
                    if follow
                        && q.view.as_deref() == Some("context")
                        && kind == "artifact"
                        && let Some(file) = row.get::<_, Option<String>>(5)?
                        && let Some(rev) = row.get::<_, Option<i64>>(6)?
                    {
                        hint["revision"] = json!([media_type(&file), rev]);
                    }
                    hint
                } else {
                    json!({"id":id,"kind":kind,"author":author,"key":row.get::<_,Option<String>>(4)?,"version":version})
                }
            } else {
                let p: Publication =
                    serde_json::from_str(&row.get::<_, String>(3)?).map_err(|_| Error::Storage)?;
                if q.view.as_deref() == Some("threads") {
                    let state = if p.kind == Kind::Activity {
                        p.body.as_str()
                    } else {
                        name(p.kind)
                    };
                    let online:bool=tx.query_row("SELECT EXISTS(SELECT 1 FROM presence p JOIN member m USING(scope,actor,generation) WHERE p.scope=? AND p.item=? AND p.actor=? AND p.expires>unixepoch() AND m.role='writer')",params![self.scope,p.key,author],|r|r.get(0))?;
                    json!({"id":id,"author":author,"key":p.key,"version":version,"state":state,"online":online})
                } else if let Some(file) = p.file_name {
                    let digest: String = row.get(4)?;
                    let (size,text):(i64,Option<String>)=tx.query_row("SELECT length(CAST(data AS BLOB)), CASE WHEN ? THEN data END FROM blob WHERE scope=? AND digest=?",params![q.id.is_some(),self.scope,digest],|r|Ok((r.get(0)?,r.get(1)?)))?;
                    let media = media_type(&file);
                    let mut item = json!({"id":id,"author":author,"key":p.key,"version":version,"kind":"artifact","media_type":media,"file_name":file,"size":size,"sha256":digest,"refs":p.refs});
                    if let Some(version) = p.revision {
                        item["revision"] = json!(version);
                    }
                    if let Some(text) = text {
                        item["body"] = json!(text);
                    }
                    item
                } else {
                    json!({"id":id,"author":author,"kind":p.kind,"body":p.body,"refs":p.refs,"key":p.key,"version":version,"revision":p.revision,"sha256":row.get::<_,String>(4)?})
                }
            };
            let n = item.to_string().len() + 1;
            if size + n > 65000 {
                more = true;
                break;
            }
            size += n;
            page.push(item);
            cursor = id;
        }
        let mut result = json!({"events":page,"cursor":cursor,"more":more});
        if !more || q.view.as_deref() == Some("context") {
            // A partial discovery page still needs the commit boundary for
            // distinguishing fresh questions from retries. Never skip unread IDs.
            let head: i64 = tx.query_row(
                "SELECT coalesce(max(seq),0) FROM event WHERE scope=?",
                [&self.scope],
                |r| r.get(0),
            )?;
            if more {
                result["head"] = json!(head);
            } else {
                result["cursor"] = json!(cursor.max(head));
            }
        }
        if q.view.as_deref() == Some("context") {
            let mut active=tx.prepare("SELECT max(started) FROM presence JOIN member USING(scope,actor,generation)
                WHERE scope=? AND (actor<>? OR (? IS NOT NULL AND item<>?)) AND role='writer' AND expires>unixepoch()
                GROUP BY actor,item ORDER BY 1 DESC LIMIT 6")?;
            let peers = active
                .query_map(params![self.scope, self.actor, q.viewer, q.viewer], |r| {
                    r.get::<_, i64>(0)
                })?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            result["peers"] = json!(peers.len());
            result["active"] = json!(peers.into_iter().filter(|n| *n > 0).collect::<Vec<_>>());
            if follow {
                let mut updates = vec![];
                result["events"].as_array_mut().unwrap().retain(|e| {
                    if matches!(
                        e["kind"].as_str(),
                        Some("artifact" | "progress" | "decision" | "change")
                    ) {
                        let mut update = json!([e["id"], e["kind"]]);
                        if let Some(rev) = e.get("revision") {
                            update.as_array_mut().unwrap().push(rev.clone());
                        }
                        updates.push(update);
                        false
                    } else {
                        true
                    }
                });
                result["updates"] = json!(updates);
            } else {
                let mut updates=tx.prepare("SELECT seq,kind FROM event WHERE scope=? AND seq>? AND (actor<>? OR (? IS NOT NULL AND item GLOB 'thread.*' AND item<>?)) AND kind IN ('progress','decision','artifact','change') ORDER BY seq DESC LIMIT 6")?;
                result["updates"] = json!(
                    updates
                        .query_map(
                            params![self.scope, after, self.actor, q.viewer, q.viewer],
                            |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?))
                        )?
                        .collect::<rusqlite::Result<Vec<_>>>()?
                );
            }
        }
        Ok(result)
    }
    pub fn read(&mut self, q: Query, follow: bool) -> Result<Value> {
        let wait = q.wait_ms.unwrap_or(if follow { 1000 } else { 0 });
        if (!follow && q.wait_ms.is_some())
            || wait > 30000
            || q.after.unwrap_or(0) < 0
            || q.id.is_some_and(|v| v < 1)
            || q.refers_to.is_some_and(|v| v < 1)
            || q.viewer
                .as_deref()
                .is_some_and(|s| !valid_id(s) || !s.starts_with("thread."))
            || q.key.as_deref().is_some_and(|s| !valid_id(s))
            || !(1..=32).contains(&q.limit.unwrap_or(16))
        {
            return Err(Error::Invalid);
        }
        if let Some(on) = q.presence {
            if q.view.as_deref() != Some("context") {
                return Err(Error::Invalid);
            }
            self.presence(q.viewer.as_deref().ok_or(Error::Invalid)?, on)?;
            if !on {
                return Ok(json!({}));
            }
        }
        let deadline = Instant::now() + Duration::from_millis(wait);
        let mut after = q.after.unwrap_or(0);
        let mut baseline = if q.presence == Some(true) {
            Some(0)
        } else {
            None
        };
        loop {
            let epoch = *CHANGES.0.lock().map_err(|_| Error::Storage)?;
            let page = self.page(&q, after, follow)?;
            let changed_peers = page["peers"]
                .as_u64()
                .is_some_and(|count| *baseline.get_or_insert(count) != count);
            if page["events"][0].is_object()
                || page["updates"][0].is_array()
                || changed_peers
                || page["more"] == true
                || Instant::now() >= deadline
            {
                return Ok(page);
            }
            after = page["cursor"].as_i64().ok_or(Error::Storage)?;
            let lock = CHANGES.0.lock().map_err(|_| Error::Storage)?;
            // Maintenance commands may commit from a different process.
            let timeout =
                Duration::from_secs(1).min(deadline.saturating_duration_since(Instant::now()));
            drop(
                CHANGES
                    .1
                    .wait_timeout_while(lock, timeout, |v| *v == epoch)
                    .map_err(|_| Error::Storage)?,
            );
        }
    }
    pub fn call(&mut self, tool: &str, args: Value) -> Result<Value> {
        match tool {
            "publish" => self.publish(serde_json::from_value(args).map_err(|_| Error::Invalid)?),
            "query" | "subscribe" => self.read(
                serde_json::from_value(args).map_err(|_| Error::Invalid)?,
                tool == "subscribe",
            ),
            _ => Err(Error::Invalid),
        }
    }
}

#[cfg(feature = "portal")]
pub mod portal;

fn media_type(file: &str) -> &'static str {
    match file.rsplit('.').next() {
        Some("md") => "text/markdown",
        Some("csv") => "text/csv",
        _ => "text/plain",
    }
}
