//! Trusted runner only. Nothing observes the working tree, terminal or provider.
use super::*;
use sha2::{Digest, Sha256};
use std::os::{
    fd::AsRawFd,
    unix::{net::UnixStream, process::CommandExt},
};
use std::process::{Command, Stdio};

// A distinct bounded channel for an explicitly approved UTF-8 release. Discard
// normal stdout/stderr without ever reading them. A descendant holding the fd cannot stall us.
fn prepared(command: &[String]) -> Command {
    let mut child = Command::new(&command[0]);
    child
        .args(&command[1..])
        .env_clear()
        .env("PATH", "/usr/bin:/bin")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    child
}
fn execute(command: &[String], pin: &str) -> R<Option<String>> {
    let mut child = prepared(command);
    if pin.is_empty() {
        check(child.status()?.success(), "check failed")?;
        return Ok(None);
    }
    let (reader, writer) = UnixStream::pair()?;
    let fd = writer.as_raw_fd();
    // SAFETY: only async-signal-safe descriptor operations before exec.
    // The writer is kept alive across spawn, including when it already is fd 3.
    unsafe {
        child.pre_exec(move || {
            if libc::dup2(fd, 3) < 0 || libc::fcntl(3, libc::F_SETFD, 0) < 0 {
                return Err(io::Error::last_os_error());
            }
            Ok(())
        });
    }
    // A bounded release fits in the socket buffer. Never let a verbose child
    // deadlock the job or an inherited descriptor hold it open indefinitely.
    writer.set_nonblocking(true)?;
    reader.set_read_timeout(Some(Duration::from_millis(500)))?;
    let status = child.status()?;
    drop(writer);
    let bytes = input(reader, 8192)?;
    check(
        status.success() && !bytes.is_empty() && format!("{:x}", Sha256::digest(&bytes)) == pin,
        "failed or unapproved",
    )?;
    Ok(Some(
        String::from_utf8(bytes).map_err(|_| "release is not UTF-8")?,
    ))
}

pub(super) fn run(profile: &Path, args: Vec<String>) -> R<()> {
    let (opts, command) = args.split_at(args.iter().position(|v| v == "--").ok_or(HELP)?);
    let mut opts = opts.to_vec();
    let parent = option(&mut opts, "--ref")?
        .map(|s| s.parse::<i64>())
        .transpose()?;
    check(
        opts.len() == 1 && command.len() > 1 && parent.is_none_or(|v| v > 0),
        HELP,
    )?;
    let revision = opts[0].parse::<i64>()?;
    check(revision > 0, "invalid revision")?;
    let pin =
        read(&profile.join("source")).map_err(|_| "a dedicated source profile is required")?;
    let names = collab::reports::names(&pin);
    let commands: Vec<_> = command[1..].split(|arg| arg == "--next").collect();
    if let Some(labels) = &names {
        check(
            labels.len() == commands.len() && commands.iter().all(|c| !c.is_empty()),
            "expected one command per approved check separated by --next",
        )?;
    } else {
        check(pin.is_empty() || client::key_ok(&pin), "invalid approval")?;
    }
    let run = nonce()?;
    let emit = |kind: &str, body: &str, reference: Option<i64>| -> R<i64> {
        let event = json!({"kind":kind,"body":body,"request":format!("{run}.{kind}"),"revision":revision,"refs":reference.into_iter().collect::<Vec<_>>()});
        // Only retry the same immutable publication, never the command.
        let mut r = client::invoke(profile, "publish", event.clone());
        if r.is_err() {
            std::thread::sleep(Duration::from_millis(300));
            r = client::invoke(profile, "publish", event);
        }
        r?["id"].as_i64().ok_or_else(|| "missing receipt".into())
    };
    let start = emit("progress", "started", parent)?;
    let (passed, result) = if let Some(labels) = names {
        let results = commands
            .iter()
            .map(|cmd| prepared(cmd).status().map(|s| s.success()))
            .collect::<io::Result<Vec<_>>>();
        match results {
            Ok(bits) => (
                bits.iter().all(|&ok| ok),
                Ok(Some(collab::reports::render(&labels, &bits, revision))),
            ),
            Err(err) => (false, Err(err.into())),
        }
    } else {
        let result = execute(&command[1..], &pin);
        (result.is_ok(), result)
    };
    let check_id = emit("check", if passed { "pass" } else { "fail" }, Some(start))?;
    let artifact = match result.map_err(|_| "check failed or artifact did not match approval")? {
        Some(body) => Some(emit("artifact", &body, Some(check_id))?),
        None => None,
    };
    println!(
        "{}",
        json!({"revision":revision,"progress":start,"check":check_id,"artifact":artifact})
    );
    check(passed, "check failed")
}
