//! Stable local authorization paths and opaque channel identities.
use super::*;
use sha2::{Digest, Sha256};
pub(super) fn uuid(s: &str) -> bool {
    s.len() == 36
        && s.bytes().enumerate().all(|(i, c)| {
            if matches!(i, 8 | 13 | 18 | 23) {
                c == b'-'
            } else {
                c.is_ascii_hexdigit()
            }
        })
}
pub(super) fn digest(s: String) -> String {
    format!("{:x}", Sha256::digest(s))
}

pub(super) fn consent_path(profile: &Path, project: &Path, key: &str, inline: bool) -> PathBuf {
    profile.join(format!(
        "consent-{}",
        digest(format!("{}/{key}/{inline}", local::folder_id(project)))
    ))
}

#[cfg(target_os = "macos")]
pub(super) fn forget_checkpoints(path: &Path) -> R<()> {
    let marker = path.with_extension("delivery");
    if marker.try_exists()? {
        fs::remove_file(marker)?;
    }
    let cursor = path.with_extension("inbox");
    if cursor.try_exists()? {
        fs::remove_file(cursor)?;
    }
    let prefix = format!("{}.document-", path.file_name().unwrap().to_string_lossy());
    for e in fs::read_dir(path.parent().unwrap())? {
        let e = e?;
        if e.file_name().to_string_lossy().starts_with(&prefix) {
            fs::remove_file(e.path())?;
        }
    }
    Ok(())
}

pub(super) fn thread(origin: &str, grant: &str, app: &str, id: &str) -> String {
    format!(
        "thread.{app}.{}",
        &digest(format!("chat/{origin}/{grant}/{app}/{id}"))[..24]
    )
}
