//! Public API projection for an explicitly shared TypeScript subtree.
//! Every string sent is a fixed token or a public declaration identifier.
use super::*;
use rustix::fs::{CWD, Dir, FileType, Mode, OFlags, openat};
use std::collections::{BTreeMap, BTreeSet};
use tree_sitter::{Node, Parser};

fn word<'a>(n: Node, src: &'a [u8]) -> Option<&'a str> {
    let s = n.utf8_text(src).ok()?;
    (s.len() <= 64
        && s.as_bytes().first()?.is_ascii_alphabetic()
        && s.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_'))
    .then_some(s)
}
fn children(n: Node) -> impl Iterator<Item = Node> {
    (0..n.named_child_count())
        .filter_map(move |i| n.named_child(i))
        .filter(|n| n.kind() != "comment")
}
fn ty(n: Node, src: &[u8], public: &BTreeSet<&str>, depth: u8) -> Value {
    if depth > 5 {
        return json!("unknown");
    }
    let inner = |c| ty(c, src, public, depth + 1);
    match n.kind() {
        "type_annotation" | "parenthesized_type" => {
            children(n).next().map(inner).unwrap_or(json!("unknown"))
        }
        "predefined_type" | "literal_type" => match n.utf8_text(src).unwrap_or_default() {
            "string" => json!("string"),
            "number" => json!("number"),
            "boolean" => json!("boolean"),
            "null" => json!("null"),
            "undefined" => json!("undefined"),
            "void" => json!("void"),
            "bigint" => json!("bigint"),
            _ => json!("unknown"),
        },
        "type_identifier" => match word(n, src).filter(|s| public.contains(s)) {
            Some(name) => json!({"ref":name}),
            None => json!("unknown"),
        },
        "generic_type" => match n.child_by_field_name("name").and_then(|v| word(v, src)) {
            Some(
                name @ ("Promise" | "Record" | "Array" | "ReadonlyArray" | "Partial" | "Readonly"),
            ) => {
                let args = n
                    .child_by_field_name("type_arguments")
                    .map(|a| children(a).take(2).map(inner).collect::<Vec<_>>());
                json!({"generic":name,"args":args})
            }
            _ => json!("unknown"),
        },
        "array_type" => json!({"array":children(n).next().map(inner)}),
        "tuple_type" => json!({"tuple":children(n).take(16).map(inner).collect::<Vec<_>>()}),
        "union_type" => {
            let mut types = vec![];
            for c in children(n).take(16) {
                let t = inner(c);
                if !types.contains(&t) {
                    types.push(t);
                }
            }
            json!({"union":types})
        }
        "object_type" | "interface_body" | "formal_parameters" => {
            let mut fields = json!({});
            for (position, member) in children(n).enumerate() {
                let (key, optional) = match member.kind() {
                    "property_signature" => (
                        "name",
                        member
                            .child_by_field_name("name")
                            .and_then(|n| n.next_sibling())
                            .is_some_and(|n| n.kind() == "?"),
                    ),
                    "required_parameter" => {
                        ("pattern", member.child_by_field_name("value").is_some())
                    }
                    "optional_parameter" => ("pattern", true),
                    _ => continue,
                };
                let Some(name) = member.child_by_field_name(key).and_then(|n| word(n, src)) else {
                    continue;
                };
                let t = member
                    .child_by_field_name("type")
                    .map(inner)
                    .unwrap_or(json!("unknown"));
                fields[name] = json!({"type":t,"optional":optional});
                if n.kind() == "formal_parameters" {
                    fields[name]["position"] = json!(position);
                }
            }
            fields
        }
        _ => json!("unknown"),
    }
}

fn project(parser: &mut Parser, src: &[u8]) -> Option<Value> {
    std::str::from_utf8(src).ok()?;
    let tree = parser.parse(src, None)?;
    let root = tree.root_node();
    if root.has_error() {
        return None;
    }
    let public: BTreeSet<_> = children(root)
        .filter(|n| n.kind() == "export_statement")
        .filter_map(|n| n.child_by_field_name("declaration"))
        .filter(|n| matches!(n.kind(), "type_alias_declaration" | "interface_declaration"))
        .filter_map(|n| word(n.child_by_field_name("name")?, src))
        .collect();
    let mut exports = json!({});
    for export in children(root).filter(|n| n.kind() == "export_statement") {
        let Some(decl) = export.child_by_field_name("declaration") else {
            continue;
        };
        let Some(name) = decl.child_by_field_name("name").and_then(|n| word(n, src)) else {
            continue;
        };
        let shape = |key: &str| {
            decl.child_by_field_name(key)
                .map(|n| ty(n, src, &public, 0))
                .unwrap_or(json!("unknown"))
        };
        let value = match decl.kind() {
            "interface_declaration" => json!({"interface":shape("body")}),
            "type_alias_declaration" => json!({"type":shape("value")}),
            "function_declaration" => {
                json!({"parameters":shape("parameters"),"returns":shape("return_type")})
            }
            _ => continue,
        };
        if exports.get(name).is_some() {
            return None;
        }
        exports[name] = value;
    }
    (!exports.as_object()?.is_empty() && exports.to_string().len() <= 7600).then_some(exports)
}

fn dir_flags() -> OFlags {
    OFlags::RDONLY | OFlags::DIRECTORY | OFlags::CLOEXEC | OFlags::NOFOLLOW
}

