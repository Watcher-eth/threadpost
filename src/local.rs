//! One foreground thread. Inspect a single approved draft or a public API subtree.
//! No transcript, terminal or environment capture.
use super::*;
use std::os::unix::fs::OpenOptionsExt;
use std::os::unix::net::UnixListener;
use std::process::Command;

// An optional process-scoped bridge. No grant in the arguments, child
// environment or provider config. Give a sandbox only the socket when possible.
struct Bridge(PathBuf);
impl Bridge {
    fn start(profile: &Path) -> R<Self> {
        check(
            !profile.join("source").try_exists()?,
            "source credentials cannot be shared",
        )?;
        client::invoke(profile, "query", json!({"after":i64::MAX}))?;
        let dir = Path::new("/tmp").join(format!("collab-{}", nonce()?));
        fs::create_dir(&dir)?;
        let bridge = Self(dir.join("bus"));
        let listener = UnixListener::bind(&bridge.0)?;
        let profile = profile.to_owned();
        std::thread::spawn(move || {
            if client::relay(&profile, listener).is_err() {
                eprintln!("collab: agent connection stopped");
            }
        });
        Ok(bridge)
    }
}
impl Drop for Bridge {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
        let _ = fs::remove_dir(self.0.parent().unwrap());
    }
}

fn provider(socket: &Path, args: &[String]) -> R<Command> {
    let program = args.first().ok_or(HELP)?;
    let mut cmd = Command::new(program);
    let exe = env::current_exe()?;
    let bridge = json!({"command":exe,"args":["--socket",socket,"mcp"]});
    match program.as_str() {
        "codex" => {
            for field in ["command", "args"] {
                cmd.arg("-c")
                    .arg(format!("mcp_servers.collab.{field}={}", bridge[field]));
            }
        }
        "claude" => {
            cmd.arg("--mcp-config")
                .arg(json!({"mcpServers":{"collab":bridge}}).to_string());
        }
        _ => return Err("expected codex or claude".into()),
    }
    cmd.args(&args[1..]);
    Ok(cmd)
}

pub(super) fn agent(path: &Path, via_socket: bool, args: &[String]) -> R<()> {
    let bridge;
    let socket = if via_socket {
        path
    } else {
        bridge = Bridge::start(path)?;
        &bridge.0
    };
    if !via_socket {
        client::follow(path);
    }
    check(
        provider(socket, args)?.status()?.success(),
        "agent exited unsuccessfully",
    )
}

fn identifier(s: &str) -> bool {
    s.len() <= 32
        && s.as_bytes().first().is_some_and(u8::is_ascii_alphabetic)
        && s.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_')
}

struct Interface<'a> {
    name: &'a str,
    fields: Vec<&'a str>,
}

impl<'a> Interface<'a> {
    fn parse(spec: &'a str) -> Option<Self> {
        let (name, list) = spec.split_once(':')?;
        if !identifier(name) {
            return None;
        }
        let mut fields = Vec::new();
        for field in list.split(',') {
            if fields.len() == 32 || !identifier(field) || fields.contains(&field) {
                return None;
            }
            fields.push(field);
        }
        Some(Self { name, fields })
    }

    // Deliberately a tiny data language. Reject the entire snapshot on any
    // unknown syntax. Never copy a source token or a diagnostic into the event.
    fn project(&self, source: &str) -> Option<Value> {
        let (head, rest) = source.trim().split_once('{')?;
        if !head
            .split_whitespace()
            .eq(["export", "interface", self.name])
        {
            return None;
        }
        let mut fields = json!({});
        for member in rest.strip_suffix('}')?.trim().strip_suffix(';')?.split(';') {
            let (field, ty) = member.split_once(':')?;
            let field = field.trim();
            let optional = field.ends_with('?');
            let field = field.strip_suffix('?').unwrap_or(field);
            let name = *self.fields.iter().find(|&&n| n == field)?;
            if fields.get(name).is_some() {
                return None;
            }
            let mut types = ty.split('|').map(str::trim);
            let primitive = match types.next()? {
                "string" => "string",
                "number" => "number",
                "boolean" => "boolean",
                _ => return None,
            };
            let nullable = match types.next() {
                None => false,
                Some("null") => true,
                _ => return None,
            };
            if types.next().is_some() {
                return None;
            }
            fields[name] = json!({"type":primitive,"optional":optional,"nullable":nullable});
        }
        // Require the complete approved shape, including optional properties.
        (fields.as_object()?.len() == self.fields.len()).then_some(fields)
    }

