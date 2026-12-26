//! Finder entry point. All secrets stay out of process arguments.
use super::*;
use super::{
    dialog::dialog,
    folder::{config, connect},
};
use std::process::{Command, Stdio};
fn say(msg: &str) -> R<()> {
    dialog("OK", msg)?;
    Ok(())
}
fn field(msg: &str) -> R<String> {
    dialog("text", msg)
}
// The owner selects the folder. Accept only this app's exact generated registration.
// No provider state, thread listing or network request is needed to grant access.
fn registered_profile(project: &Path, profiles: &Path) -> R<PathBuf> {
    let path = project.join(".codex/config.toml");
    check(
        path.canonicalize()? == path && path.is_file(),
        "Invalid Codex settings",
    )?;
    private(&path)?;
    let mut file = File::open(&path)?;
    let prefix = format!(
        "[mcp_servers.collab]\ncommand = {}\nargs = ",
        json!(env::current_exe()?)
    );
    let mut header = vec![0; prefix.len()];
    file.read_exact(&mut header)?;
    check(
        header == prefix.as_bytes(),
        "Choose the folder and Collab app used for setup",
    )?;
    let mut file = std::io::BufReader::new(file);
    let mut line = Vec::new();
    std::io::BufRead::read_until(&mut Read::by_ref(&mut file).take(8192), b'\n', &mut line)?;
    check(line.pop() == Some(b'\n'), "Invalid Collab settings")?;
    let args: [String; 4] = serde_json::from_slice(&line).map_err(|_| "Invalid Collab settings")?;
    let profile = PathBuf::from(&args[1]);
    check(
        profile.starts_with(profiles)
            && profile.canonicalize()? == profile
            && profile != profiles
            && !profile.starts_with(project),
        "Expected a local Collab profile",
    )?;
    private(&profile)?;
    let expected = folder::chat_config(&profile, project)?;
    let mut actual = header;
    actual.extend(line);
    actual.push(b'\n');
    actual.extend(input(file, expected.len() as u64)?);
    check(
        actual == expected.as_bytes(),
        "Choose the original folder and Collab app used for setup",
    )?;
    Ok(profile)
}

fn manage_documents(
    project: &Path,
    profiles: &Path,
    input: &str,
    choose: impl FnOnce(&str, &str) -> R<String>,
) -> R<&'static str> {
    let id = input.strip_prefix("codex://threads/").unwrap_or(input);
    check(
        chat::uuid(id),
        "Paste the local Codex chat ID or codex://threads/ link",
    )?;
    let profile = registered_profile(project, profiles)?;
    check(
        !profile.join("chat-only").try_exists()?,
        "This folder uses chat only. Document sharing requires a connection with document hooks.",
    )?;
    let (origin, grant) = client::credentials(&profile)?;
    let channel = read(&profile.join("channel"))?;
    check(
        valid(&channel) && !profile.join("inline-documents").try_exists()?,
        "Requires a named channel with on-demand documents",
    )?;
    let key = chat::thread(&origin, &grant, "codex", id);
    let path = chat::consent_path(&profile, project, &key, false);
    let details = format!(
        "Codex chat {id}\n{}\n{channel} at {origin}",
        project.display()
    );
    let saved = if path.try_exists()? {
        Some(read(&path)?)
    } else {
        None
    };
    let mode = if let Some(previous) = saved.as_deref() {
        let access = match previous {
            "documents" => "document sharing",
            "both" => "channel access and document sharing",
            _ => return Err("Use Leave chat to change chat-only access".into()),
        };
        let choice = choose(
            "Cancel|Stop sharing",
            &format!(
                "Stop {access} for this chat? Existing copies stay with channel members.\n{details}"
            ),
        )?;
        check(choice == "Stop sharing", "cancelled")?;
        None
    } else {
        let choice = choose(
            "Cancel|Documents only|Chat + documents",
            &format!(
                "Remember access on this Mac? Both choices send new eligible editor drafts and revisions to all channel members. Chat + documents also allows channel reads, read receipts and posts, including fetching earlier drafts after restart. No chat history is uploaded. Return here to stop.\n{details}"
            ),
        )?;
        Some(match choice.as_str() {
            "Documents only" => "documents",
            "Chat + documents" => "both",
            _ => return Err("cancelled".into()),
        })
    };
    check(
        registered_profile(project, profiles)? == profile
            && client::credentials(&profile)? == (origin, grant)
            && read(&profile.join("channel"))? == channel
            && !profile.join("inline-documents").try_exists()?,
        "Connection changed. Review again.",
    )?;
    if let Some(mode) = mode {
        save(&path, mode.as_bytes())?;
        Ok(
            "Permission saved. The next editor action in that chat needs all three trusted hooks. Earlier local work stays private.",
        )
    } else {
        check(Some(read(&path)?) == saved, "Permission changed")?;
        fs::remove_file(&path)?;
        chat::forget_checkpoints(&path)?;
        Ok("Remembered permission removed.")
    }
}

