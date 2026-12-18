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
#[cfg(feature = "portal")]
pub mod reports;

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
    Check,
    Artifact,
}
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Publication {
    pub request: String,
    pub kind: Kind,
    pub body: String,
    #[serde(default)]
    pub refs: Vec<i64>,
    pub key: Option<String>,
    pub expected: Option<i64>,
    pub revision: Option<i64>,
}
#[derive(Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Query {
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
            1 => return Ok(Self(db)),
            0 => {}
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
 PRAGMA user_version=1;
 COMMIT;",
        )?;
        Ok(Self(db))
    }
    pub fn grant(&self, scope: &str, actor: &str, role: &str) -> Result<()> {
        if !valid_id(scope)
            || !valid_id(actor)
            || !matches!(role, "reader" | "writer" | "source" | "revoked")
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
                "SELECT generation,role FROM member WHERE scope=? AND actor=? AND role!='revoked'",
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
    let ok:bool=db.query_row("SELECT EXISTS(SELECT 1 FROM member WHERE scope=? AND actor=? AND generation=? AND role!='revoked')",params![s,a,g],|r|r.get(0))?;
    if ok { Ok(()) } else { Err(Error::Denied) }
}

impl Session {
    pub fn publish(&mut self, p: Publication) -> Result<Value> {
        let evidence = matches!(p.kind, Kind::Check | Kind::Artifact | Kind::Progress);
        if !matches!(
            (self.role.as_str(), evidence),
            ("writer", false) | ("source", true)
        ) {
            return Err(Error::Denied);
        }
        if !valid_id(&p.request)
            || !(1..=8192).contains(&p.body.len())
            || p.refs.len() > 16
            || p.refs.iter().any(|id| *id < 1)
            || p.key.as_deref().is_some_and(|s| !valid_id(s))
            || p.key.is_some() != p.expected.is_some()
            || p.expected.is_some_and(|v| !(0..i64::MAX).contains(&v))
            || p.revision.is_some_and(|r| r < 1)
            || (evidence && p.revision.is_none())
            || (p.kind == Kind::Progress && p.body != "started")
            || (p.kind == Kind::Check && !matches!(p.body.as_str(), "pass" | "fail"))
            || (p.kind == Kind::Reply && p.refs.is_empty())
        {
            return Err(Error::Invalid);
        }
        let tx = self
            .db
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        authorize(&tx, &self.scope, &self.actor, self.generation)?;
        let content = serde_json::to_string(&p).map_err(|_| Error::Invalid)?;
        let receipt = |seq: i64, version: Option<i64>| json!({"state":"committed","id":seq,"version":version});
        let prior: Option<(i64, Option<i64>, String)> = tx
            .query_row(
                "SELECT seq,version,content FROM event WHERE scope=? AND actor=? AND request=?",
                params![self.scope, self.actor, p.request],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .optional()?;
        if let Some((id, v, b)) = prior {
            return if b == content {
                Ok(receipt(id, v))
            } else {
                Err(Error::IdReuse)
            };
        }
        if self.role=="source" && matches!(p.kind, Kind::Check|Kind::Artifact)
            && let Some(parent)=p.refs.first()
            && tx.query_row("SELECT EXISTS(SELECT 1 FROM event_ref r JOIN event e ON e.scope=r.scope AND e.seq=r.seq WHERE r.scope=? AND r.target=? AND e.actor=? AND e.kind=?)",params![self.scope,parent,self.actor,name(p.kind)],|r|r.get::<_,bool>(0))? {
                return Err(Error::Conflict)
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
        let version = if let (Some(k), Some(expected)) = (&p.key, p.expected) {
            if k.starts_with("thread.")
                && (p.kind != Kind::Change
                    || tx.query_row(
                        "SELECT EXISTS(SELECT 1 FROM event WHERE scope=? AND item=? AND actor<>?)",
                        params![self.scope, k, self.actor],
                        |r| r.get::<_, bool>(0),
                    )?)
            {
                return Err(Error::Denied);
            }
            let head: i64 = tx.query_row(
                "SELECT coalesce(max(version),0) FROM event WHERE scope=? AND item=?",
                params![self.scope, k],
                |r| r.get(0),
            )?;
            if head != expected {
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
        let digest = format!("{:x}", Sha256::digest(p.body.as_bytes()));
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
    fn page(&mut self, q: &Query, after: i64) -> Result<(Vec<Value>, i64, bool)> {
        let tx = self.db.transaction()?;
        authorize(&tx, &self.scope, &self.actor, self.generation)?;
        let mut sql = String::from(
            "SELECT seq,actor,content,version,digest FROM event WHERE scope=?1 AND seq>?2",
        );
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
        let threads = "event.kind='change' AND event.item GLOB 'thread.*' AND NOT EXISTS
            (SELECT 1 FROM event newer WHERE newer.scope=event.scope AND newer.item=event.item
             AND newer.actor=event.actor AND newer.kind='change' AND newer.seq>event.seq)";
        let inbox = "event.kind IN ('question','reply') AND event.actor<>? AND EXISTS
            (SELECT 1 FROM json_each(event.content,'$.refs') r JOIN event origin
             ON origin.scope=event.scope AND origin.seq=r.value WHERE origin.actor=?
             AND ((event.kind='question' AND origin.kind='change' AND origin.item GLOB 'thread.*')
               OR (event.kind='reply' AND origin.kind='question')))";
        match q.view.as_deref() {
            Some("threads") => sql.push_str(&format!(" AND ({threads})")),
            Some(view @ ("inbox" | "notices")) => {
                if view == "notices" {
                    sql.push_str(&format!(
                        " AND (({threads} AND event.actor<>?) OR ({inbox}))"
                    ));
                    values.push(self.actor.clone().into());
                } else {
                    sql.push_str(&format!(" AND ({inbox})"));
                }
                values.extend([self.actor.clone().into(), self.actor.clone().into()]);
            }
            None => {}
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
            let p: Publication =
                serde_json::from_str(&row.get::<_, String>(2)?).map_err(|_| Error::Storage)?;
            let item = if q.view.as_deref() == Some("notices") {
                json!({"id":id,"kind":p.kind})
            } else if q.view.as_deref() == Some("threads") {
                let body = serde_json::from_str::<Value>(&p.body).unwrap_or_default();
                let state = body["state"]
                    .as_str()
                    .filter(|s| {
                        matches!(*s, "started" | "draft" | "unavailable" | "ended" | "failed")
                    })
                    .unwrap_or("unknown");
                json!({"id":id,"author":row.get::<_,String>(1)?,"key":p.key,"version":row.get::<_,Option<i64>>(3)?,"state":state})
            } else {
                json!({"id":id,"author":row.get::<_,String>(1)?,"kind":p.kind,"body":p.body,"refs":p.refs,"key":p.key,"version":row.get::<_,Option<i64>>(3)?,"revision":p.revision,"sha256":row.get::<_,String>(4)?})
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
        if !more {
            // Advance past nonmatching events in the same read snapshot only.
            let head: i64 = tx.query_row(
                "SELECT coalesce(max(seq),0) FROM event WHERE scope=?",
                [&self.scope],
                |r| r.get(0),
            )?;
            cursor = cursor.max(head);
        }
        Ok((page, cursor, more))
    }
    pub fn read(&mut self, q: Query, follow: bool) -> Result<Value> {
        if self.role == "source" {
            return Err(Error::Denied);
        }
        let wait = q.wait_ms.unwrap_or(if follow { 1000 } else { 0 });
        if (!follow && q.wait_ms.is_some())
            || wait > 30000
            || q.after.unwrap_or(0) < 0
            || q.id.is_some_and(|v| v < 1)
            || q.refers_to.is_some_and(|v| v < 1)
            || q.key.as_deref().is_some_and(|s| !valid_id(s))
            || !(1..=32).contains(&q.limit.unwrap_or(16))
        {
            return Err(Error::Invalid);
        }
        let deadline = Instant::now() + Duration::from_millis(wait);
        let mut after = q.after.unwrap_or(0);
        loop {
            let epoch = *CHANGES.0.lock().map_err(|_| Error::Storage)?;
            let (events, cursor, more) = self.page(&q, after)?;
            if !events.is_empty() || more || Instant::now() >= deadline {
                return Ok(json!({"events":events,"cursor":cursor,"more":more}));
            }
            after = cursor;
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
