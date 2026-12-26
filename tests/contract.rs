use collab::{Error, Session, Store};
use serde_json::{Value, json};
use std::{
    path::PathBuf,
    sync::{Arc, Barrier},
    thread,
};
struct Lab(PathBuf);
impl Lab {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("collab-{}-{name}", std::process::id()));
        std::fs::create_dir(&dir).unwrap();
        Self(dir)
    }
    fn db(&self) -> Store {
        Store::open(&self.0.join("db")).unwrap()
    }
    fn add(&self, actor: &str, role: &str) -> Session {
        self.db().grant("team", actor, role).unwrap();
        self.db().bind("team", actor).unwrap()
    }
}
impl Drop for Lab {
    fn drop(&mut self) {
        std::fs::remove_dir_all(&self.0).unwrap();
    }
}
fn change(req: u64, v: u64, key: &str) -> Value {
    json!({"kind":"change","body":"synthetic","request":req.to_string(),"key":key,"expected":v})
}

#[test]
fn two_writers_one_head() {
    let lab = Lab::new("race");
    let barrier = Arc::new(Barrier::new(2));
    let threads: Vec<_> = ["a", "b"]
        .map(|actor| {
            let mut s = lab.add(actor, "writer");
            let b = barrier.clone();
            thread::spawn(move || {
                b.wait();
                s.call("publish", change(1, 0, "contract"))
            })
        })
        .into();
    let r: Vec<_> = threads.into_iter().map(|t| t.join().unwrap()).collect();
    assert_eq!(r.iter().filter(|v| v.is_ok()).count(), 1);
    assert_eq!(r.iter().filter(|v| **v == Err(Error::Conflict)).count(), 1);
}

#[test]
fn revocation_and_issuer_boundary() {
    let lab = Lab::new("grants");
    let mut s = lab.add("one", "writer");
    let mut r = lab.add("guest", "reader");
    assert_eq!(r.call("publish", change(1, 0, "a")), Err(Error::Denied));
    assert_eq!(
        s.call(
            "publish",
            json!({"kind":"check","body":"pass","revision":1,"request":"fake"})
        ),
        Err(Error::Denied)
    );
    assert_eq!(
        s.call("query", json!({"scope":"other"})),
        Err(Error::Invalid)
    );
    assert_eq!(
        s.call(
            "publish",
            json!({"kind":"message","request":"x","body":"x","author":"other"})
        ),
        Err(Error::Invalid)
    );
    assert_eq!(
        lab.db().grant("team", "obsolete", "source"),
        Err(Error::Invalid)
    );
    lab.db().grant("external", "guest", "reader").unwrap();
    let mut outside = lab.db().bind("external", "guest").unwrap();
    assert_eq!(
        outside.call("query", json!({})).unwrap()["events"],
        json!([])
    );
    lab.db().grant("team", "guest", "revoked").unwrap();
    assert_eq!(
        r.call("subscribe", json!({"wait_ms":0})),
        Err(Error::Denied)
    );
    let _new = lab.add("guest", "reader");
    assert_eq!(r.call("query", json!({})), Err(Error::Denied));
}