fn access_dialog() -> R<()> {
    let choice = page(
        "Chat access",
        "Review or stop remembered sharing. Previously sent copies remain available to channel members.",
        json!([]),
        &["Claude Code", "Antigravity", "Cursor", "Codex", "Back"],
    )?;
    let app = match value(&choice, "action")? {
        "Cursor" => "cursor",
        "Claude Code" => "claude",
        "Antigravity" => "antigravity",
        "Codex" => return document_dialog(),
        _ => return Err("back".into()),
    };
    let folder = fs::canonicalize(dialog("folder", "Choose the connected folder.")?)?;
    let profiles = root()?.join("profiles").canonicalize()?;
    let mut entries = Vec::new();
    for dir in fs::read_dir(&profiles)? {
        let dir = dir?;
        if !dir.file_type()?.is_dir() {
            continue;
        }
        let p = dir.path();
        if private(&p).is_err() {
            continue;
        }
        for p in [p.clone(), p.join("codex")] {
            if private(&p).is_err() || !p.is_dir() {
                continue;
            }
            for item in fs::read_dir(&p)? {
                let path = item?.path();
                if path.extension().is_none_or(|x| x != "access")
                    || !path
                        .file_name()
                        .unwrap()
                        .to_string_lossy()
                        .starts_with("consent-")
                {
                    continue;
                }
                let (provider, suffix, scope): (String, String, String) =
                    serde_json::from_str(&read(&path)?)?;
                let consent = path.with_extension("");
                if provider != app || scope != local::folder_id(&folder) || !consent.try_exists()? {
                    continue;
                }
                let mode = match read(&consent)?.as_str() {
                    "chat" => "Chat only",
                    "progress" if provider == "cursor" => "Chat + edit notices",
                    "wait" if matches!(provider.as_str(), "cursor" | "antigravity") => {
                        "Chat + wait prompts"
                    }
                    "ask" if provider == "claude" => "Chat + wake prompts",
                    "both" => "Chat + documents",
                    _ => continue,
                };
                let channel = read(&p.join("channel"))?;
                entries.push((
                    format!("{} · {channel} · …{suffix} · {mode}", entries.len() + 1),
                    consent,
                ));
            }
        }
    }
    if entries.is_empty() {
        return say("No shared chats for this app in that folder.");
    }
    let labels = entries.iter().map(|(label, _)| label).collect::<Vec<_>>();
    let form = submit(
        "Chat access",
        "Choose a chat to stop future sharing. Existing copies stay with members.",
        json!([["Chat", labels]]),
        "Stop sharing",
    )?;
    let (_, path) = entries
        .iter()
        .find(|(label, _)| form["Chat"] == *label)
        .ok_or("Unknown chat")?;
    peer::revoke(path)?;
    say("This chat is private.")
}

fn document_dialog() -> R<()> {
    let project = fs::canonicalize(dialog(
        "folder",
        "Choose the folder connected to Codex by this Collab app.",
    )?)?;
    let id = field(
        "Paste the exact local Codex chat ID or codex://threads/ link. Never paste an invite or publish a chat.",
    )?;
    let profiles = root()?.join("profiles").canonicalize()?;
    say(manage_documents(&project, &profiles, id.trim(), dialog)?)
}

