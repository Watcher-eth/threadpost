//! Finder entry point. All secrets stay out of process arguments.
use super::*;
use std::ffi::{CStr, CString, c_char};
use std::process::{Command, Stdio};
unsafe extern "C" {
    fn collab_dialog(buttons: *const c_char, message: *const c_char) -> *mut c_char;
}
fn dialog(kind: &str, message: &str) -> R<String> {
    let kind = CString::new(kind)?;
    let message = CString::new(message)?;
    // Both strings live through the synchronous call. The result is strdup-owned.
    unsafe {
        let p = collab_dialog(kind.as_ptr(), message.as_ptr());
        check(!p.is_null(), "cancelled")?;
        let answer = CStr::from_ptr(p).to_string_lossy().into_owned();
        libc::free(p.cast());
        Ok(answer)
    }
}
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
fn config(project: &Path, app: &str) -> R<PathBuf> {
    let rel = match app {
        "Codex" => ".codex/config.toml",
        "Cursor" => ".cursor/mcp.json",
        "Claude Code" => ".mcp.json",
        _ => return Err("unknown app".into()),
    };
    let path = project.join(rel);
    // A home-level config would connect unrelated conversations.
    let home = fs::canonicalize(env::var_os("HOME").ok_or("HOME missing")?)?;
    let meta = fs::symlink_metadata(project)?;
    check(
        meta.is_dir() && meta.uid() == unsafe { libc::geteuid() } && !home.starts_with(project),
        "Choose a dedicated local folder you own, outside your agent’s global settings.",
    )?;
    check(
        !path.parent().unwrap().is_symlink() && !path.is_symlink() && !path.try_exists()?,
        "This folder already has app settings or a symbolic link. No settings were replaced. See the project guide for manual setup.",
    )?;
    // Ordinary folders need no developer tools. Never fall back to ordinary
    // setup inside a checkout, including a worktree or broken .git link.
    for dir in project.ancestors() {
        let marker = dir.join(".git");
        if marker.is_symlink() || marker.try_exists()? {
            check(
                dir == project && !marker.is_symlink() && marker.is_dir(),
                "Choose the root of a regular Git checkout or a folder outside the repository.",
            )?;
            exclude_settings(project, rel)?;
            break;
        }
    }
    fs::create_dir_all(path.parent().unwrap())?;
    Ok(path)
}
fn exclude_settings(project: &Path, rel: &str) -> R<()> {
    let info = project.join(".git/info");
    let exclude = info.join("exclude");
    check(
        !info.is_symlink() && !exclude.is_symlink(),
        "Unsafe Git exclude path",
    )?;
    if exclude.try_exists()? {
        let m = fs::symlink_metadata(&exclude)?;
        check(
            m.is_file() && m.nlink() == 1 && m.uid() == unsafe { libc::geteuid() },
            "Unsafe Git exclude file",
        )?;
    }
    let git = |args: &[&str]| {
        Command::new("/usr/bin/git")
            .current_dir(project)
            .env_clear()
            .args(["-c", "core.fsmonitor=false"])
            .args(args)
            .arg(rel)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
    };
    check(
        git(&["ls-files", "--error-unmatch", "--"])?.code() == Some(1),
        "Project settings are tracked or Git is unavailable.",
    )?;
    if !git(&["check-ignore", "-q", "--"])?.success() {
        fs::create_dir_all(&info)?;
        let mut file = OpenOptions::new()
            .create(true)
            .append(true)
            .custom_flags(libc::O_NOFOLLOW)
            .open(exclude)?;
        writeln!(file, "\n/{rel}")?;
        check(
            git(&["check-ignore", "-q", "--"])?.success(),
            "Cannot keep project settings private.",
        )?;
    }
    Ok(())
}
use std::os::unix::fs::OpenOptionsExt;
fn connect(path: &Path, profile: &Path) -> R<()> {
    client::invoke(profile, "query", json!({"after":i64::MAX}))?;
    let command = env::current_exe()?;
    let args = json!(["--profile", profile, "desktop", "project"]);
    let data = if path.ends_with("config.toml") {
        format!(
            "[mcp_servers.collab]\ncommand = {}\nargs = {args}\n",
            json!(command)
        )
    } else {
        json!({"mcpServers":{"collab":{"command":command,"args":args}}}).to_string()
    };
    save(path, data.as_bytes())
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
    let (profile, path) = if mode == "Join" {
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
                "{origin}\n{channel} · {} · full history\nConnect {app} in {}? Adds local settings. Collab won’t upload folder contents.",
                offer["role"].as_str().unwrap(),
                project.display()
            ),
            "Join",
        )?;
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
        (p, path)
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
                "Start {name} at login and connect {app} as a writer in {}? Adds local settings. Collab won’t upload folder contents.",
                project.display()
            ),
            "Start",
        )?;
        let path = config(&project, &app)?;
        init(&name, args, None, true)?;
        service::control(&name, true)?;
        (root()?.join("profiles").join(name).join("codex"), path)
    };
    connect(&path, &profile).map_err(|e| {
        format!(
            "{e}\nProfile saved in {}. Reuse it for manual setup.",
            profile.display()
        )
    })?;
    let tip = match app.as_str() {
        "Cursor" => "Enable collab in Cursor Settings → Tools & MCPs.",
        "Codex" => "Trust this folder and open a fresh chat.",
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

    #[test]
    fn folder_settings_stay_local() -> R<()> {
        let home = fs::canonicalize(env::var_os("HOME").unwrap())?;
        assert!(config(&home, "Codex").is_err());
        let folder = fs::canonicalize(env::temp_dir())?.join(nonce()?);
        fs::create_dir(&folder)?;
        let path = config(&folder, "Codex")?;
        assert_eq!(path, folder.join(".codex/config.toml"));
        assert!(!folder.join(".git").exists());
        save(&path, b"existing")?;
        assert!(config(&folder, "Codex").is_err());
        assert_eq!(fs::read(path)?, b"existing");
        symlink(folder.join(".codex"), folder.join(".cursor"))?;
        assert!(config(&folder, "Cursor").is_err());

        // Unsupported repository layouts must not bypass Git protection.
        fs::write(folder.join(".git"), "gitdir: elsewhere")?;
        assert!(config(&folder, "Claude Code").is_err());
        assert!(config(&folder.join(".codex"), "Claude Code").is_err());
        fs::remove_dir_all(folder)?;
        Ok(())
    }
}