#[test]
fn resume_and_replay() {
    let lab = Lab::new("retry");
    let mut a = lab.add("a", "writer");
    let mut b = lab.add("b", "writer");
    let p = change(1, 0, "one");
    let first = a.call("publish", p.clone()).unwrap();
    drop(a);
    let mut a = lab.db().bind("team", "a").unwrap();
    assert_eq!(a.call("publish", p).unwrap(), first);
    assert_eq!(a.call("publish", change(1, 0, "two")), Err(Error::IdReuse));
    let t = thread::spawn(move || {
        b.call("subscribe", json!({"after":1,"refers_to":1,"wait_ms":1500}))
            .unwrap()
    });
    a.call(
        "publish",
        json!({"kind":"message","body":"unrelated","request":"2"}),
    )
    .unwrap();
    a.call(
        "publish",
        json!({"kind":"reply","body":"ok","request":"3","refs":[1]}),
    )
    .unwrap();
    let page = t.join().unwrap();
    assert_eq!(page["cursor"], 3);
    assert_eq!(page["events"][0]["id"], 3);
    assert_eq!(
        a.call("query", json!({"after":3})).unwrap()["events"],
        json!([])
    );
}
#[test]
fn bounded_replay() {
    let lab = Lab::new("pages");
    let mut s = lab.add("a", "writer");
    for i in 0..134 {
        s.call(
            "publish",
            json!({"kind":"message","request":i.to_string(),"body":"z".repeat(8192)}),
        )
        .unwrap();
    }
    let mut after = 0;
    loop {
        let p = s.call("query", json!({"after":after,"limit":32})).unwrap();
        assert!(p.to_string().len() < 65536);
        let cursor = p["cursor"].as_i64().unwrap();
        assert!(cursor > after);
        after = cursor;
        if !p["more"].as_bool().unwrap() {
            break;
        }
    }
    assert_eq!(after, 134);
    let p = s.call("query", json!({"kind":"reply"})).unwrap();
    assert_eq!(p["cursor"], 134);
    assert_eq!(p["more"], false);
    assert_eq!(
        s.call("query", json!({"id":134})).unwrap()["events"][0]["id"],
        134
    );
    for id in 135..=137 {
        s.call(
            "publish",
            json!({"kind":"reply","body":"found","refs":[134],"request":id.to_string()}),
        )
        .unwrap();
    }
    let first = s.call("query", json!({"refers_to":134,"limit":1})).unwrap();
    assert_eq!(first["cursor"], 135);
    assert_eq!(first["more"], true);
    let next = s
        .call("query", json!({"refers_to":134,"after":135,"kind":"reply"}))
        .unwrap();
    assert_eq!(next["events"].as_array().unwrap().len(), 2);
    assert_eq!(next["cursor"], 137);
}
#[test]
fn model_check_1000_seeds() {
    // Each seed selects a fresh key. Compare with a one-counter reference model.
    let lab = Lab::new("seeds");
    let mut actor = lab.add("a", "writer");
    let mut next = 1;
    for seed in 1..=1000u64 {
        let mut state = seed;
        let mut version = 0;
        let key = format!("k{seed}");
        for step in 0..8 {
            state = state.wrapping_mul(6364136223846793005).wrapping_add(1);
            let expected = version + ((state >> 63) & 1);
            let p = change(seed * 10 + step, expected, &key);
            let actual = actor.call("publish", p.clone());
            if expected == version {
                version += 1;
                assert_eq!(
                    actual,
                    Ok(json!({"state":"committed","version":version,"id":next})),
                    "seed {seed} step {step}"
                );
                next += 1;
                if state & 4 == 0 {
                    assert_eq!(actor.call("publish", p), actual)
                }
            } else {
                assert_eq!(actual, Err(Error::Conflict), "seed {seed} step {step}")
            }
        }
    }
}

