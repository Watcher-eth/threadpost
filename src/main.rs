use collab::{Error, Store, mcp};
use std::{
    io::{self, BufReader, Read},
    path::Path,
};
fn execute(args: &[String]) -> Result<(), Error> {
    #[cfg(feature = "portal")]
    if let [mode, db, action, origin] = args
        && mode == "portal"
    {
        return collab::portal::run(db, action, origin);
    }
    let [mode, db, scope, actor, rest @ ..] = args else {
        return Err(Error::Invalid);
    };
    let store = Store::open(Path::new(db))?;
    match (mode.as_str(), rest) {
        ("grant", [role]) => store.grant(scope, actor, role),
        ("call", [tool]) => {
            let mut buf = Vec::new();
            io::stdin()
                .take(65537)
                .read_to_end(&mut buf)
                .map_err(|_| Error::Invalid)?;
            if buf.len() > 65536 {
                return Err(Error::Invalid);
            }
            let result = store.bind(scope, actor)?.call(
                tool,
                serde_json::from_slice(&buf).map_err(|_| Error::Invalid)?,
            )?;
            println!("{result}");
            Ok(())
        }
        ("mcp", []) => mcp::serve(
            store.bind(scope, actor)?,
            io::stdin().lock(),
            io::stdout().lock(),
        )
        .map_err(|_| Error::Storage),
        #[cfg(unix)]
        ("listen", [socket]) => {
            use std::os::unix::{fs::PermissionsExt, net::UnixListener};
            let session = store.bind(scope, actor)?;
            let path = Path::new(socket);
            let parent = path.parent().ok_or(Error::Invalid)?;
            if std::fs::metadata(parent)
                .map_err(|_| Error::Invalid)?
                .permissions()
                .mode()
                & 0o077
                != 0
            {
                return Err(Error::Denied);
            }
            let listener = UnixListener::bind(path).map_err(|_| Error::Storage)?;
            let (stream, _) = listener.accept().map_err(|_| Error::Storage)?;
            std::fs::remove_file(path).map_err(|_| Error::Storage)?;
            drop(listener);
            mcp::serve(session, BufReader::new(&stream), &stream).map_err(|_| Error::Storage)
        }
        _ => Err(Error::Invalid),
    }
}
#[cfg(feature = "portal")]
mod native;
fn main() {
    // All process-created database, credential and checkpoint files are owner-only.
    unsafe {
        libc::umask(0o077);
    }
    #[cfg(feature = "portal")]
    if !matches!(
        std::env::args().nth(1).as_deref(),
        Some("portal" | "grant" | "listen" | "call" | "mcp")
    ) {
        if let Err(e) = native::run(std::env::args().skip(1).collect()) {
            eprintln!("collab: {e}");
            std::process::exit(1)
        }
        return;
    }
    if let Err(e) = execute(&std::env::args().skip(1).collect::<Vec<_>>()) {
        eprintln!("{}", e.code());
        std::process::exit(1)
    }
}
