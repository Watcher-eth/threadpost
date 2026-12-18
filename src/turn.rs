//! Experimental isolated answer to a single already-shared event.
//! The parent alone holds the grant. The local model endpoint owns provider auth.
use super::*;
use std::process::{Command, Stdio};

struct Scratch(PathBuf);
impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

pub(super) fn answer(profile: &Path, args: &[String]) -> R<()> {
    let [id, provider, executable, port] = args else {
        return Err("answer EVENT codex|claude ABSOLUTE_CLI_PATH LOCAL_MODEL_PORT".into());
    };
    let id: i64 = id.parse()?;
    let port: u16 = port.parse()?;
    check(
        id > 0 && port >= 1024 && Path::new(executable).is_absolute(),
        "invalid turn",
    )?;
    let exe = fs::canonicalize(executable)?;
    let codex = provider == "codex";
    check(codex || provider == "claude", "unknown provider")?;
    let page = client::invoke(profile, "query", json!({"id":id}))?;
    let event = &page["events"][0];
    check(
        event["id"] == id && event["kind"] != "activity",
        "missing shared work",
    )?;
    let brief = event["body"].as_str().ok_or("missing brief")?;
    let root = Path::new("/private/tmp").join(format!("collab-{}", nonce()?));
    fs::create_dir(&root)?;
    let _scratch = Scratch(root.clone());
    let tmp = root.join("tmp");
    fs::create_dir(&tmp)?;
    let cwd = root.join("work");
    fs::create_dir(&cwd)?;
    // No directory, config, credential or environment inherited from the project.
    let policy = include_str!("turn.sb").replace("{port}", &port.to_string());
    let mut cmd = Command::new("/usr/bin/sandbox-exec");
    cmd.env_clear()
        .current_dir(&cwd)
        .env("HOME", &root)
        .env("TMPDIR", &tmp)
        .env("CFFIXED_USER_HOME", &root)
        .env("PATH", "/usr/bin:/bin")
        .env("LANG", "en_US.UTF-8")
        .env("TERM", "dumb")
        .args([
            "-D",
            &format!("CLI={}", exe.display()),
            "-D",
            &format!("ROOT={}", root.display()),
            "-p",
            &policy,
        ])
        .arg(&exe)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    let url = format!("http://127.0.0.1:{port}");
    if codex {
        let endpoint = format!(
            "model_providers.shared={{name='shared',base_url='{url}/v1',wire_api='responses',request_max_retries=0,stream_max_retries=0}}"
        );
        cmd.env("CODEX_HOME", &root).args([
            "exec",
            "--ephemeral",
            "--ignore-user-config",
            "--skip-git-repo-check",
            "--sandbox",
            "read-only",
        ]);
        for feature in ["shell_tool", "memories", "plugins", "multi_agent"] {
            cmd.args(["--disable", feature]);
        }
        cmd.args([
            "-c",
            "web_search='disabled'",
            "-c",
            "model_provider='shared'",
            "-c",
            &endpoint,
            "-",
        ]);
    } else {
        cmd.env("CLAUDE_CONFIG_DIR", &root)
            .env("ANTHROPIC_BASE_URL", url)
            .env("ANTHROPIC_API_KEY", "local")
            .env("DISABLE_AUTOUPDATER", "1")
            .env("CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC", "1")
            .args([
                "-p",
                "--no-session-persistence",
                "--setting-sources",
                "user",
                "--strict-mcp-config",
                "--tools",
                "",
                "--output-format",
                "json",
            ]);
    }
    let mut child = cmd.spawn()?;
    let run = (|| -> R<Vec<u8>> {
        writeln!(
            child.stdin.take().unwrap(),
            "Answer this shared brief. Your answer goes directly to the channel. Include the useful result and any decision rationale. Omit runtime details.\n{brief}"
        )?;
        input(child.stdout.take().unwrap(), 65536)
    })();
    if run.is_err() {
        let _ = child.kill();
    }
    check(
        child.wait()?.success(),
        "provider failed, nothing published",
    )?;
    let bytes = run?;
    let result = if codex {
        String::from_utf8(bytes)?
    } else {
        #[derive(Deserialize)]
        struct Answer {
            subtype: String,
            is_error: bool,
            result: String,
        }
        let a: Answer = serde_json::from_slice(&bytes)?;
        check(!a.is_error && a.subtype == "success", "provider error")?;
        a.result
    };
    check(
        !result.trim().is_empty() && result.len() <= 8192,
        "empty or oversized answer",
    )?;
    let key = format!("thread.{provider}.{}", nonce()?);
    let receipt = client::invoke(
        profile,
        "publish",
        json!({"kind":"reply","key":key,"request":key,"refs":[id],"body":result}),
    )?;
    println!("{receipt}");
    Ok(())
}
