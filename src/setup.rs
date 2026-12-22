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
fn confirm_action(msg: &str, action: &str) -> R<()> {
    dialog(&format!("{action}|Cancel"), msg)?;
    Ok(())
}
fn field(msg: &str) -> R<String> {
    dialog("text", msg)
}
fn target() -> R<(PathBuf, String)> {
    let app = dialog(
        "Codex|Cursor|Claude Code|Cancel",
        "Which agent app do you use? Claude Code is experimental.",
    )?;
    let path = dialog(
        "folder",
        "Choose or create a trusted local folder for this channel. Avoid shared or synced folders.",
    )?;
    Ok((fs::canonicalize(path)?, app))
}
fn sharing(app: &str) -> R<&'static str> {
    if app == "Codex" {
        return Ok("chat");
    }
    Ok(match dialog(
        "Tools only|Share workspace|Include outputs|Cancel",
        "All folder chats can use channel tools. Writers can post and send read receipts. Share workspace announces presence. Include outputs also automatically shares new and edited .txt, .md and .csv files up to 48 KiB in Collab Outputs with everyone in the channel. Keep private data out.",
    )?.as_str(){
        "Include outputs"=>"outputs",
        "Share workspace"=>"workspace",
        _=>"tools",
    })
}

fn invite(name: &str) -> R<()> {
    let dir = host(name)?;
    let h = Host::load(&dir)?;
    let origin = h.invite_origin.as_ref().unwrap_or(&h.origin);
    let where_to = if origin.starts_with("https://") {
        "Remote HTTPS"
    } else {
        "This Mac only"
    };
    let label = field(&format!(
        "{where_to} · {}\nWho is this invite for? Use a short unique name.",
        h.channel
    ))?;
    let role = dialog(
        "Reader|Writer|Cancel",
        "Copy a single-use link valid for 24 hours? Both roles see full history. Writers can also post.",
    )?;
    let code = issue(&dir, &label, &role.to_lowercase(), &h.channel)?;
    let mut child = Command::new("/usr/bin/pbcopy")
        .stdin(Stdio::piped())
        .spawn()?;
    write!(child.stdin.take().unwrap(), "{origin}/#join={code}")?;
    check(child.wait()?.success(), "Could not copy the invite")?;
    say(&format!(
        "{where_to} · Private link copied. Send it directly to the intended recipient. Keep it out of agent chats."
    ))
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
    let mut line = Vec::new();
    for byte in Read::by_ref(&mut file).take(8192).bytes() {
        let byte = byte?;
        if byte == b'\n' {
            break;
        }
        line.push(byte);
    }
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
    confirm: impl FnOnce(&str, &str) -> R<()>,
) -> R<&'static str> {
    let id = input.strip_prefix("codex://threads/").unwrap_or(input);
    check(
        chat::uuid(id),
        "Paste the local Codex chat ID or codex://threads/ link",
    )?;
    let profile = registered_profile(project, profiles)?;
    let (origin, grant) = client::credentials(&profile)?;
    let channel = read(&profile.join("channel"))?;
    check(
        valid(&channel) && !profile.join("inline-documents").try_exists()?,
        "Requires a named channel with on-demand documents",
    )?;
    let key = chat::thread(&origin, &grant, "codex", id);
    let path = chat::consent_path(&profile, project, &key, false);
    let revoke = path.try_exists()?;
    if revoke {
        check(
            read(&path)? == "documents",
            "Use Leave chat to change an existing chat or combined permission",
        )?;
    }
    let details = format!(
        "Codex chat {id}\n{}\n{channel} at {origin}",
        project.display()
    );
    if revoke {
        confirm(
            &format!(
                "Stop future document sharing? Existing copies stay with channel members.\n{details}"
            ),
            "Stop sharing",
        )?;
    } else {
        confirm(
            &format!(
                "Remember document sharing for this chat on this Mac? New eligible text drafts and revisions from editor actions go to all channel members. No channel reads, manual posts or history. Use this screen again to stop.\n{details}"
            ),
            "Remember documents only",
        )?;
    }
    check(
        registered_profile(project, profiles)? == profile
            && client::credentials(&profile)? == (origin, grant)
            && read(&profile.join("channel"))? == channel
            && !profile.join("inline-documents").try_exists()?,
        "Connection changed. Review again.",
    )?;
    if revoke {
        check(read(&path)? == "documents", "Permission changed")?;
        fs::remove_file(path)?;
        Ok("Document permission removed.")
    } else {
        save(&path, b"documents")?;
        Ok(
            "Permission saved. The next editor action in that chat needs all three trusted hooks. Earlier work stays local.",
        )
    }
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
    say(manage_documents(
        &project,
        &profiles,
        &id,
        |msg, action| {
            let choice = dialog(&format!("Cancel|{action}"), msg)?;
            check(choice == action, "cancelled")
        },
    )?)
}

