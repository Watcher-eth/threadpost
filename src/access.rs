//! Stable local authorization paths and opaque channel identities.
use super::*;
use sha2::{Digest, Sha256};
pub(super) fn uuid(s: &str) -> bool {
    s.len() == 36
        && s.bytes().enumerate().all(|(i, c)| {
            if matches!(i, 8 | 13 | 18 | 23) {
                c == b'-'
            } else {
                c.is_ascii_hexdigit()
            }
        })
}
pub(super) fn digest(s: String) -> String {
    format!("{:x}", Sha256::digest(s))
}

pub(super) fn consent_path(profile: &Path, project: &Path, key: &str, inline: bool) -> PathBuf {
    profile.join(format!(
        "consent-{}",
        digest(format!("{}/{key}/{inline}", local::folder_id(project)))
    ))
}

#[cfg(target_os = "macos")]
pub(super) fn forget_checkpoints(path: &Path) -> R<()> {
    let marker = path.with_extension("delivery");
    if marker.try_exists()? {
        fs::remove_file(marker)?;
    }
    let cursor = path.with_extension("inbox");
    if cursor.try_exists()? {
        fs::remove_file(cursor)?;
    }
    let prefix = format!("{}.document-", path.file_name().unwrap().to_string_lossy());
    for e in fs::read_dir(path.parent().unwrap())? {
        let e = e?;
        if e.file_name().to_string_lossy().starts_with(&prefix) {
            fs::remove_file(e.path())?;
        }
    }
    Ok(())
}

pub(super) fn thread(origin: &str, grant: &str, app: &str, id: &str) -> String {
    format!(
        "thread.{app}.{}",
        &digest(format!("chat/{origin}/{grant}/{app}/{id}"))[..24]
    )
}

// No worker, timer or model calls. Only an authorized foreground operation can
// request a hint. The inbox cursor is independent of these metadata previews.
#[cfg(target_os = "macos")]
#[derive(Default)]
pub(super) struct Discovery {
    cursor: i64,
    pub head: Option<i64>,
    peers: Option<u64>,
    refreshed: Option<std::time::Instant>,
}
#[cfg(target_os = "macos")]
impl Discovery {
    pub fn snapshot(&self) -> Option<i64> {
        self.refreshed.map(|_| self.cursor)
    }

    pub fn attach(
        &mut self,
        profile: &Path,
        credentials: (&str, &str),
        key: &str,
        op: &str,
        out: &mut Value,
    ) {
        // Reads already returned the requested data. Refresh on real activity only.
        let initial = op == "share_chat";
        if !initial
            && op != "publish"
            && self
                .refreshed
                .is_some_and(|t| t.elapsed() < Duration::from_secs(20))
        {
            return;
        }
        let wait = if initial { 3000 } else { 0 };
        let (origin, grant) = credentials;
        if !client::credentials(profile).is_ok_and(|(o, g)| o == origin && g == grant) {
            return;
        }
        let Ok(roots) = client::roots(profile) else {
            return;
        };
        let Ok(page) = client::post_with_timeout(
            origin,
            grant,
            "v1/subscribe",
            json!({"view":"context","viewer":key,"after":self.cursor,"limit":6,"presence":true,"wait_ms":wait}),
            roots.as_deref(),
            Duration::from_millis(wait + 2000),
        ) else {
            return;
        };
        if page["cursor"].is_i64() {
            self.refreshed = Some(std::time::Instant::now());
        }
        self.merge(&page, out);
    }
    fn merge(&mut self, page: &Value, out: &mut Value) {
        let Some(cursor) = page["cursor"].as_i64().filter(|n| *n >= self.cursor) else {
            return;
        };
        if let Some(peers) = page["peers"].as_u64().filter(|count| *count <= 6)
            && Some(peers) != self.peers
        {
            self.peers = Some(peers);
            out["active_peers"] = json!(peers);
        }
        // An explicitly empty snapshot is different from an unavailable host.
        if self.cursor == 0
            && cursor == 0
            && page["events"] == json!([])
            && page["more"] == false
            && page["updates"] == json!([])
            && out.get("active_peers").is_some()
        {
            out["channel_empty"] = json!(true);
        }
        let fresh = |id: &Value| id.as_i64().filter(|n| *n > self.cursor && *n <= cursor);
        let already = |id: i64| {
            out["events"]
                .as_array()
                .is_some_and(|events| events.iter().any(|e| e["id"] == id))
        };
        let notices: Vec<_> = page["events"]
            .as_array()
            .into_iter()
            .flatten()
            .take(6)
            .filter_map(|e| {
                let id = fresh(&e["id"])?;
                let kind = collab::Kind::deserialize(&e["kind"]).ok()?;
                (!already(id)).then(|| json!({"id":id,"kind":kind}))
            })
            .collect();
        let updates: Vec<_> = page["updates"]
            .as_array()
            .into_iter()
            .flatten()
            .take(6)
            .filter_map(|e| {
                let id = fresh(&e[0])?;
                let kind = collab::Kind::deserialize(&e[1]).ok()?;
                if already(id) {
                    return None;
                }
                if kind == collab::Kind::Artifact
                    && let Some(media @ ("text/plain" | "text/csv" | "text/markdown")) =
                        e[2][0].as_str()
                    && let Some(rev) = e[2][1].as_i64().filter(|n| *n > 0)
                {
                    return Some(json!([id, kind, [media, rev]]));
                }
                Some(json!([id, kind]))
            })
            .collect();
        if !notices.is_empty() {
            out["notices"] = json!(notices)
        }
        if !updates.is_empty() {
            out["updates"] = json!(updates)
        }
        // A truncated page cannot prove that a retried question is fresh.
        self.head = if page["more"] == false {
            Some(cursor)
        } else {
            page["head"].as_i64().filter(|h| *h >= cursor)
        };
        self.cursor = cursor;
    }
}

#[cfg(all(test, target_os = "macos"))]
#[test]
fn hints_are_bounded_and_do_not_repeat_or_echo_peer_text() {
    let mut discovery = Discovery::default();
    let mut snapshot = json!({});
    discovery.merge(&json!({"cursor":0}), &mut snapshot);
    assert_eq!(snapshot, json!({}));
    let empty = json!({"cursor":0,"peers":0,"events":[],"updates":[],"more":false});
    discovery.merge(&empty, &mut snapshot);
    assert_eq!(snapshot, json!({"active_peers":0,"channel_empty":true}));
    let mut repeat = json!({});
    discovery.merge(&empty, &mut repeat);
    assert_eq!(repeat, json!({}));
    let page = json!({"peers":1,"events":[{"kind":"question","id":5,"body":"PRIVATE"}],"updates":[[4,"artifact","PRIVATE"],[6,"PRIVATE"]],"cursor":6});
    let mut hints = Discovery::default();
    let mut out = json!({});
    hints.merge(&page, &mut out);
    assert_eq!(
        out,
        json!({"active_peers":1,"notices":[{"id":5,"kind":"question"}],"updates":[[4,"artifact"]]})
    );
    let mut next = json!({});
    hints.merge(&page, &mut next);
    assert_eq!(next, json!({}));
}
