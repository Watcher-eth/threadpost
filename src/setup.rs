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
fn setup() -> R<()> {
    check(
        !env::current_exe()?
            .to_string_lossy()
            .contains("/AppTranslocation/"),
        "Move Collab to Applications before opening it.",
    )?;
    let mode = dialog(
        "Join|Start|Invite|Cancel",
        "Join a channel, start a host or invite a teammate.",
    )?;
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
    let tip = match app.as_str() {
        "Cursor" => "Enable collab in Cursor Settings → Tools & MCPs.",
        "Codex" => {
            "In Settings → Hooks review Collab PreToolUse, PostToolUse and Stop. Share a chat or just its documents. Choose Remember to reconnect. After the first edit, ask Codex to check Collab delivery status. Leave the chat to revoke."
        }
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