fn setup() -> R<()> {
    check(
        !env::current_exe()?
            .to_string_lossy()
            .contains("/AppTranslocation/"),
        "Move Collab to Applications before opening it.",
    )?;
    let mode = dialog(
        "Join|Start|Invite|Chat documents|Cancel",
        "Join, start a host or invite a teammate. Choose Chat documents to manage one Codex chat locally.",
    )?;
    if mode == "Chat documents" {
        return document_dialog();
    }
    if mode == "Invite" {
        return invite(&field("Name of the Collab hosted on this Mac")?);
    }
    let (project, app) = target()?;
    let scope = if app == "Codex" {
        "Each chat starts private."
    } else {
        "All chats in this folder can access the channel."
    };
    let (profile, path, announce) = if mode == "Join" {
        let text = dialog(
            "private",
            "Copy your private invite link, then click Paste invite. Collab reads the clipboard once and checks the offer with the host.",
        )?;
        let (origin, key) = text
            .trim()
            .split_once("/#join=")
            .ok_or("Invalid invitation")?;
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
        confirm_action(
            &format!(
                "{origin}\n{channel} · {} · full history\nConnect {app} in {}? Adds local settings. {scope}",
                offer["role"].as_str().unwrap(),
                project.display()
            ),
            "Join",
        )?;
        let announce = if offer["role"] == "writer" {
            sharing(&app)?
        } else if app == "Codex" {
            "chat"
        } else {
            "tools"
        };
        let path = config(&project, &app)?;
        let profiles = root()?.join("profiles");
        directory(&profiles)?;
        let p = profiles.join(format!("peer-{}", nonce()?));
        fs::create_dir(&p)?;
        let grant = client::post(origin, key, "join", json!([channel]), None)?;
        client::profile(
            &p,
            origin,
            grant[channel].as_str().ok_or("Missing grant")?,
            None,
        )?;
        save(&p.join("channel"), channel.as_bytes())?;
        (p, path, announce)
    } else {
        let name = field("Name your Collab. Use letters, numbers or hyphens.")?;
        check(valid(&name), "Invalid name")?;
        let port = free_port()?;
        let origin = field(&format!(
            "Leave blank for this Mac only. For remote invites enter an existing HTTPS gateway forwarding to 127.0.0.1:{port}."
        ))?;
        let mut args = vec!["--port".into(), port.to_string()];
        if !origin.is_empty() {
            check(
                origin.starts_with("https://") && valid_origin(&origin),
                "Invalid HTTPS address",
            )?;
            args.extend(["--origin".into(), origin]);
        }
        confirm_action(
            &format!(
                "Start {name} at login and connect {app} as a writer in {}? Adds local settings. {scope}",
                project.display()
            ),
            "Start",
        )?;
        let announce = sharing(&app)?;
        let path = config(&project, &app)?;
        init(&name, args, None, true)?;
        service::control(&name, true)?;
        (
            root()?.join("profiles").join(name).join("codex"),
            path,
            announce,
        )
    };
    connect(&path, &profile, &project, announce).map_err(|e| {
        format!(
            "{e}\nProfile saved in {}. Reuse it for manual setup.",
            profile.display()
        )
    })?;
    let codex_tip = format!(
        "{} Open a fresh chat. Choose Remember to reconnect. After the first edit, ask Codex to check Collab delivery status.",
        folder::HOOK_SETUP
    );
    let tip = match app.as_str() {
        "Cursor" => "Enable collab in Cursor Settings → Tools & MCPs.",
        "Codex" => &codex_tip,
        _ => "Review the folder connection in a local Code session.",
    };
    say(&format!(
        "Channel verified. Open {} in {app}. {tip} Open Collab again to invite someone from a host.",
        project.display()
    ))
}
pub(super) fn launch() -> R<()> {
    if let Err(e) = setup()
        && e.to_string() != "cancelled"
    {
        say(&e.to_string())?;
    }
    Ok(())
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
            |msg, action| {
                assert!(msg.contains(id) && msg.contains("team") && !msg.contains(&grant));
                assert_eq!(action, "Remember documents only");
                Ok(())
            },
        )?;
        assert_eq!(fs::read_to_string(&path)?, "documents");
        fs::set_permissions(&path, fs::Permissions::from_mode(0o600))?;
        manage_documents(&project, &profiles, id, |_, action| {
            assert_eq!(action, "Stop sharing");
            Ok(())
        })?;
        assert!(!path.exists());
        assert!(
            manage_documents(&project, &profiles, id, |_, _| write(
                &profile.join("grant"),
                &"b".repeat(64)
            ))
            .is_err()
        );
        assert!(!path.exists());
        write(&config, &folder::chat_config(&profile, &dir)?)?;
        assert!(manage_documents(&project, &profiles, id, |_, _| panic!()).is_err());
        fs::remove_dir_all(dir)?;
        Ok(())
    }
}