    fn snapshot(&self, path: &Path) -> Option<Value> {
        let file = OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
            .open(path)
            .ok()?;
        let meta = file.metadata().ok()?;
        if !meta.is_file()
            || meta.nlink() != 1
            || meta.uid() != unsafe { libc::geteuid() }
            || meta.len() > 8192
        {
            return None;
        }
        let bytes = input(file, 8192).ok()?;
        self.project(std::str::from_utf8(&bytes).ok()?)
    }
}

pub(super) fn run(profile: &Path, args: Vec<String>) -> R<()> {
    check(
        args.len() >= 5
            && matches!(args[1].as_str(), "--interface" | "--share")
            && matches!(args[3].as_str(), "--" | "--agent")
            && valid(&args[0])
            && args[0].len() <= 32,
        HELP,
    )?;
    let mut scope = None;
    let mut single = None;
    if args[1] == "--share" {
        scope = Some(contracts::Scope::open(&args[2])?);
        client::invoke(profile, "query", json!({"view":"threads","after":i64::MAX}))
            .map_err(|_| "thread discovery unavailable, check your grant and host version")?;
        eprintln!(
            "Public API sharing enabled for {}. Exported names and member names will be visible to this channel.",
            args[2]
        );
    } else {
        let spec = Interface::parse(&args[2]).ok_or("expected Interface:field,field")?;
        let path = PathBuf::from(format!("{}.ts", spec.name));
        private(Path::new("."))?;
        check(
            matches!(fs::symlink_metadata(&path),Err(e) if e.kind()==io::ErrorKind::NotFound),
            "use a fresh private workspace with no existing draft",
        )?;
        single = Some((spec, path));
    }
    let bridge;
    let mut cmd = if args[3] == "--agent" {
        bridge = Bridge::start(profile)?;
        provider(&bridge.0, &args[4..])?
    } else {
        let mut cmd = Command::new(&args[4]);
        cmd.args(&args[5..]);
        cmd
    };
    let key = format!("thread.{}.{}", args[0], nonce()?);
    let mut version = 0;
    let mut parent = None;
    let mut emit = |state: &str, fields: Option<&Value>| -> R<()> {
        let body = if let Some((spec, _)) = &single {
            json!({"schema":"thread.v1","state":state,"interface":spec.name,"fields":fields})
        } else {
            json!({"schema":"thread.v2","state":state,"artifact":fields})
        };
        let event = json!({"kind":"change","key":key,"expected":version,"revision":version+1,
            "request":format!("{key}.{version}"),"refs":parent.into_iter().collect::<Vec<i64>>(),"body":body.to_string()});
        let receipt = client::invoke(profile, "publish", event.clone())
            .or_else(|_| client::invoke(profile, "publish", event))?;
        parent = Some(receipt["id"].as_i64().ok_or("missing receipt")?);
        version += 1;
        Ok(())
    };
    let initial = scope
        .as_mut()
        .map(|s| s.scan(true))
        .transpose()?
        .unwrap_or_default();
    emit("started", None)?;
    eprintln!("Sharing {key}");
    for artifact in initial {
        emit("draft", Some(&artifact))?;
    }
    client::follow(profile);
    let mut child = match cmd.spawn() {
        Ok(child) => child,
        Err(e) => {
            emit("failed", None)?;
            return Err(e.into());
        }
    };
    let mut last = None;
    let mut pending = None;
    let mut delivery = Ok(());
    loop {
        let status = child.try_wait()?;
        if delivery.is_ok()
            && let Some(scope) = scope.as_mut()
        {
            delivery = scope.scan(status.is_some()).and_then(|updates| {
                for artifact in updates {
                    emit(
                        if artifact["exports"].is_null() {
                            "unavailable"
                        } else {
                            "draft"
                        },
                        Some(&artifact),
                    )?;
                }
                Ok(())
            });
            if delivery.is_err() {
                eprintln!("collab: sharing interrupted, leaving the agent running");
            }
        }
        if delivery.is_ok()
            && let Some((spec, path)) = &single
        {
            let current = spec.snapshot(path);
            if current != last && (status.is_some() || current == pending) {
                delivery = emit(
                    if current.is_some() {
                        "draft"
                    } else {
                        "unavailable"
                    },
                    current.as_ref(),
                );
                if delivery.is_err() {
                    eprintln!("collab: sharing interrupted, leaving the agent running");
                }
                last = current;
            } else {
                pending = current;
            }
        }
        if let Some(status) = status {
            delivery?;
            emit(
                if status.success() { "ended" } else { "failed" },
                last.as_ref(),
            )?;
            return check(status.success(), "agent exited unsuccessfully");
        }
        std::thread::sleep(Duration::from_millis(if scope.is_some() {
            350
        } else {
            150
        }));
    }
}
