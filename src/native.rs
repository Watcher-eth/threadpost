//! Native owner CLI. Never pass a credential or invite in a process argument.
use collab::{portal, valid_id};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    env,
    fs::{self, File, OpenOptions},
    io::{self, IsTerminal, Read, Write},
    os::unix::fs::{MetadataExt, symlink},
    path::{Path, PathBuf},
    time::Duration,
};

#[path = "access.rs"]
mod access;
#[path = "chat.rs"]
mod chat;
#[path = "client.rs"]
mod client;
#[cfg(target_os = "macos")]
#[path = "desktop.rs"]
mod desktop;
#[cfg(target_os = "macos")]
#[path = "dialog.rs"]
mod dialog;
#[path = "folder.rs"]
mod folder;
#[path = "local.rs"]
mod local;
#[path = "outputs.rs"]
mod outputs;
#[cfg(target_os = "macos")]
#[path = "peer.rs"]
mod peer;
#[path = "service.rs"]
mod service;
#[cfg(feature = "finder")]
#[path = "setup.rs"]
mod setup;
#[path = "work.rs"]
mod work;
type R<T> = Result<T, Box<dyn std::error::Error>>;
fn check(ok: bool, msg: &'static str) -> R<()> {
    if ok { Ok(()) } else { Err(msg.into()) }
}
fn valid(s: &str) -> bool {
    valid_id(s) && s.as_bytes()[0].is_ascii_alphanumeric()
}
fn private(path: &Path) -> R<()> {
    let m = fs::symlink_metadata(path)?;
    check(
        m.uid() == unsafe { libc::geteuid() } && m.mode() & 0o077 == 0 && !m.is_symlink(),
        "expected a private, owner-only path",
    )
}
fn directory(p: &Path) -> R<()> {
    fs::create_dir_all(p)?;
    private(p)
}
fn save(p: &Path, bytes: &[u8]) -> R<()> {
    use std::os::unix::fs::OpenOptionsExt;
    let mut f = OpenOptions::new()
        .create_new(true)
        .write(true)
        .mode(0o600)
        .open(p)?;
    f.write_all(bytes)?;
    f.sync_all()?;
    File::open(p.parent().unwrap())?.sync_all()?;
    Ok(())
}
fn input(mut reader: impl Read, cap: u64) -> R<Vec<u8>> {
    let mut buf = vec![];
    reader.by_ref().take(cap + 1).read_to_end(&mut buf)?;
    check(buf.len() <= cap as usize, "input too large")?;
    Ok(buf)
}
fn read(p: &Path) -> R<String> {
    private(p)?;
    Ok(String::from_utf8(input(File::open(p)?, 65536)?)?)
}
fn root() -> R<PathBuf> {
    let home = PathBuf::from(env::var_os("HOME").ok_or("HOME missing")?);
    check(home.is_absolute(), "invalid HOME")?;
    let path = home.join(".local/share/collab-core");
    directory(&path)?;
    Ok(path)
}
fn owner<T>(r: Result<T, collab::Error>) -> R<T> {
    r.map_err(|e| e.code().into())
}
fn host(name: &str) -> R<PathBuf> {
    check(valid(name), "invalid instance name")?;
    let p = root()?.join("hosts");
    directory(&p)?;
    Ok(p.join(name))
}
fn valid_origin(s: &str) -> bool {
    if let Some(p) = s.strip_prefix("http://127.0.0.1:") {
        return p
            .parse::<u16>()
            .is_ok_and(|v| v >= 1024 && p == v.to_string());
    }
    let Some(domain) = s.strip_prefix("https://") else {
        return false;
    };
    let (dns, port) = domain.split_once(':').unwrap_or((domain, "443"));
    !dns.is_empty()
        && dns.len() <= 253
        && dns.split('.').all(|label| {
            !label.is_empty()
                && label.len() <= 63
                && label
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'-')
        })
        && port.parse::<u16>().is_ok_and(|p| p > 0)
}
#[derive(Serialize, Deserialize)]
struct Host {
    origin: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    invite_origin: Option<String>,
    port: u16,
    channel: String,
}
impl Host {
    fn load(p: &Path) -> R<Self> {
        private(p)?;
        let h: Self = serde_json::from_str(&read(&p.join("host.json"))?)?;
        check(
            valid_origin(&h.origin)
                && h.invite_origin
                    .as_deref()
                    .is_none_or(|o| o.starts_with("https://") && valid_origin(o))
                && h.port >= 1024
                && valid(&h.channel),
            "invalid instance configuration",
        )?;
        private(&p.join("events.db"))?;
        Ok(h)
    }
}
fn local(dir: &Path, op: &str, data: Value) -> R<Value> {
    owner(portal::local(&dir.join("events.db"), op, data))
}
fn issue(dir: &Path, agent: &str, role: &str, scope: &str) -> R<String> {
    check(
        valid(agent) && agent.len() <= 40 && valid(scope) && matches!(role, "reader" | "writer"),
        "invalid agent, role or channel",
    )?;
    let v = local(
        dir,
        "/invite",
        json!({"name":agent,"role":role,"scopes":[scope]}),
    )?;
    Ok(v["code"].as_str().ok_or("invite failed")?.to_owned())
}
fn make_invite(dir: &Path, h: &Host, name: &str, role: &str, scope: &str) -> R<()> {
    let code = issue(dir, name, role, scope)?;
    let path = dir.join(format!("invite-{}-{}.txt", name, nonce()?));
    save(
        &path,
        format!(
            "{}/#join={code}\n",
            h.invite_origin.as_ref().unwrap_or(&h.origin)
        )
        .as_bytes(),
    )?;
    println!("Private single-use link saved to {} (24h)", path.display());
    Ok(())
}
fn nonce() -> R<String> {
    let mut b = [0; 8];
    File::open("/dev/urandom")?.read_exact(&mut b)?;
    Ok(format!("{:016x}", u64::from_be_bytes(b)))
}
fn option(args: &mut Vec<String>, flag: &str) -> R<Option<String>> {
    if let Some(i) = args.iter().position(|v| v == flag) {
        args.remove(i);
        check(i < args.len(), "missing flag value")?;
        return Ok(Some(args.remove(i)));
    }
    Ok(None)
}
fn take_flag(args: &mut Vec<String>, flag: &str) -> bool {
    if let Some(i) = args.iter().position(|v| v == flag) {
        args.remove(i);
        true
    } else {
        false
    }
}
fn ca_file(args: &mut Vec<String>) -> R<Option<Vec<u8>>> {
    let Some(path) = option(args, "--ca")? else {
        return Ok(None);
    };
    let pem = input(File::open(path)?, 65536)?;
    let value = std::str::from_utf8(&pem)?;
    check(
        !value.contains("PRIVATE KEY") && value.matches("BEGIN CERTIFICATE").count() == 1,
        "provide only one public CA",
    )?;
    ureq::tls::Certificate::from_pem(&pem).map_err(|_| "invalid CA certificate")?;
    Ok(Some(pem))
}
fn init(name: &str, mut args: Vec<String>, restore: Option<&Path>, single_owner: bool) -> R<()> {
    let dir = host(name)?;
    let ca = ca_file(&mut args)?;
    let mcp = take_flag(&mut args, "--mcp");
    let port = option(&mut args, "--port")?
        .unwrap_or_else(|| "8787".into())
        .parse::<u16>()?;
    let origin =
        option(&mut args, "--origin")?.unwrap_or_else(|| format!("http://127.0.0.1:{port}"));
    let channel = option(&mut args, "--channel")?.unwrap_or_else(|| name.into());
    check(
        args.is_empty()
            && valid(&channel)
            && port >= 1024
            && valid_origin(&origin)
            && (origin.starts_with("https://") || origin == format!("http://127.0.0.1:{port}")),
        "check channel, origin, port or flags",
    )?;
    check(
        ca.is_none() || (origin.starts_with("https://") && !mcp && restore.is_none()),
        "custom CA requires HTTPS CLI mode",
    )?;
    check(!dir.exists(), "instance already exists")?;
    let profiles = root()?.join("profiles").join(name);
    if restore.is_none() {
        check(!profiles.exists(), "profile already exists")?;
    }
    fs::create_dir(&dir)?;
    let db = dir.join("events.db");
    if let Some(src) = restore {
        service::snapshot(src, &db)?;
    }
    owner(portal::run(
        db.to_str().ok_or("invalid path")?,
        "init",
        &origin,
    ))?;
    let h = Host {
        port,
        invite_origin: None,
        origin,
        channel,
    };
    save(&dir.join("host.json"), &serde_json::to_vec(&h)?)?;
    if restore.is_some() {
        service::verify(&db)?;
        println!("Restored private database. Existing agents retain their grants.");
        return Ok(());
    }
    directory(&profiles)?;
    for agent in ["codex", "claude"] {
        if agent == "claude" && single_owner {
            break;
        }
        if agent == "claude" && h.origin.starts_with("https://") {
            make_invite(&dir, &h, "peer", "writer", &h.channel)?;
            break;
        }
        let code = issue(&dir, agent, "writer", &h.channel)?;
        let keys = owner(portal::redeem_local(&db, &code, &h.channel))?;
        if let Some(pem) = &ca {
            directory(&profiles.join(agent))?;
            save(&profiles.join(agent).join("ca.pem"), pem)?;
        }
        client::profile(
            &profiles.join(agent),
            &h.origin,
            keys[&h.channel].as_str().ok_or("no grant")?,
            if mcp { Some(agent) } else { None },
        )?;
    }
    println!("Created {name} · {} · channel {}", h.origin, h.channel);
    Ok(())
}