fn page(title: &str, note: &str, fields: Value, buttons: &[&str]) -> R<Value> {
    let request = json!({"title":title,"note":note,"fields":fields,"buttons":buttons});
    Ok(serde_json::from_str(&dialog::page(&request.to_string())?)?)
}
fn value<'a>(form: &'a Value, key: &str) -> R<&'a str> {
    form[key]
        .as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| format!("Choose {key} to continue.").into())
}
fn submit(title: &str, note: &str, fields: Value, action: &str) -> R<Value> {
    let form = page(title, note, fields, &[action, "Back"])?;
    check(form["action"] == action, "back")?;
    Ok(form)
}

struct Space {
    dir: PathBuf,
    origin: String,
    channel: String,
}
impl Space {
    fn new(dir: PathBuf, h: &Host, channel: String) -> Self {
        Self {
            dir,
            origin: h.invite_origin.as_ref().unwrap_or(&h.origin).clone(),
            channel,
        }
    }
    fn label(&self) -> String {
        format!("{} · {}", self.channel, self.origin)
    }
    fn copy(&self, role: &str) -> R<()> {
        let token = issue(
            &self.dir,
            &format!("peer-{}", nonce()?),
            role,
            &self.channel,
        )?;
        let mut child = Command::new("/usr/bin/pbcopy")
            .stdin(Stdio::piped())
            .spawn()?;
        write!(child.stdin.take().unwrap(), "{}/#join={token}", self.origin)?;
        check(child.wait()?.success(), "Could not copy the invite")
    }
    fn invite(&self) -> R<()> {
        let audience = if self.origin.starts_with("https://") {
            "Send the link privately."
        } else {
            "This link works on this Mac only."
        };
        let form = submit(
            "Invite a teammate",
            &format!(
                "{}\n{audience} One use within 24 hours. Both roles can read full history. Only writers can reply.",
                self.label()
            ),
            json!([["Access", ["Read and post", "Read only"]]]),
            "Copy invite",
        )?;
        self.copy(if form["Access"] == "Read and post" {
            "writer"
        } else {
            "reader"
        })?;
        page(
            "Invite copied",
            &format!("{audience} Keep it out of agent chats."),
            json!([]),
            &["Done"],
        )?;
        Ok(())
    }
}