pub(super) struct Scope {
    root: File,
    path: String,
    parser: Parser,
    files: BTreeMap<PathBuf, Entry>,
}
struct Entry {
    id: String,
    stamp: (u64, u64, i64, i64, i64, i64),
    current: Option<Value>,
    sent: Option<Value>,
    settling: bool,
}
impl Scope {
    fn directory(path: &str) -> R<File> {
        // Resolve every component beneath the current working directory.
        let mut root = File::from(openat(CWD, ".", dir_flags(), Mode::empty())?);
        for part in path.split('/') {
            check(
                valid(part) && !skip(part),
                "choose a relative public contracts subtree, never the project root",
            )?;
            root = File::from(openat(&root, part, dir_flags(), Mode::empty())?);
        }
        check(
            root.metadata()?.uid() == unsafe { libc::geteuid() }
                && root.metadata()?.mode() & 0o022 == 0,
            "unsafe shared directory ownership or permissions",
        )?;
        Ok(root)
    }
    pub fn open(path: &str) -> R<Self> {
        let root = Self::directory(path)?;
        let mut parser = Parser::new();
        parser.set_language(&tree_sitter_typescript::LANGUAGE_TYPESCRIPT.into())?;
        Ok(Self {
            root,
            path: path.to_owned(),
            parser,
            files: BTreeMap::new(),
        })
    }
    fn verify_root(&self) -> R<()> {
        let now = Self::directory(&self.path)?.metadata()?;
        let original = self.root.metadata()?;
        check(
            (now.dev(), now.ino()) == (original.dev(), original.ino()),
            "shared directory replaced",
        )
    }
    pub fn scan(&mut self, flush: bool) -> R<Vec<Value>> {
        self.verify_root()?;
        let mut paths = BTreeMap::new();
        let mut budget = 4096;
        walk(&self.root, Path::new(""), 0, &mut paths, &mut budget)?;
        let mut updates = vec![];
        for (path, file) in paths.iter() {
            let m = file.metadata()?;
            let stamp = (
                m.ino(),
                m.len(),
                m.mtime(),
                m.mtime_nsec(),
                m.ctime(),
                m.ctime_nsec(),
            );
            check(
                m.nlink() == 1 && m.mode() & 0o022 == 0 && m.len() <= 256 * 1024,
                "shared source changed permissions",
            )?;
            if let Some(old) = self.files.get(path)
                && old.stamp == stamp
            {
                continue;
            }
            let bytes = input(file, 256 * 1024)?;
            let current = project(&mut self.parser, &bytes);
            let e = self.files.entry(path.clone()).or_insert(Entry {
                id: nonce()?,
                stamp,
                current: None,
                sent: None,
                settling: false,
            });
            e.stamp = stamp;
            e.current = current;
            e.settling = !flush;
        }
        for (path, e) in self.files.iter_mut() {
            if !paths.contains_key(path) {
                e.current = None;
            } else if std::mem::take(&mut e.settling) && !flush {
                continue;
            }
            if e.current != e.sent {
                updates.push(json!({"resource":e.id,"exports":e.current}));
                e.sent = e.current.clone();
            }
        }
        self.files.retain(|p, _| paths.contains_key(p));
        self.verify_root()?;
        Ok(updates)
    }
}
fn skip(s: &str) -> bool {
    s.starts_with('.')
        || s.starts_with('_')
        || s.split(['.', '-', '_']).any(|s| {
            matches!(
                s.to_ascii_lowercase().as_str(),
                "private"
                    | "secret"
                    | "secrets"
                    | "env"
                    | "credentials"
                    | "config"
                    | "local"
                    | "auth"
                    | "token"
                    | "tokens"
                    | "fixtures"
                    | "internal"
                    | "vendor"
                    | "dist"
                    | "build"
                    | "target"
                    | "test"
                    | "spec"
                    | "coverage"
                    | "generated"
                    | "key"
                    | "keys"
            )
        })
        || s.eq_ignore_ascii_case("node_modules")
}
fn walk(
    dir: &File,
    base: &Path,
    depth: u8,
    files: &mut BTreeMap<PathBuf, File>,
    budget: &mut usize,
) -> R<()> {
    for item in Dir::read_from(dir)? {
        let item = item?;
        let Ok(name) = item.file_name().to_str() else {
            continue;
        };
        if matches!(name, "." | "..") {
            continue;
        }
        *budget = budget.checked_sub(1).ok_or("shared directory too large")?;
        if skip(name) {
            continue;
        }

        match item.file_type() {
            FileType::Directory if depth < 6 => {
                let Ok(fd) = openat(dir, name, dir_flags(), Mode::empty()) else {
                    continue;
                };
                let sub = File::from(fd);
                let m = sub.metadata()?;
                if m.dev() == dir.metadata()?.dev()
                    && m.uid() == unsafe { libc::geteuid() }
                    && m.mode() & 0o022 == 0
                {
                    walk(&sub, &base.join(name), depth + 1, files, budget)?;
                }
            }
            FileType::RegularFile if name.ends_with(".ts") => {
                let Ok(fd) = openat(
                    dir,
                    name,
                    OFlags::RDONLY | OFlags::NONBLOCK | OFlags::NOFOLLOW | OFlags::CLOEXEC,
                    Mode::empty(),
                ) else {
                    continue;
                };
                let f = File::from(fd);
                let m = f.metadata()?;
                if m.is_file()
                    && m.uid() == unsafe { libc::geteuid() }
                    && m.nlink() == 1
                    && m.len() <= 256 * 1024
                    && m.mode() & 0o022 == 0
                {
                    check(files.len() < 128, "share a smaller contracts subtree")?;
                    files.insert(base.join(name), f);
                }
            }
            _ => {}
        }
    }
    Ok(())
}
