//! One folder-bound desktop connection shared by Finder and the CLI.
use super::*;
use std::os::unix::fs::OpenOptionsExt;
use std::process::{Command, Stdio};

pub(super) const HOOK_SETUP: &str = "For document sharing, open Settings → Hooks → From Projects and select this folder. Click Reload hooks. Review and click Trust for Collab PreToolUse, PostToolUse and Stop, then reload to check for pending reviews. In Review hooks, select only these three and click Allow selected.";

pub(super) struct Target {
    project: PathBuf,
    path: PathBuf,
}
impl Target {
    pub(super) fn prepare(app: &str) -> R<Self> {
        check(
            app != "codex" || cfg!(target_os = "macos"),
            "Codex desktop chat approval requires macOS. Omit --app for a private CLI profile and use the isolated session adapter.",
        )?;
        let project = env::current_dir()?.canonicalize()?;
        let name = match app {
            "codex" => "Codex",
            "cursor" => "Cursor",
            "claude" => "Claude Code",
            _ => return Err("choose codex, cursor or claude".into()),
        };
        let path = config(&project, name)?;
        Ok(Self { project, path })
    }
    pub(super) fn attach(self, profile: &Path) -> R<()> {
        let mode = if self.path.ends_with("config.toml") {
            "chat"
        } else {
            "tools"
        };
        connect(&self.path, profile, &self.project, mode).map_err(|e| {
            format!(
                "{e}. Profile saved in {}. Reuse it with --profile DIR connect APP.",
                profile.display()
            )
        })?;
        println!(
            "Read verified. Folder settings saved in {}. Approve the connection and open a fresh chat.",
            self.path.display()
        );
        if mode == "chat" {
            println!(
                "Chats start private. Ask Codex to share this chat and approve in Codex Desktop. {HOOK_SETUP}"
            );
        }
        Ok(())
    }
}

pub(super) fn config(project: &Path, app: &str) -> R<PathBuf> {
    let rel = match app {
        "Codex" => ".codex/config.toml",
        "Cursor" => ".cursor/mcp.json",
        "Claude Code" => ".mcp.json",
        _ => return Err("unknown app".into()),
    };
    let path = project.join(rel);
    let home = fs::canonicalize(env::var_os("HOME").ok_or("HOME missing")?)?;
    let storage = home.join(".local/share/collab-core");
    let storage = if storage.try_exists()? {
        storage.canonicalize()?
    } else {
        storage
    };
    check(
        !storage.starts_with(project) && !project.starts_with(&storage),
        "Choose a folder separate from private Collab storage",
    )?;
    // A home-level config would connect unrelated conversations.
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
    let parent = fs::symlink_metadata(path.parent().unwrap())?;
    check(
        parent.is_dir() && parent.uid() == meta.uid() && parent.mode() & 0o022 == 0,
        "Unsafe settings directory",
    )?;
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

fn codex_config(command: &Path, args: Value) -> String {
    format!(
        "[mcp_servers.collab]\ncommand = {}\nargs = {args}\n",
        json!(command)
    )
}

pub(super) fn chat_config(profile: &Path, project: &Path) -> R<String> {
    let id = local::folder_id(project);
    let mut data = codex_config(
        &env::current_exe()?,
        json!(["--profile", profile, "chat", id]),
    );
    #[cfg(target_os = "macos")]
    {
        data += "tool_timeout_sec = 195\n";
        data += &desktop::hooks(profile, &id)?;
    }
    Ok(data)
}

pub(super) fn connect(path: &Path, profile: &Path, project: &Path, mode: &str) -> R<()> {
    private(profile)?;
    let profile = profile.canonicalize()?;
    check(
        !profile.starts_with(project),
        "Keep the profile outside the project",
    )?;
    client::invoke(&profile, "query", json!({"after":i64::MAX}))?;
    let data = if mode == "chat" {
        check(
            path.ends_with("config.toml"),
            "Private chat mode requires Codex",
        )?;
        chat_config(&profile, project)?
    } else {
        let command = env::current_exe()?;
        let args = json!([
            "--profile",
            profile,
            mode,
            nonce()?,
            local::folder_id(project)
        ]);
        if path.ends_with("config.toml") {
            codex_config(&command, args)
        } else {
            json!({"mcpServers":{"collab":{"command":command,"args":args}}}).to_string()
        }
    };
    check(
        path.parent().unwrap().canonicalize()? == path.parent().unwrap(),
        "Settings directory changed",
    )?;
    save(path, data.as_bytes())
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
