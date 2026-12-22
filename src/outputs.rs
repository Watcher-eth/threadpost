//! Only a dedicated, opt-in directory. Never recurse or follow a file link.
use super::*;
use std::collections::HashMap;
use std::os::{
    fd::{AsRawFd, FromRawFd},
    unix::fs::OpenOptionsExt,
};

const DIR: &str = "Collab Outputs";
pub(super) type Stamp = (u64, u64, i64, i64);
pub(super) fn stamp(m: &fs::Metadata) -> Stamp {
    (m.ino(), m.len(), m.ctime(), m.ctime_nsec())
}

pub(super) struct Outputs {
    dir: File,
    known: HashMap<String, Stamp>,
    pending: HashMap<String, Stamp>,
}

impl Outputs {
    pub fn open(thread: &str) -> R<Self> {
        let marker = Path::new(DIR).join(format!(".{thread}"));
        match fs::create_dir(DIR) {
            Ok(()) => {
                save(&Path::new(DIR).join(".gitignore"), b"*\n")?;
                save(&marker, b"")?;
            }
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {
                private(Path::new(DIR))?;
                private(&marker)?;
            }
            Err(e) => return Err(e.into()),
        }
        let dir = OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_NOFOLLOW | libc::O_DIRECTORY)
            .open(DIR)?;
        dir.try_lock()
            .map_err(|_| "Only one session can share this output folder")?;
        let mut out = Self {
            dir,
            known: HashMap::new(),
            pending: HashMap::new(),
        };
        // Baseline names and timestamps only. Never backfill previous work.
        out.known = out.list()?;
        Ok(out)
    }
    fn list(&self) -> R<HashMap<String, Stamp>> {
        let here = fs::symlink_metadata(DIR)?;
        let pinned = self.dir.metadata()?;
        check(
            here.is_dir()
                && here.ino() == pinned.ino()
                && here.dev() == pinned.dev()
                && here.mode() & 0o077 == 0,
            "Output folder changed",
        )?;
        let mut files = HashMap::new();
        for entry in fs::read_dir(DIR)? {
            let entry = entry?;
            let Ok(name) = entry.file_name().into_string() else {
                continue;
            };
            if !collab::output_name(&name) {
                continue;
            }
            let Ok(m) = entry.metadata() else { continue };
            if m.is_file()
                && m.nlink() == 1
                && m.uid() == here.uid()
                && (1..=49152).contains(&m.len())
            {
                check(files.len() < 128, "Too many shared outputs")?;
                files.insert(name, stamp(&m));
            }
        }
        Ok(files)
    }
    pub fn scan(&mut self, socket: &Path, thread: &str) -> R<()> {
        let files = self.list()?;
        self.known.retain(|name, _| files.contains_key(name));
        for (name, &version) in &files {
            if self.known.get(name) == Some(&version) || self.pending.get(name) != Some(&version) {
                continue;
            }
            if let Some(text) = text(&self.dir, name, version) {
                use sha2::{Digest, Sha256};
                let request = format!(
                    "{:x}",
                    Sha256::digest(format!("output/{thread}/{name}/{version:?}/{text}"))
                );
                client::socket(
                    socket,
                    "publish",
                    json!({"key":thread,"kind":"artifact","request":request,"file_name":name,"body":text}),
                )?;
            } else {
                eprintln!("Collab skipped an unreadable, changing or unsupported output.");
            }
            self.known.insert(name.clone(), version);
        }
        self.pending = files;
        Ok(())
    }
}

pub(super) fn text(dir: &File, name: &str, expected: Stamp) -> Option<String> {
    if !collab::output_name(name) {
        return None;
    }
    let c = std::ffi::CString::new(name).ok()?;
    // SAFETY: single validated basename, live directory descriptor, new owned fd.
    let fd = unsafe {
        libc::openat(
            dir.as_raw_fd(),
            c.as_ptr(),
            libc::O_RDONLY | libc::O_CLOEXEC | libc::O_NOFOLLOW | libc::O_NONBLOCK,
        )
    };
    if fd < 0 {
        return None;
    }
    let mut f = unsafe { File::from_raw_fd(fd) };
    let before = f.metadata().ok()?;
    if !before.is_file()
        || before.uid() != unsafe { libc::geteuid() }
        || before.nlink() != 1
        || !(1..=49152).contains(&before.len())
    {
        return None;
    }

    let valid = |f: &File| {
        f.metadata()
            .is_ok_and(|m| m.is_file() && m.nlink() == 1 && stamp(&m) == expected)
    };
    if !valid(&f) {
        return None;
    }
    let text = String::from_utf8(input(&mut f, 49152).ok()?).ok()?;
    if !valid(&f) || !collab::output_text(&text) {
        return None;
    }
    Some(text)
}
