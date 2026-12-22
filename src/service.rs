use super::*;
use rusqlite::{Connection, OpenFlags};
use std::process::Command;

fn open(p: &Path) -> R<Connection> {
    private(p)?;
    let c = Connection::open_with_flags(p, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    c.busy_timeout(Duration::from_secs(3))?;
    Ok(c)
}
pub(super) fn verify(p: &Path) -> R<()> {
    let db = open(p)?;
    let integrity: String = db.query_row("PRAGMA integrity_check", [], |r| r.get(0))?;
    let schema: i64 = db.query_row("PRAGMA user_version", [], |r| r.get(0))?;
    check(
        integrity == "ok" && (0..=2).contains(&schema),
        "database failed integrity or version check",
    )?;
    let orphan: i64 = db.query_row(
        "SELECT count(*) FROM access a LEFT JOIN member m USING(scope,actor)
      WHERE m.actor IS NULL OR m.role='revoked'",
        [],
        |r| r.get(0),
    )?;
    check(orphan == 0, "grant inconsistency")?;
    Ok(())
}
pub(super) fn snapshot(src: &Path, dest: &Path) -> R<()> {
    check(!dest.exists(), "destination already exists")?;
    let source = open(src)?;
    let tmp = dest.with_extension(format!("{}.partial", nonce()?));
    File::create_new(&tmp)?;
    source.backup(
        rusqlite::MAIN_DB,
        &tmp,
        None::<fn(rusqlite::backup::Progress)>,
    )?;
    let db = Connection::open(&tmp)?;
    db.execute_batch("PRAGMA wal_checkpoint(TRUNCATE); PRAGMA journal_mode=DELETE;")?;
    drop(db);
    verify(&tmp)?;
    File::open(&tmp)?.sync_all()?;
    fs::hard_link(&tmp, dest)?;
    fs::remove_file(&tmp)?;
    File::open(
        dest.parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or(Path::new(".")),
    )?
    .sync_all()?;
    Ok(())
}
fn exec(cmd: &mut Command) -> R<()> {
    check(
        cmd.status()?.success(),
        "service manager failed. Use collab serve NAME for foreground operation",
    )
}
#[cfg(target_os = "macos")]
fn register(name: &str, start: bool) -> R<()> {
    let home = PathBuf::from(env::var_os("HOME").ok_or("missing HOME")?);
    let label = format!("org.collabcore.{name}");
    let domain = format!("gui/{}", unsafe { libc::geteuid() });
    let path = home
        .join("Library/LaunchAgents")
        .join(format!("{label}.plist"));
    let mut cmd = Command::new("/bin/launchctl");

    let exe = env::current_exe()?
        .to_str()
        .ok_or("invalid path")?
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;");
    let env_home = home
        .to_str()
        .ok_or("invalid path")?
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;");
    let spec = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<plist version="1.0"><dict>
<key>Label</key><string>{label}</string>
<key>ProgramArguments</key><array><string>{exe}</string><string>serve</string><string>{name}</string></array>
<key>EnvironmentVariables</key><dict><key>HOME</key><string>{env_home}</string></dict>
<key>KeepAlive</key><true/><key>RunAtLoad</key><true/>
<key>Umask</key><integer>63</integer>
<key>ThrottleInterval</key><integer>5</integer>
</dict></plist>"#
    );
    if !start {
        check(
            read(&path)? == spec,
            "service file differs. Stop with the installed version",
        )?;
        exec(cmd.args(["bootout", &format!("{domain}/{label}")]))?;
        fs::remove_file(path)?;
        return Ok(());
    }
    fs::create_dir_all(path.parent().unwrap())?;
    if path.exists() {
        check(
            read(&path)? == spec,
            "service file differs. Review before replacing",
        )?
    } else {
        save(&path, spec.as_bytes())?;
    }
    exec(cmd.args(["bootstrap", &domain]).arg(path))
}
#[cfg(target_os = "linux")]
fn register(name: &str, start: bool) -> R<()> {
    let label = format!("collab-{name}.service");
    let mut cmd = Command::new("systemctl");
    cmd.arg("--user");

    let exe = env::current_exe()?;
    let bin = exe.to_str().ok_or("invalid path")?;
    check(
        bin.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"/._- ".contains(&b)),
        "unsupported systemd path",
    )?;
    let dir =
        PathBuf::from(env::var_os("HOME").ok_or("missing HOME")?).join(".config/systemd/user");
    fs::create_dir_all(&dir)?;
    let path = dir.join(&label);
    let spec = format!(
        "[Unit]\nDescription=Collab Core {name}\n[Service]\nExecStart=\"{bin}\" serve {name}\nRestart=on-failure\nRestartSec=5\nNoNewPrivileges=yes\nUMask=0077\nLimitNOFILE=512\nTasksMax=160\nMemoryMax=256M\n[Install]\nWantedBy=default.target\n"
    );
    if !start {
        check(
            read(&path)? == spec,
            "service file differs. Stop with the installed version",
        )?;
        exec(cmd.args(["disable", "--now", &label]))?;
        fs::remove_file(path)?;
        return Ok(());
    }
    if path.exists() {
        check(
            read(&path)? == spec,
            "service file differs. Review before replacing",
        )?
    } else {
        save(&path, spec.as_bytes())?;
    }
    exec(Command::new("systemctl").args(["--user", "daemon-reload"]))?;
    exec(cmd.args(["enable", "--now", &label]))
}
pub(super) fn control(name: &str, start: bool) -> R<()> {
    let dir = host(name)?;
    let h = Host::load(&dir)?;
    if start {
        let probe = std::net::TcpListener::bind(("127.0.0.1", h.port))?;
        drop(probe)
    }
    register(name, start)?;
    if start {
        for _ in 0..100 {
            let held = File::open(dir.join("server.lock")).is_ok_and(|f| f.try_lock().is_err());
            if held && std::net::TcpStream::connect(("127.0.0.1", h.port)).is_ok() {
                println!("{name} running on {}", h.origin);
                return Ok(());
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        return Err("server did not start".into());
    }
    Ok(())
}