fn hosts() -> R<Vec<String>> {
    let dir = root()?.join("hosts");
    directory(&dir)?;
    let mut names = vec![];
    for e in fs::read_dir(dir)? {
        let e = e?;
        if let Ok(name) = e.file_name().into_string()
            && valid(&name)
            && Host::load(&e.path()).is_ok()
        {
            names.push(name)
        }
    }
    names.sort();
    Ok(names)
}
fn owned_spaces(names: &[String]) -> R<Vec<Space>> {
    let mut spaces = vec![];
    for name in names {
        let dir = host(name)?;
        let h = Host::load(&dir)?;
        let list = local(&dir, "/list", json!({}))?;
        let mut channels = std::collections::BTreeSet::from([h.channel.clone()]);
        for entry in list.as_array().ok_or("Invalid host list")? {
            for ch in entry["scopes"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
            {
                if valid(ch) {
                    channels.insert(ch.to_owned());
                }
            }
        }
        spaces.extend(
            channels
                .into_iter()
                .map(|ch| Space::new(dir.clone(), &h, ch)),
        );
    }
    Ok(spaces)
}

struct Offer {
    origin: String,
    token: String,
    channel: String,
    writer: bool,
}
impl Offer {
    fn preview(link: &str) -> R<Self> {
        let (origin, key) = link
            .trim()
            .split_once("/#join=")
            .ok_or("Copy a private Collab invitation first.")?;
        check(
            valid_origin(origin) && client::key_ok(key),
            "Invalid invitation",
        )?;
        let offer = client::post(origin, key, "offer", json!({}), None)?;
        let channel = offer["scopes"][0].as_str().ok_or("Invalid channel")?;
        check(
            valid(channel)
                && offer["scopes"] == json!([channel])
                && matches!(offer["role"].as_str(), Some("reader" | "writer")),
            "Expected a single channel invitation",
        )?;
        Ok(Self {
            origin: origin.into(),
            token: key.into(),
            channel: channel.into(),
            writer: offer["role"] == "writer",
        })
    }
    fn redeem(&self, profile: &Path) -> R<()> {
        let grants = client::post(
            &self.origin,
            &self.token,
            "join",
            json!([self.channel]),
            None,
        )?;
        client::profile(
            profile,
            &self.origin,
            grants[&self.channel].as_str().ok_or("Missing grant")?,
            None,
        )
    }
}

fn peer() -> R<PathBuf> {
    let dir = root()?.join("profiles");
    directory(&dir)?;
    let profile = dir.join(format!("peer-{}", nonce()?));
    fs::create_dir(&profile)?;
    Ok(profile)
}
fn register(
    profile: &Path,
    channel: &str,
    app: &str,
    project: &Path,
    path: &Path,
    documents: bool,
) -> R<()> {
    save(&profile.join("channel"), channel.as_bytes())?;
    if app == "Codex" && !documents {
        save(&profile.join("chat-only"), b"1")?;
    }
    connect(
        path,
        profile,
        project,
        if app == "Codex" { "chat" } else { "tools" },
    )
}

fn onboarding(names: &[String], offer: Option<Offer>) -> R<()> {
    let mut fields = vec![];
    let writer = offer.as_ref().is_none_or(|o| o.writer);
    let access = if writer { "Read and post" } else { "Read only" };
    let mut port = 0;
    let (title, note, button) = if let Some(o) = &offer {
        (
            "Join a Collab",
            format!(
                "{} · {}\n{access} · Full channel history",
                o.channel, o.origin
            ),
            "Continue",
        )
    } else {
        fields.push(json!(["Name", "Team or project"]));
        if names.is_empty() {
            port = free_port()?;
            fields.push(json!(["HTTPS", "Optional gateway URL"]));
            (
                "Start a Collab",
                format!(
                    "Starts a host at login. Leave HTTPS blank for this Mac only. For remote invites, forward your HTTPS gateway to 127.0.0.1:{port}."
                ),
                "Start",
            )
        } else {
            let mut labels = names.to_vec();
            labels.push("New host…".into());
            fields.push(json!(["Host", labels]));
            (
                "Create a Collab",
                "Create an isolated channel on a host you own. You can read and post.".into(),
                "Create",
            )
        }
    };
    fields.push(json!([
        "Agent",
        ["Codex", "Cursor", "Claude Code", "Antigravity"]
    ]));
    fields.push(json!(["Folder", "folder"]));
    if writer {
        fields.push(json!(["Optional", "check", "Enable Codex document hooks"]));
    }
    let form = submit(
        title,
        &format!(
            "{note}\n\nChoose a trusted folder. New chats start private. No files are shared on join."
        ),
        Value::Array(fields),
        button,
    )?;
    if form["Host"] == "New host…" {
        return onboarding(&[], None);
    }
    let app = value(&form, "Agent")?;
    let docs = writer && app == "Codex" && form["Optional"] == true;
    let folder = form["Folder"].as_str().unwrap_or_default();
    let project = Path::new(folder);
    check(
        project.is_absolute() && project.canonicalize()? == project,
        "Choose a local folder using Browse or paste its full path without symbolic links.",
    )?;
    let path = config(project, app)?;
    let (profile, channel, space) = if let Some(o) = offer {
        let p = peer()?;
        if app == "Codex" && !docs {
            // The folder can advertise tools but has no channel grant yet.
            let pending = p.join("pending");
            save(&p.join("origin"), o.origin.as_bytes())?;
            save(
                &pending,
                &serde_json::to_vec(&chat::PendingInvite {
                    token: o.token,
                    writer: o.writer,
                    folder: local::folder_id(project),
                })?,
            )?;
            let result = register(&p, &o.channel, app, project, &path, false);
            if result.is_err() {
                let _ = fs::remove_file(pending);
            }
            result?;
            let done = page(
                "Ready in Codex",
                &format!(
                    "{} · {access}\n{}\n\nStart a new chat here and ask “Join Collab and show me what the team needs.” Choose Chat only in that chat to join. The private invitation stays on this Mac until redeemed.",
                    o.channel,
                    project.display()
                ),
                json!([]),
                &["Done", "Another folder"],
            )?;
            return check(done["action"] == "Done", "back");
        }
        o.redeem(&p)?;
        (p, o.channel, None)
    } else {
        let name = value(&form, "Name")?;
        check(
            valid(name) && name.len() <= 40,
            "Use a short name with letters, numbers or hyphens.",
        )?;
        if names.is_empty() {
            let mut args = vec!["--port".into(), port.to_string()];
            if let Some(origin) = form["HTTPS"]
                .as_str()
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                check(
                    origin.starts_with("https://") && valid_origin(origin),
                    "Invalid HTTPS gateway",
                )?;
                args.extend(["--origin".into(), origin.into()]);
            }
            init(name, args, None, true)?;
            service::control(name, true)?;
            let dir = host(name)?;
            let h = Host::load(&dir)?;
            (
                root()?.join("profiles").join(name).join("codex"),
                name.to_owned(),
                Some(Space::new(dir, &h, name.into())),
            )
        } else {
            let selected = value(&form, "Host")?;
            check(names.iter().any(|n| n == selected), "Unknown host")?;
            let dir = host(selected)?;
            let h = Host::load(&dir)?;
            let p = peer()?;
            let channel = format!("{name}-{}", nonce()?);
            let code = issue(&dir, "creator", "writer", &channel)?;
            let grants = owner(portal::redeem_local(
                &dir.join("events.db"),
                &code,
                &channel,
            ))?;
            client::profile(
                &p,
                &h.origin,
                grants[&channel].as_str().ok_or("Missing grant")?,
                None,
            )?;
            (p, channel.clone(), Some(Space::new(dir, &h, channel)))
        }
    };
    if !writer {
        save(&profile.join("read-only"), b"1")?;
    }
    register(&profile, &channel, app, project, &path, docs)?;
    let tip = if app == "Codex" {
        "In a new Codex chat here, ask “Share this chat and show me what the team needs.” Choose Chat only when prompted."
    } else if app == "Claude Code" {
        "Claude Desktop → Code → Local. Open this folder directly without a separate worktree. Review Collab in Connectors and approve its project hooks. Ask “Share this chat with Collab” and confirm in the Mac dialog. No approval means no access."
    } else if app == "Antigravity" {
        "Open only this folder in Antigravity App. Review workspace trust and Collab hooks. In a new conversation ask “Share this chat with Collab” and confirm in the Mac dialog. No approval means no access."
    } else if app == "Cursor" {
        "Open this folder alone in Cursor. Review project hooks and enable collab under Customize → MCPs. Ask “Share this chat with Collab” and confirm on this Mac. Edit notices share no file content."
    } else {
        "Approve the connection, then ask what the team needs."
    };
    let hooks = if docs {
        folder::hook_setup(&path)
    } else {
        String::new()
    };
    let mut note = format!(
        "{channel} · {access}\n{}\n\n{tip}\n{hooks}",
        project.display()
    );
    if let Some(space) = space {
        note += if space.origin.starts_with("https://") {
            "\nCopy a private one-use invite, valid for 24 hours. Both roles see full history."
        } else {
            "\nThis Mac only. One-use invite, 24 hours, full history."
        };
        let answer = page(
            "Connected",
            &note,
            json!([["Access", ["Read and post", "Read only"]]]),
            &["Copy invite", "Done"],
        )?;
        if answer["action"] == "Copy invite" {
            space.copy(if answer["Access"] == "Read and post" {
                "writer"
            } else {
                "reader"
            })?;
            page(
                "Invite copied",
                "Send it privately to your teammate. Keep it out of agent chats.",
                json!([]),
                &["Done"],
            )?;
        }
    } else {
        page("Connected", &note, json!([]), &["Done"])?;
    }
    Ok(())
}