#[test]
fn three_tools_and_no_admin_or_other_scope() {
    let lab = Lab::new("mcp");
    let user = lab.add("one", "writer");
    let input=[
      json!({"jsonrpc":"2.0","id":1,"method":"tools/list"}),
      json!({"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"grant","arguments":{"role":"source"}}}),
      json!({"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"query","arguments":{"path":"/private"}}})
    ].map(|v|v.to_string()).join("\n")+"\n";
    let mut out = Vec::new();
    collab::mcp::serve(user, input.as_bytes(), &mut out).unwrap();
    let replies: Vec<Value> = std::str::from_utf8(&out)
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    let names: Vec<_> = replies[0]["result"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["name"].as_str().unwrap())
        .collect();
    assert_eq!(names, ["query", "subscribe", "publish"]);
    assert_eq!(replies.len(), 3);
    for resp in &replies[1..] {
        assert_eq!(resp["result"]["isError"], true)
    }
}

#[test]
fn revoke_during_wait() {
    let lab = Lab::new("during-wait");
    let mut reader = lab.add("r", "reader");
    let worker = thread::spawn(move || reader.call("subscribe", json!({"wait_ms":1500})));
    thread::sleep(std::time::Duration::from_millis(80));
    lab.db().grant("team", "r", "revoked").unwrap();
    assert_eq!(worker.join().unwrap(), Err(Error::Denied));
}

#[test]
fn retired_grants_and_thread_boundaries() {
    let lab = Lab::new("threads");
    let mut a = lab.add("one", "writer");
    let mut b = lab.add("two", "writer");
    let mut c = lab.add("three", "writer");
    let db = rusqlite::Connection::open(lab.0.join("db")).unwrap();
    db.execute("INSERT INTO member VALUES('team','old','source',1)", [])
        .unwrap();
    assert!(matches!(lab.db().bind("team", "old"), Err(Error::Denied)));
    let draft = json!({"kind":"artifact","request":"w1","key":"thread.notes.a","body":"# Draft"});
    let first = a.call("publish", draft.clone()).unwrap();
    assert_eq!(a.call("publish", draft.clone()).unwrap(), first);
    assert_eq!(b.call("publish", draft), Err(Error::Denied));
    b.call(
        "publish",
        json!({"kind":"question","request":"q","key":"thread.design.b","body":"When?","refs":[1]}),
    )
    .unwrap();
    assert_eq!(
        a.call("query", json!({"view":"inbox"})).unwrap()["events"][0]["id"],
        2
    );
    assert_eq!(
        c.call("query", json!({"view":"inbox"})).unwrap()["events"],
        json!([])
    );
    let notice = a.call("query", json!({"view":"notices"})).unwrap();
    assert_eq!(notice["events"], json!([{"id":2,"kind":"question"}]));
    a.call(
        "publish",
        json!({"kind":"activity","request":"done","key":"thread.notes.a","body":"ended"}),
    )
    .unwrap();
    // A cold reader can find a draft without being interrupted or reading it.
    assert_eq!(
        b.call("query", json!({"view":"notices"})).unwrap()["events"],
        json!([])
    );
    let index = b
        .call(
            "query",
            json!({"view":"index","key":"thread.notes.a","kind":"artifact"}),
        )
        .unwrap();
    assert_eq!(
        index["events"],
        json!([{"id":1,"kind":"artifact","author":"one","version":1,"key":"thread.notes.a"}])
    );
    a.call(
        "publish",
        json!({"kind":"artifact","request":"w2","body":"Monday","refs":[2]}),
    )
    .unwrap();
    assert_eq!(
        b.call("query", json!({"view":"notices"})).unwrap()["events"],
        json!([{"id":4,"kind":"artifact"}])
    );
    lab.db().grant("team", "one", "revoked").unwrap();
    assert_eq!(
        a.call("query", json!({"view":"threads"})),
        Err(Error::Denied)
    );
}

#[test]
fn leases_and_saved_outputs_are_channel_scoped() {
    let lab = Lab::new("leases");
    let mut a = lab.add("writer", "writer");
    let mut b = lab.add("reader", "reader");
    lab.db().grant("other", "reader", "reader").unwrap();
    let mut other = lab.db().bind("other", "reader").unwrap();
    let activity = |status: &str| json!({"kind":"activity","request":format!("s.{status}"),"key":"thread.notes.a","body":status});
    a.call("publish", activity("started")).unwrap();
    a.call("publish", activity("heartbeat")).unwrap();
    let context = json!({"view":"context"});
    assert_eq!(
        b.call("query", context.clone()).unwrap()["active"],
        json!([1])
    );
    assert_eq!(
        other.call("query", context.clone()).unwrap()["active"],
        json!([])
    );
    let file = json!({"kind":"artifact","key":"thread.notes.a","request":"save","file_name":"plan.md","body":"August"});
    let receipt = a.call("publish", file.clone()).unwrap();
    assert_eq!(receipt["id"], 2);
    assert_eq!(a.call("publish", file.clone()).unwrap(), receipt);
    let mut diff = file.clone();
    diff["body"] = json!("September");
    assert_eq!(a.call("publish", diff), Err(Error::IdReuse));
    assert_eq!(b.call("publish", file), Err(Error::Denied));
    assert_eq!(
        b.call("query", context.clone()).unwrap()["updates"],
        json!([[2, "artifact"]])
    );
    assert_eq!(
        other.call("query", json!({"id":2})).unwrap()["events"],
        json!([])
    );
    assert_eq!(
        b.call("query", json!({"id":2})).unwrap()["events"][0]["body"],
        "August"
    );
    a.call("publish", activity("ended")).unwrap();
    assert_eq!(a.call("publish", activity("heartbeat")), Err(Error::Denied));
    assert_eq!(b.call("query", context).unwrap()["active"], json!([]));
    lab.db().grant("team", "reader", "revoked").unwrap();
    assert_eq!(b.call("query", json!({"id":2})), Err(Error::Denied));
}

#[test]
fn sibling_threads_resume_after_disconnect() {
    let lab = Lab::new("reconnect");
    let mut a = lab.add("one", "writer");
    let mut b = lab.add("two", "writer");
    let question = json!({"kind":"question","request":"q","key":"thread.a","body":"When?"});
    a.call("publish", question).unwrap();
    let inbox = json!({"viewer":"thread.a","view":"inbox"});
    let first = a.call("query", inbox.clone()).unwrap();
    assert_eq!(first["events"], json!([]));
    assert_eq!(
        a.call("query", json!({"view":"inbox","viewer":"thread.b"}))
            .unwrap()["events"][0]["id"],
        1
    );
    a.call(
        "publish",
        json!({"kind":"reply","request":"r","key":"thread.b","body":"Soon","refs":[1]}),
    )
    .unwrap();
    a.call(
        "publish",
        json!({"kind":"progress","request":"p","key":"thread.b","body":"Ready"}),
    )
    .unwrap();
    drop(a);
    let mut a = lab.db().bind("team", "one").unwrap();
    let page = a
        .call(
            "subscribe",
            json!({"view":"inbox","viewer":"thread.a","after":first["cursor"],"wait_ms":0}),
        )
        .unwrap();
    assert_eq!(page["events"][0]["body"], "Soon");
    assert_eq!(
        a.call("query", json!({"view":"context","viewer":"thread.a"}))
            .unwrap()["updates"],
        json!([[3, "progress"]])
    );
    for viewer in ["thread.b", "thread.c"] {
        assert_eq!(
            a.call("query", json!({"view":"notices","viewer":viewer,"after":1}))
                .unwrap()["events"],
            json!([])
        );
    }
    assert_eq!(
        a.call("query", json!({"view":"inbox"})).unwrap()["events"],
        json!([])
    );
    assert_eq!(
        b.call(
            "query",
            json!({"view":"inbox","viewer":"thread.a","after":1})
        )
        .unwrap()["events"],
        json!([])
    );

    a.call(
        "publish",
        json!({"kind":"artifact","request":"draft","key":"thread.a","body":"Pending"}),
    )
    .unwrap();
    a.call(
        "publish",
        json!({"kind":"reply","request":"schedule","key":"thread.b","body":"Confirmed","refs":[4]}),
    )
    .unwrap();
    assert_eq!(
        a.call(
            "query",
            json!({"view":"notices","viewer":"thread.a","after":3})
        )
        .unwrap()["events"],
        json!([{"id":5,"kind":"reply"}])
    );
    assert_eq!(
        a.call(
            "query",
            json!({"view":"notices","viewer":"thread.c","after":3})
        )
        .unwrap()["events"],
        json!([])
    );
}

#[test]
fn desktop_presence_and_updates_wake_without_polluting_history() {
    let lab = Lab::new("presence");
    let mut a = lab.add("one", "writer");
    let mut b = lab.db().bind("team", "one").unwrap();
    let mut reader = lab.add("read", "reader");
    let context = json!({"view":"context","viewer":"thread.a","presence":true});
    let touch = json!({"view":"context","viewer":"thread.b","presence":true});
    reader.call("query", touch.clone()).unwrap();
    assert_eq!(a.call("query", context.clone()).unwrap()["peers"], 0);
    let waiter = thread::spawn(move || {
        let start = std::time::Instant::now();
        let reply = b
            .call(
                "subscribe",
                json!({"view":"context","viewer":"thread.a","presence":true,"wait_ms":2500}),
            )
            .unwrap();
        assert_eq!(reply["peers"], 1);
        assert!(start.elapsed().as_millis() < 1800);
        assert_eq!(reply["cursor"], 0);
    });
    thread::sleep(std::time::Duration::from_millis(90));
    assert_eq!(a.call("query", touch.clone()).unwrap()["peers"], 1);
    waiter.join().unwrap();
    assert_eq!(
        reader.call("query", json!({})).unwrap()["events"],
        json!([])
    );
    let sub = thread::spawn(move || {
        let t = std::time::Instant::now();
        let result = reader
            .call("subscribe", json!({"view":"context","wait_ms":2500}))
            .unwrap();
        assert!(t.elapsed().as_millis() < 1800);
        assert_eq!(result["updates"], json!([[1, "progress"]]));
        assert!(!result.to_string().contains("PRIVATE"));
        reader
    });
    thread::sleep(std::time::Duration::from_millis(80));
    a.call(
        "publish",
        json!({"key":"thread.b","request":"id1","kind":"progress","body":"PRIVATE"}),
    )
    .unwrap();
    let mut reader = sub.join().unwrap();
    for op in ["query", "subscribe"] {
        let mut q = json!({"view":"context","after":1});
        if op == "subscribe" {
            q["wait_ms"] = json!(0)
        }
        assert_eq!(reader.call(op, q).unwrap()["updates"], json!([]));
    }
    a.call(
        "query",
        json!({"view":"context","viewer":"thread.b","presence":false}),
    )
    .unwrap();
    assert_eq!(a.call("query", context.clone()).unwrap()["peers"], 0);
    lab.db().grant("team", "one", "revoked").unwrap();
    assert_eq!(
        reader.call("query", json!({"view":"context"})).unwrap()["peers"],
        0
    );
    assert_eq!(a.call("query", context), Err(Error::Denied));
}

#[test]
fn revision_hint_is_one_metadata_only_update() {
    let lab = Lab::new("revisionhint");
    let mut a = lab.add("one", "writer");
    let mut b = lab.add("two", "writer");
    let key = "thread.a";
    a.call("publish",json!({"key":key,"request":"a".repeat(64),"kind":"artifact","revision":2,"file_name":"notes.md","body":"PRIVATE"})).unwrap();
    a.call("publish",json!({"key":key,"request":format!("revision-{}","a".repeat(32)),"kind":"progress","body":"notes.md revision 2"})).unwrap();
    let result = b
        .call("subscribe", json!({"view":"context","wait_ms":0}))
        .unwrap();
    assert_eq!(
        result["updates"],
        json!([[1, "artifact", ["text/markdown", 2]]])
    );
    assert_eq!(result["cursor"], 2);
    assert!(!result.to_string().to_lowercase().contains("private"));
    assert!(!result.to_string().contains("notes.md"));
}

#[test]
fn discovery_boundary_is_not_the_inbox_cursor() {
    let lab = Lab::new("wake");
    let mut s = lab.add("one", "writer");
    let filter = |viewer: &str| json!({"view":"notices","viewer":viewer,"kind":"reply","refers_to":1,"after":1,"wait_ms":0,"limit":1});
    for (id, kind, key, refs) in [
        (1, "question", "thread.a", vec![]),
        (2, "question", "thread.b", vec![]),
        (3, "reply", "thread.a", vec![2]),
        (4, "reply", "thread.b", vec![1]),
    ] {
        s.call(
            "publish",
            json!({"kind":kind,"key":key,"body":"synthetic","refs":refs,"request":id.to_string()}),
        )
        .unwrap();
        let notices = s.call("subscribe", filter("thread.a")).unwrap();
        assert_eq!(
            notices["events"],
            if id == 4 {
                json!([{"id":4,"kind":"reply"}])
            } else {
                json!([])
            }
        );
        assert_eq!(
            s.call("subscribe", filter("thread.c")).unwrap()["events"],
            json!([])
        );
    }
    let page = s
        .call(
            "subscribe",
            json!({"view":"context","viewer":"thread.a","limit":1,"wait_ms":0}),
        )
        .unwrap();
    assert_eq!(page["cursor"], 2);
    assert_eq!(page["head"], 4);
}