fn ask(text: &str, default: &str) -> R<String> {
    eprint!("{text} [{default}] > ");
    io::stderr().flush()?;
    let mut s = String::new();
    check(io::stdin().read_line(&mut s)? > 0, "cancelled")?;
    Ok(if s.trim().is_empty() {
        default.to_owned()
    } else {
        s.trim().to_owned()
    })
}
fn confirm(text: &str) -> R<()> {
    check(ask(text, "y/N")?.eq_ignore_ascii_case("y"), "cancelled")
}
fn join(mut args: Vec<String>, wizard: bool) -> R<()> {
    let broker = take_flag(&mut args, "--broker");
    let app = option(&mut args, "--app")?;
    let paste = take_flag(&mut args, "--paste");
    let quick = !wizard && (args.is_empty() || (args.len() == 2 && args[0] == "--ca"));
    check(
        app.is_none() && !paste || quick && !broker,
        "folder setup requires a single HTTPS invitation without --broker",
    )?;
    let interactive = !paste && (wizard || (quick && io::stdin().is_terminal()));
    let link = if paste {
        #[cfg(not(target_os = "macos"))]
        return Err(
            "--paste requires macOS. Use a hidden terminal prompt or private stdin.".into(),
        );
        #[cfg(target_os = "macos")]
        dialog::dialog(
            "private",
            "Copy your original Collab invitation, then choose Paste invite to check the offer. Collab reads the clipboard once and sends the invite to its host.",
        )?
    } else if interactive {
        eprint!("Paste private invitation (hidden) > ");
        console::Term::stderr().read_secure_line()?
    } else {
        check(!io::stdin().is_terminal(), "redirect invite file to stdin")?;
        String::from_utf8(input(io::stdin(), 2048)?)?
    };
    let (origin, code) = link.trim().split_once("/#join=").ok_or("invalid invite")?;
    check(
        valid_origin(origin) && client::key_ok(code),
        "invalid invitation",
    )?;
    if quick {
        check(
            paste || origin.starts_with("https://"),
            "one-link join requires HTTPS. For loopback use setup or pin --origin and --channel",
        )?;
    } else if wizard {
        confirm(&format!("Check offer with {origin}?"))?
    } else {
        check(
            option(&mut args, "--origin")?.as_deref() == Some(origin),
            "invite origin mismatch",
        )?
    }
    let ca = ca_file(&mut args)?;
    let offer = client::post(origin, code, "offer", json!({}), ca.as_deref())?;
    check(
        matches!(offer["role"].as_str(), Some("reader" | "writer")),
        "invalid role",
    )?;
    let scopes = offer["scopes"].as_array().ok_or("invalid offer")?;
    let scope = if quick {
        check(
            scopes.len() == 1,
            "choose one channel with setup or --channel",
        )?;
        let channel = scopes[0].as_str().ok_or("invalid channel")?;
        check(valid(channel), "invalid offer")?;
        eprintln!(
            "{origin} · {channel} · {} · full channel history",
            offer["role"]
        );
        channel.to_owned()
    } else if wizard {
        eprintln!(
            "{} · {} · channels {}",
            offer["name"], offer["role"], offer["scopes"]
        );
        ask(
            "Channel",
            scopes.first().and_then(Value::as_str).ok_or("no channel")?,
        )?
    } else {
        option(&mut args, "--channel")?.ok_or("specify --channel")?
    };
    check(
        valid(&scope) && scopes.contains(&json!(scope)),
        "channel not offered",
    )?;
    let mcp = if wizard {
        ask("Connection (cli/codex/claude)", "cli")?
    } else {
        option(&mut args, "--mcp")?.unwrap_or("cli".into())
    };
    check(
        matches!(mcp.as_str(), "cli" | "codex" | "claude"),
        "invalid client",
    )?;
    check(
        !broker || mcp == "cli",
        "broker requires a reader or writer CLI profile",
    )?;
    #[cfg(target_os = "macos")]
    if paste {
        let target = match &app {
            Some(app) => format!(
                "Connect {app} in {}? Each chat starts private. Sharing requires local approval.",
                env::current_dir()?.display()
            ),
            None => "Create a private CLI profile.".into(),
        };
        dialog::dialog(
            "Join|Cancel",
            &format!(
                "{origin}\n{scope} · {} · full channel history\n{target}",
                offer["role"]
            ),
        )?;
    }
    let path = if wizard || quick {
        if interactive {
            confirm("Join this channel?")?;
        }
        root()?.join("profiles").join(format!("peer-{}", nonce()?))
    } else {
        check(args.len() == 1, "specify a new private profile directory")?;
        PathBuf::from(&args[0])
    };
    // Refuse conflicting settings before spending the single-use invitation.
    let target = app.as_deref().map(folder::Target::prepare).transpose()?;
    if let Some(p) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
        fs::create_dir_all(p)?;
    }
    fs::create_dir(&path)?;
    if let Some(pem) = &ca {
        check(mcp == "cli", "custom CA requires CLI mode")?;
        save(&path.join("ca.pem"), pem)?;
    }
    let grant = client::post(origin, code, "join", json!([scope]), ca.as_deref())?;
    client::profile(
        &path,
        origin,
        grant[&scope].as_str().ok_or("grant missing")?,
        (mcp != "cli").then_some(mcp.as_str()),
    )?;
    if let Some(target) = target {
        save(&path.join("channel"), scope.as_bytes())?;
        if offer["role"] == "reader" {
            save(&path.join("read-only"), b"1")?;
        }
        return target.attach(&path);
    }
    if mcp == "cli" {
        client::invoke(&path, "query", json!({"after":i64::MAX}))?;
        eprintln!("Connected. Private profile verified.");
        if broker {
            return client::private_broker(&path);
        }
        if interactive {
            eprintln!(
                "For a trusted agent, share the printed CLI path. For an isolated agent use collab broker PROFILE."
            );
        }
    }
    Ok(())
}
fn free_port() -> R<u16> {
    Ok((8787..8887)
        .find(|p| std::net::TcpListener::bind(("127.0.0.1", *p)).is_ok())
        .ok_or("no free port")?)
}
fn wizard() -> R<()> {
    check(io::stdin().is_terminal(), "use a terminal or collab --help")?;
    eprintln!(
        "\nCollab Core · trusted hosts\n  1. Start a Collab\n  2. Join by invite\n  3. Manage access"
    );
    match ask("Choice", "1")?.as_str() {
        "1" => {
            let name = ask("Instance name", "demo")?;
            let port = free_port()?;
            let mut opts = vec!["--port".into(), port.to_string()];
            let origin = ask(
                &format!("Private HTTPS origin forwarded to 127.0.0.1:{port}, blank for local"),
                "",
            )?;
            if !origin.is_empty() {
                opts.extend(["--origin".into(), origin]);
            }
            match ask("Connection (cli/mcp)", "cli")?.as_str() {
                "cli" => {}
                "mcp" => opts.push("--mcp".into()),
                _ => return Err("invalid connection".into()),
            }
            confirm("Create two writer grants and start a per-user service?")?;
            init(&name, opts, None, false)?;
            service::control(&name, true)
        }
        "2" => join(vec![], true),
        "3" => {
            for entry in fs::read_dir(root()?.join("hosts"))?.flatten() {
                eprintln!("{}", entry.file_name().to_string_lossy());
            }
            let name = ask("Instance", "")?;
            let dir = host(&name)?;
            let h = Host::load(&dir)?;
            let list = local(&dir, "/list", json!({}))?;
            for m in list.as_array().ok_or("invalid members")? {
                eprintln!(
                    "{} {} {} {}",
                    m["actor"], m["role"], m["state"], m["scopes"]
                );
            }
            match ask("Action (invite/revoke/done)", "done")?.as_str() {
                "invite" => make_invite(
                    &dir,
                    &h,
                    &ask("Agent name", "")?,
                    &ask("Role (reader/writer)", "reader")?,
                    &ask("Channel", &h.channel)?,
                ),
                "revoke" => {
                    let actor = ask("Actor ID", "")?;
                    confirm("Revoke all grants for this actor?")?;
                    local(&dir, "/revoke", json!(actor))?;
                    Ok(())
                }
                "done" => Ok(()),
                _ => Err("invalid action".into()),
            }
        }
        _ => Err("invalid choice".into()),
    }
}
const HELP: &str = "collab setup
collab create NAME [--app codex|cursor|claude|antigravity] [--port N] [--channel NAME] [--origin https://HOST]
collab init NAME [--port N] [--channel NAME] [--origin https://HOST] [--ca PEM | --mcp]
collab serve|start|stop|status|list NAME
collab invite NAME AGENT reader|writer [CHANNEL] [--link | --agent]
collab --profile DIR work codex  (fresh shared task on stdin, automatically exports linked text deliverables)
collab --profile DIR threads|inbox
collab --profile DIR desktop LABEL
collab --profile DIR share LABEL [--outputs] codex|claude [ARGS...]
collab --profile DIR agent codex|claude [ARGS...]
collab revoke NAME ACTOR
collab join [--app codex|cursor|claude|antigravity] [--paste]  (Mac connections require per-chat approval.)
collab --profile DIR connect codex|cursor|claude|antigravity
collab hooks codex|claude
collab --profile DIR session codex|claude PRIVATE_SOCKET  (owner supplies approved session UUID on stdin)
collab --socket PRIVATE_SOCKET session  (single isolated MCP client)
collab join [--broker]  (paste one HTTPS invite, or supply it on stdin)
collab join DIR --origin URL --channel CHANNEL [--ca PEM | --mcp codex|claude] < invite.txt
collab backup NAME NEW_FILE
collab restore NEW_NAME FILE [--port N] [--channel NAME] [--origin URL]
collab --profile DIR query|publish|subscribe [--checkpoint NAME] < input.json
collab --profile DIR ack NAME CURSOR
collab broker PROFILE [PRIVATE_SOCKET]
collab --socket PRIVATE_SOCKET query|publish|subscribe|mcp|agent|threads|inbox";
pub fn run(mut args: Vec<String>) -> R<()> {
    if args.is_empty() {
        #[cfg(feature = "finder")]
        if env::current_exe()?.ends_with("Contents/MacOS/Collab") {
            return setup::launch();
        }
        return wizard();
    }
    let cmd = args.remove(0);
    match cmd.as_str() {
        "--version" | "-V" => println!("collab {}", env!("CARGO_PKG_VERSION")),
        "--help" | "-h" => println!("{HELP}"),
        "hooks" if args.len() == 1 => println!("{}", chat::hooks(&args[0])?),
        "setup" => return wizard(),
        "join" => return join(args, false),
        "--profile" | "--socket" if args.len() >= 2 => {
            let path = PathBuf::from(args.remove(0));
            match (cmd.as_str(), args.as_slice()) {
                #[cfg(target_os = "macos")]
                ("--profile", [op, folder]) if op == "capture" => {
                    desktop::capture(&path, folder);
                    return Ok(());
                }
                ("--profile", [op, app]) if op == "work" && app == "codex" => {
                    return work::run(&path);
                }
                ("--profile", [op, app, socket]) if op == "session" => {
                    return chat::session(&path, app, Path::new(socket));
                }
                ("--socket", [op]) if op == "session" => return chat::pipe(&path),
                #[cfg(target_os = "macos")]
                ("--profile", [op, app, id]) if op == "thread-tools" => {
                    return peer::serve(&path, app, id);
                }
                #[cfg(target_os = "macos")]
                ("--profile", [op, app, id, kind]) if op == "thread-hook" => {
                    peer::hook(&path, app, id, kind);
                    return Ok(());
                }
                ("--profile", [op, folder]) if op == "chat" => {
                    return chat::desktop(&path, folder, "codex");
                }
                #[cfg(all(feature = "t3-pilot", target_os = "macos"))]
                ("--profile", [op, folder]) if op == "t3-chat" => {
                    return chat::desktop(&path, folder, "t3");
                }
                _ => {}
            }
            if cmd == "--profile" && args.len() == 2 && args[0] == "connect" {
                return folder::Target::prepare(&args[1])?.attach(&path);
            }
            if cmd == "--profile" && args.len() == 2 && args[0] == "desktop" {
                return local::desktop(&path, &args[1], None, "tools");
            }
            if cmd == "--profile"
                && let [mode, label, folder] = args.as_slice()
                && matches!(mode.as_str(), "workspace" | "tools" | "outputs")
            {
                return local::desktop(&path, label, Some(folder), mode);
            }
            if args[0] == "agent" {
                return local::agent(&path, cmd == "--socket", &args[1..]);
            }
            if args[0] == "share" {
                return local::share(&path, cmd == "--socket", &args[1..]);
            }
            return client::call(&path, args, cmd == "--socket");
        }
        "share" | "agent" => {
            let exe = PathBuf::from(env::args_os().next().unwrap());
            let path = exe.parent().ok_or("provide --profile")?;
            return if cmd == "share" {
                local::share(path, false, &args)
            } else {
                local::agent(path, false, &args)
            };
        }
        "threads" | "inbox" | "query" | "publish" | "subscribe" | "ack" => {
            let exe = PathBuf::from(env::args_os().next().unwrap());
            args.insert(0, cmd);
            return client::call(exe.parent().ok_or("provide --profile")?, args, false);
        }
        "broker" if args.len() == 1 => return client::private_broker(Path::new(&args[0])),
        "broker" if args.len() == 2 => {
            return client::broker(Path::new(&args[0]), Path::new(&args[1]));
        }
        _ if !args.is_empty() => {
            let name = args.remove(0);
            let dir = host(&name)?;
            if cmd == "create" {
                let app = option(&mut args, "--app")?;
                check(
                    app.is_none() || !args.iter().any(|a| a == "--mcp"),
                    "choose --app or --mcp",
                )?;
                let target = app.as_deref().map(folder::Target::prepare).transpose()?;
                init(&name, args, None, true)?;
                service::control(&name, true)?;
                if let Some(target) = target {
                    let profile = root()?.join("profiles").join(&name).join("codex");
                    save(
                        &profile.join("channel"),
                        Host::load(&dir)?.channel.as_bytes(),
                    )?;
                    target.attach(&profile)?;
                }
                return Ok(());
            }
            if cmd == "init" {
                return init(&name, args, None, false);
            }
            if cmd == "restore" && !args.is_empty() {
                return init(
                    &name,
                    args.clone().split_off(1),
                    Some(Path::new(&args[0])),
                    false,
                );
            }
            let h = Host::load(&dir)?;
            let db = dir.join("events.db");
            match cmd.as_str() {
                "serve" if args.is_empty() => {
                    let lock = OpenOptions::new()
                        .create(true)
                        .truncate(false)
                        .write(true)
                        .open(dir.join("server.lock"))?;
                    lock.try_lock().map_err(|_| "instance already running")?;
                    return owner(portal::run_bound(
                        db.to_str().ok_or("invalid path")?,
                        "serve",
                        &h.origin,
                        Some(h.port),
                    ));
                }
                "start" | "stop" if args.is_empty() => {
                    return service::control(&name, cmd == "start");
                }
                "status" if args.is_empty() => {
                    service::verify(&db)?;
                    let f = OpenOptions::new()
                        .write(true)
                        .create(true)
                        .truncate(false)
                        .open(dir.join("server.lock"))?;
                    let running = f.try_lock().is_err();
                    println!(
                        "{}",
                        json!({"instance":name,"port":h.port,"origin":h.origin,"running":running,"version":env!("CARGO_PKG_VERSION")})
                    );
                    check(running, "host stopped")?;
                }
                "backup" if args.len() == 1 => service::snapshot(&db, Path::new(&args[0]))?,
                "list" if args.is_empty() => println!("{}", local(&dir, "/list", json!({}))?),
                "revoke" if args.len() == 1 => {
                    println!("{}", local(&dir, "/revoke", json!(args[0]))?)
                }
                "invite" if args.iter().any(|a| a == "--link" || a == "--agent") => {
                    let agent = take_flag(&mut args, "--agent");
                    if !agent {
                        take_flag(&mut args, "--link");
                    }
                    check(!args.iter().any(|a| a.starts_with("--")), HELP)?;
                    check((2..=3).contains(&args.len()), HELP)?;
                    let origin = h.invite_origin.as_ref().unwrap_or(&h.origin);
                    check(
                        origin.starts_with("https://"),
                        "remote invite needs an HTTPS origin",
                    )?;
                    let code = issue(&dir, &args[0], &args[1], args.get(2).unwrap_or(&h.channel))?;
                    if agent {
                        println!(
                            "Join this existing Collab via CLI. Never repeat or fetch the private link below. Follow https://watcher-eth.github.io/threadpost/llms.txt. Check for an existing connection first. Use only private stdin and verify a read without posting. If secure input or shell access is unavailable, tell me to run this in my terminal and paste my link at the hidden prompt: curl -fsSL https://watcher-eth.github.io/threadpost/install.sh | sh -s -- join"
                        );
                    }
                    println!("{origin}/#join={code}");
                }
                "invite" if (2..=3).contains(&args.len()) => make_invite(
                    &dir,
                    &h,
                    &args[0],
                    &args[1],
                    args.get(2).unwrap_or(&h.channel),
                )?,
                _ => return Err(HELP.into()),
            }
        }
        _ => return Err(HELP.into()),
    }
    Ok(())
}