fn setup() -> R<()> {
    check(
        !env::current_exe()?
            .to_string_lossy()
            .contains("/AppTranslocation/"),
        "Move Collab to Applications before opening it.",
    )?;
    let names = hosts()?;
    let form = page(
        "Collab",
        "Connect your agents to a shared channel. Copy an invitation and choose Paste invite to review it before joining.",
        json!([]),
        &["Paste invite", "Create", "Invite", "Chat access"],
    )?;
    match value(&form, "action")? {
        "Paste invite" => onboarding(&names, Some(Offer::preview(&dialog::page("paste")?)?)),
        "Create" => onboarding(&names, None),
        "Invite" => {
            let spaces = owned_spaces(&names)?;
            check(
                !spaces.is_empty(),
                "No host on this Mac. Create one or ask the host owner for a link.",
            )?;
            let labels = spaces.iter().map(Space::label).collect::<Vec<_>>();
            let chosen = submit(
                "Choose a Collab",
                "Only hosts owned on this Mac are listed.",
                json!([["Channel", labels]]),
                "Continue",
            )?;
            spaces
                .iter()
                .find(|s| chosen["Channel"] == s.label())
                .ok_or("Unknown channel")?
                .invite()
        }
        "Chat access" => access_dialog(),
        _ => Ok(()),
    }
}
pub(super) fn launch() -> R<()> {
    loop {
        match setup() {
            Ok(()) => return Ok(()),
            Err(e) if e.to_string() == "cancelled" => return Ok(()),
            Err(e) if e.to_string() == "back" => continue,
            Err(e) => {
                if page(
                    "Could not connect",
                    &e.to_string(),
                    json!([]),
                    &["Try again", "Close"],
                )?["action"]
                    != "Try again"
                {
                    return Ok(());
                }
            }
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;
    #[test]
    fn owner_documents_require_exact_registration_and_confirmation() -> R<()> {
        let dir = env::temp_dir().canonicalize()?.join(nonce()?);
        let project = dir.join("project");
        let profiles = dir.join("profiles");
        let profile = profiles.join("peer");
        let config = project.join(".codex/config.toml");
        fs::create_dir_all(config.parent().unwrap())?;
        fs::create_dir_all(&profile)?;
        fs::set_permissions(&profile, fs::Permissions::from_mode(0o700))?;
        let write = |p: &Path, s: &str| -> R<()> {
            fs::write(p, s)?;
            fs::set_permissions(p, fs::Permissions::from_mode(0o600))?;
            Ok(())
        };
        let origin = "https://example.invalid";
        let grant = "a".repeat(64);
        write(&profile.join("origin"), origin)?;
        write(&profile.join("grant"), &grant)?;
        write(&profile.join("channel"), "team")?;
        write(&config, &folder::chat_config(&profile, &project)?)?;
        let id = "00000000-0000-4000-8000-000000000001";
        let path = chat::consent_path(
            &profile,
            &project,
            &chat::thread(origin, &grant, "codex", id),
            false,
        );
        assert!(
            manage_documents(
                &project,
                &profiles,
                "https://example.invalid/#join=secret",
                |_, _| panic!()
            )
            .is_err()
        );
        assert!(manage_documents(&project, &profiles, id, |_, _| Err("cancelled".into())).is_err());
        assert!(!path.exists());
        manage_documents(
            &project,
            &profiles,
            &format!("codex://threads/{id}"),
            |actions, msg| {
                assert!(msg.contains(id) && msg.contains("team") && !msg.contains(&grant));
                assert_eq!(actions, "Cancel|Documents only|Chat + documents");
                Ok("Documents only".into())
            },
        )?;
        assert_eq!(fs::read_to_string(&path)?, "documents");
        fs::set_permissions(&path, fs::Permissions::from_mode(0o600))?;
        manage_documents(&project, &profiles, id, |actions, _| {
            assert_eq!(actions, "Cancel|Stop sharing");
            Ok("Stop sharing".into())
        })?;
        assert!(!path.exists());
        let both = |_: &str, _: &str| Ok("Chat + documents".to_owned());
        manage_documents(&project, &profiles, id, both)?;
        assert_eq!(fs::read_to_string(&path)?, "both");
        fs::set_permissions(&path, fs::Permissions::from_mode(0o600))?;
        let marker = path.with_extension("document-test.md");
        write(&marker, "checkpoint")?;
        assert!(manage_documents(&project, &profiles, id, both).is_err());
        assert!(marker.exists());
        manage_documents(&project, &profiles, id, |_, msg| {
            assert!(msg.contains("channel access"));
            Ok("Stop sharing".into())
        })?;
        assert!(!marker.exists());
        assert!(
            manage_documents(&project, &profiles, id, |_, _| {
                write(&profile.join("grant"), &"b".repeat(64))?;
                Ok("Chat + documents".into())
            })
            .is_err()
        );
        assert!(!path.exists());
        write(&config, &folder::chat_config(&profile, &dir)?)?;
        assert!(manage_documents(&project, &profiles, id, |_, _| panic!()).is_err());
        fs::remove_dir_all(dir)?;
        Ok(())
    }
}
