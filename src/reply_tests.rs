use super::*;
use std::{os::unix::fs::PermissionsExt, sync::mpsc, thread};

#[test]
fn one_direct_reply() -> R<()> {
    exercise("claude", Duration::from_millis(150))
}

#[test]
#[ignore = "151-second idle regression"]
fn late_claude_reply() -> R<()> {
    exercise("claude", Duration::from_secs(151))
}

#[test]
fn antigravity_wait_once() -> R<()> {
    exercise("antigravity", Duration::from_millis(150))
}

#[test]
#[ignore = "151-second late reply must not wake Antigravity"]
fn late_antigravity_reply() -> R<()> {
    exercise("antigravity", Duration::from_secs(151))
}

#[test]
fn cursor_wait_once() -> R<()> {
    exercise("cursor", Duration::from_millis(150))
}
#[test]
#[ignore = "151-second late reply must not wake Cursor"]
fn late_cursor_reply() -> R<()> {
    exercise("cursor", Duration::from_secs(151))
}

fn exercise(app: &str, delay: Duration) -> R<()> {
    let dir = env::temp_dir().canonicalize()?.join(nonce()?);
    let profile = dir.join("profile");
    let project = dir.join("project");
    fs::create_dir_all(project.join(settings(app)?.1).parent().unwrap())?;
    fs::create_dir(&profile)?;
    fs::set_permissions(&profile, fs::Permissions::from_mode(0o700))?;
    let server = tiny_http::Server::http("127.0.0.1:0").unwrap();
    let origin = format!("http://{}", server.server_addr());
    let grant = "d".repeat(64);
    for (name, data) in [
        ("origin", origin.as_str()),
        ("grant", &grant),
        ("channel", "group"),
    ] {
        save(&profile.join(name), data.as_bytes())?;
    }
    let c = Connection {
        app,
        profile: &profile,
        root: project.clone(),
        origin,
        grant,
    };
    install(&profile, &project, app)?;
    let db = dir.join("test.db");
    let store = collab::Store::open(&db).unwrap();
    store.grant("group", "one", "writer").unwrap();
    store.grant("group", "two", "writer").unwrap();
    let mut session = store.bind("group", "one").unwrap();
    let mut peer = collab::Store::open(&db)
        .unwrap()
        .bind("group", "two")
        .unwrap();
    let (tx, rx) = mpsc::channel();
    let handle = std::sync::Arc::new(server);
    let server = handle.clone();
    let worker = thread::spawn(move || {
        while let Ok(mut r) = server.recv() {
            let body: Value = serde_json::from_reader(r.as_reader()).unwrap();
            assert!(!body.to_string().contains("PRIVATE"));
            if r.url() == "/v1/subscribe" {
                assert_eq!(body["view"], "notices");
                assert_eq!(body["kind"], "reply");
                assert_eq!(body["refers_to"], body["after"]);
                tx.send(body["after"].clone()).unwrap();
            }
            let response = session
                .call(r.url().strip_prefix("/v1/").unwrap(), body)
                .unwrap();
            r.respond(tiny_http::Response::from_string(response.to_string()))
                .unwrap();
        }
    });
    let id = "11111111-2222-3333-4444-555555555555";
    let key = c.key(id);
    let path = c.consent(&key);
    let mut reply = |req: &str, q: i64| {
        peer.call(
            "publish",
            json!({"kind":"reply","body":"PRIVATE","refs":[q],"request":req,"key":"thread.b"}),
        )
        .unwrap()["id"]
            .as_i64()
            .unwrap()
    };
    if matches!(app, "antigravity" | "cursor") {
        let cursor = app == "cursor";
        let prefix = cursor_prefix(&local::folder_id(&project));
        let frame = |session: &str, root: &str, request: &str| {
            if cursor {
                let parent = if session == root { None } else { Some(root) };
                return format!(
                    r#"{{"conversation_id":"{session}","generation_id":"{id}","parent_conversation_id":{0},"workspace_roots":[{1}],"hook_event_name":"preToolUse","tool_name":"MCP:{prefix}publish","tool_use_id":"call","tool_input":{{"kind":"question","request":"{request}","body":"When?"}}}}"#,
                    json!(parent),
                    json!(project)
                );
            }
            format!(
                r#"{{"conversationId":"{session}","rootConversationId":"{root}","cwd":{0},"workspacePaths":[{0}],"lastUserInput":"PRIVATE","hookEventName":"PreToolUse","toolCall":{{"name":"mcp_collab_publish","args":{{"kind":"question","request":"{request}","body":"When?"}},"id":"call"}}}}"#,
                json!(project)
            )
        };
        let input = frame(id, id, "private");
        let mut private = io::Cursor::new(input.as_bytes());
        assert!(c.process(&mut private, "call").is_err());
        assert_eq!(
            private.position() as usize,
            format!(
                r#"{{"{}":"{id}""#,
                if cursor {
                    "conversation_id"
                } else {
                    "conversationId"
                }
            )
            .len()
        );
        c.approve(&key, &id[28..], |options, _| {
            assert!(options.contains("Chat + wait prompts"));
            Ok("Chat + wait prompts".into())
        })?;
        let sibling = "11111111-2222-3333-4444-555555555556";
        for wrong in [
            frame(sibling, sibling, "private"),
            frame(id, sibling, "child"),
        ] {
            assert!(c.process(&mut wrong.as_bytes(), "call").is_err());
        }
        let ask = |request: &str, choice: &str| {
            let proof = c.process(&mut frame(id, id, request).as_bytes(), "call")?;
            let args = json!({"request":request,"body":"When?","kind":"question","collab_proof":proof[if cursor {"updated_input"} else {"overwrite"}]["collab_proof"]});
            c.call(
                "publish",
                args,
                &mut Default::default(),
                |buttons, message| {
                    assert!(buttons.contains("Send + wait once"));
                    assert!(
                        message.contains("When?")
                            && message.contains("group")
                            && !message.contains("PRIVATE")
                    );
                    Ok(choice.into())
                },
            )
        };
        assert!(ask("cancel", "Cancel").is_err());
        let other = ask("only", "Send only")?;
        assert!(other.get("reply_id").is_none());
        assert!(rx.try_recv().is_err());
        thread::scope(|s| -> R<()> {
            let pending = s.spawn(|| {
                let started = std::time::Instant::now();
                let result = ask("once", "Send + wait once").unwrap();
                (result, started.elapsed())
            });
            let question = rx.recv_timeout(Duration::from_secs(3))?.as_i64().unwrap();
            reply("other", other["id"].as_i64().unwrap());
            thread::sleep(delay);
            let late = delay.as_secs() > 120;
            assert_eq!(pending.is_finished(), late);
            let event = reply("correct", question);
            let (result, elapsed) = pending.join().unwrap();
            if late {
                assert!((117..=123).contains(&elapsed.as_secs()), "{elapsed:?}");
                let inbox = client::post(
                    &c.origin,
                    &c.grant,
                    "v1/query",
                    json!({"view":"notices","viewer":key,"after":question,"kind":"reply","refers_to":question}),
                    None,
                )?;
                assert_eq!(inbox["events"], json!([{"id":event,"kind":"reply"}]));
            }
            assert_eq!(result["state"], "committed");
            assert_eq!(result["id"], question);
            assert_eq!(
                result.get("reply_id"),
                Some(&json!((!late).then_some(event)))
            );
            assert!(!result.to_string().contains("PRIVATE"));
            Ok(())
        })?;
        while rx.try_recv().is_ok() {}
        assert_eq!(ask("once", "Send + wait once")?["reply_id"], Value::Null);
        assert!(rx.try_recv().is_err());
        thread::scope(|s| -> R<()> {
            let pending = s.spawn(|| ask("revoke", "Send + wait once").unwrap());
            let question = rx.recv_timeout(Duration::from_secs(3))?.as_i64().unwrap();
            revoke(&path)?;
            reply("revoked", question);
            let receipt = pending.join().unwrap();
            assert_eq!(receipt["id"], question);
            assert_eq!(receipt.get("reply_id"), Some(&Value::Null));
            Ok(())
        })?;
        assert!(!path.with_extension("wake").exists());
        if cursor {
            let edit = format!(
                r#"{{"conversation_id":"{id}","generation_id":"{id}","workspace_roots":[{}],"hook_event_name":"afterFileEdit","file_path":"PRIVATE","edits":[{{"old_string":"","new_string":"PRIVATE"}}]}}"#,
                json!(project)
            );
            assert!(c.process(&mut edit.as_bytes(), "notice").is_err());
            c.approve(&key, &id[28..], |_, _| Ok("Chat + edit notices".into()))?;
            for invalid in [
                input.replace(&prefix, "other_"),
                input.replace("preToolUse", "postToolUse"),
                input.replace("tool_input", "unknown"),
                input
                    .replace("parent_conversation_id", "subagent_id")
                    .replace("null", "1"),
            ] {
                assert!(c.process(&mut invalid.as_bytes(), "call").is_err());
            }
            for _ in 0..2 {
                c.process(&mut edit.as_bytes(), "notice")?;
            }
            let page = client::post(
                &c.origin,
                &c.grant,
                "v1/query",
                json!({"kind":"progress"}),
                None,
            )?;
            assert_eq!(page["events"].as_array().unwrap().len(), 1);
            assert_eq!(page["events"][0]["body"], "Edit reported");
        }
    } else {
        let frame = |id: &str, call: &str| {
            format!(
                r#"{{"session_id":"{id}","cwd":{},"hook_event_name":"PostToolUse","tool_name":"mcp__collab__publish","tool_use_id":"{call}","tool_response":"PRIVATE"}}"#,
                json!(project)
            )
        };
        let input = frame(id, "call");
        let mut private = io::Cursor::new(input.as_bytes());
        assert!(c.wait(&mut private, "wake").is_err());
        assert_eq!(
            private.position() as usize,
            format!(r#"{{"session_id":"{id}""#).len()
        );
        c.approve(&key, &id[28..], |options, _| {
            assert!(options.contains("Chat + wake prompts"));
            Ok("Chat + wake prompts".into())
        })?;
        let ask = |request: &str, choice: &str| {
            let question = json!({"kind":"question","request":request,"body":"When?"});
            let pre = input.replace("PostToolUse", "PreToolUse").replace(
                r#""tool_response":"PRIVATE""#,
                &format!(r#""tool_input":{question}"#),
            );
            let proof = c.process(&mut pre.as_bytes(), "call")?;
            let args = proof["hookSpecificOutput"]["updatedInput"].clone();
            c.call("publish", args, &mut Default::default(), |_, message| {
                assert!(message.contains("When?") && message.contains("group"));
                Ok(choice.into())
            })
        };
        assert!(ask("cancel", "Cancel").is_err());
        assert!(c.wait(input.as_bytes(), "wake").is_err());
        ask("only", "Send only")?;
        assert!(c.wait(input.as_bytes(), "wake").is_err());
        let ask_once = || ask("once", "Send + resume once");
        let published = ask_once()?;
        assert_eq!(published["resume_once"], true);
        let q = published["id"].as_i64().unwrap();
        assert!(!read(&path.with_extension("wake"))?.contains("When?"));
        for wrong in [
            frame(id, "other"),
            frame("11111111-2222-3333-4444-555555555556", "call"),
            input.replace(r#""cwd""#, r#""agent_id":"child","cwd""#),
        ] {
            assert!(c.wait(wrong.as_bytes(), "wake").is_err());
        }
        thread::scope(|s| -> R<()> {
            let pending = s.spawn(|| c.wait(input.as_bytes(), "wake").ok());
            assert_eq!(rx.recv_timeout(Duration::from_secs(3))?, q);
            assert!(c.wait(input.as_bytes(), "wake").is_err());
            reply("other", 1);
            thread::sleep(delay);
            assert!(!pending.is_finished());
            let expected = reply("correct", q);
            assert_eq!(pending.join().unwrap(), Some(expected));
            Ok(())
        })?;
        assert!(c.wait(input.as_bytes(), "wake").is_err());
        assert_eq!(ask_once()?["resume_once"], false);
        for action in ["cancel", "read", "revoke"] {
            let q = ask(action, "Send + resume once")?["id"].as_i64().unwrap();
            while rx.try_recv().is_ok() {}
            thread::scope(|s| -> R<()> {
                let pending = s.spawn(|| c.wait(input.as_bytes(), "wake").ok());
                assert_eq!(rx.recv_timeout(Duration::from_secs(3))?, q);
                match action {
                    "cancel" => assert!(c.wait(input.as_bytes(), "cancel").is_err()),
                    "read" => wake::cancel_if_read(
                        &path,
                        &json!({"events":[{"kind":"reply","refs":[q],"body":"PRIVATE"}]}),
                    ),
                    _ => revoke(&path)?,
                }
                reply(action, q);
                assert_eq!(pending.join().unwrap(), None);
                Ok(())
            })?;
        }
    }
    handle.unblock();
    worker.join().unwrap();
    fs::remove_dir_all(dir)?;
    Ok(())
}
