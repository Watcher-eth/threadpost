// One watch per approved connection. Drop disarms delivery even when a
// subscription is still in flight. Never hold the lock during network I/O.
use super::*;
use std::sync::{Arc, Mutex};

pub(super) struct Watch(Arc<Mutex<bool>>);

impl Drop for Watch {
    fn drop(&mut self) {
        if let Ok(mut armed) = self.0.lock() {
            *armed = false;
        }
    }
}

impl Watch {
    pub(super) fn resume(
        profile: &Path,
        credentials: (String, String),
        key: String,
        question: i64,
        handle: String,
        t3: bool,
    ) -> io::Result<Self> {
        Self::start(profile, credentials, key, question, false, move |event| {
            let frame = if t3 {
                json!({"jsonrpc":"2.0","method":"notifications/t3code/replyWake","params":{"handle":handle}})
            } else {
                json!({
                    "jsonrpc":"2.0",
                    "method":"notifications/openai/replyWake",
                    "params":{"handle":handle,"question":question,"event":event}
                })
            };
            let _ = writeln!(io::stdout().lock(), "{frame}");
        })
    }

    pub(super) fn start(
        profile: &Path,
        expected: (String, String),
        key: String,
        question: i64,
        inbox: bool,
        notify: impl FnOnce(i64) + Send + 'static,
    ) -> io::Result<Self> {
        let profile = profile.to_owned();
        let watch = Self(Arc::new(Mutex::new(true)));
        let armed = watch.0.clone();
        std::thread::Builder::new()
            .name("collab-reply".into())
            .spawn(move || {
                let current = || client::credentials(&profile).is_ok_and(|pair| pair == expected);
                let found = super::wait_for_notice(
                    question,
                    &key,
                    inbox,
                    Duration::from_secs(86400),
                    |body, timeout| {
                        check(armed.lock().is_ok_and(|v| *v) && current(), "watch ended")?;
                        client::post_with_timeout(
                            &expected.0,
                            &expected.1,
                            "v1/subscribe",
                            body,
                            client::roots(&profile)?.as_deref(),
                            timeout,
                        )
                    },
                );
                if let Some(event) = found
                    && current()
                    && let Ok(active) = armed.lock()
                    && *active
                {
                    notify(event);
                }
            })?;
        Ok(watch)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
    use std::sync::mpsc;

    #[test]
    fn only_a_live_watch_can_deliver() {
        let server = tiny_http::Server::http("127.0.0.1:0").unwrap();
        let profile = env::temp_dir().join(nonce().unwrap());
        fs::DirBuilder::new().mode(0o700).create(&profile).unwrap();
        let origin = format!("http://{}", server.server_addr());
        let grant = "a".repeat(64);
        for (name, value) in [("origin", &origin), ("grant", &grant)] {
            OpenOptions::new()
                .write(true)
                .create_new(true)
                .mode(0o600)
                .open(profile.join(name))
                .unwrap()
                .write_all(value.as_bytes())
                .unwrap();
        }
        let timeout = Duration::from_secs(3);
        for case in ["deliver", "inbox", "leave", "rotate"] {
            let (tx, rx) = mpsc::channel();
            let mut handle = Some(
                Watch::start(
                    &profile,
                    (origin.clone(), grant.clone()),
                    "thread.codex.a".into(),
                    17,
                    case == "inbox",
                    move |_| tx.send(()).unwrap(),
                )
                .unwrap(),
            );
            let mut request = server.recv_timeout(timeout).unwrap().unwrap();
            assert_eq!(request.url(), "/v1/subscribe");
            let body: Value = serde_json::from_reader(request.as_reader()).unwrap();
            assert_eq!(body["viewer"], "thread.codex.a");
            assert_eq!(body["view"], "notices");
            if case == "inbox" {
                assert!(body.get("kind").is_none() && body.get("refers_to").is_none());
            } else {
                assert_eq!(body["kind"], "reply");
                assert_eq!(body["refers_to"], 17);
            }
            assert_eq!(body["after"], 17);
            match case {
                "leave" => drop(handle.take()),
                "rotate" => fs::write(profile.join("grant"), "b".repeat(64)).unwrap(),
                _ => {}
            }
            request
                .respond(tiny_http::Response::from_string(if case == "inbox" {
                    r#"{"events":[{"kind":"question","id":18}]}"#
                } else {
                    r#"{"events":[{"kind":"reply","id":18}]}"#
                }))
                .unwrap();
            if case == "deliver" || case == "inbox" {
                rx.recv_timeout(timeout).unwrap();
            }
            assert_eq!(
                rx.recv_timeout(timeout),
                Err(mpsc::RecvTimeoutError::Disconnected)
            );
        }
        fs::remove_dir_all(profile).unwrap();
    }
}
