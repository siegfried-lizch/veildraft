//! 只读取目录项元数据。导入时重新核验，不把发现清单当作授权。
use crate::{document::Format, storage};
use serde::Serialize;
use std::{
    collections::{BTreeMap, BTreeSet},
    fs, io,
    path::{Component, Path, PathBuf},
};

pub const MAX_FILES: usize = 200;
pub const MAX_BYTES: u64 = 512 << 20;
pub const MAX_FILE: u64 = 128 << 20;
const DEPTH: usize = 16;
fn invalid() -> io::Error {
    io::ErrorKind::InvalidInput.into()
}

pub fn checked(path: &Path) -> io::Result<PathBuf> {
    if !path.is_absolute() || path.components().any(|c| matches!(c, Component::ParentDir)) {
        return Err(invalid());
    }
    for parent in path.ancestors().collect::<Vec<_>>().into_iter().rev() {
        if storage::linked(&fs::symlink_metadata(parent)?) {
            return Err(invalid());
        }
    }
    path.canonicalize()
}
pub fn directory(path: &Path) -> io::Result<PathBuf> {
    let root = checked(path)?;
    storage::check_directory(&root)?;
    Ok(root)
}
pub fn relative(root: &Path, path: &Path) -> io::Result<PathBuf> {
    let rel = path.strip_prefix(root).map_err(|_| invalid())?;
    if rel.components().count() > DEPTH + 1
        || rel.components().any(|c| !matches!(c, Component::Normal(_)))
        || rel.to_str().is_none()
    {
        return Err(invalid());
    }
    Ok(rel.into())
}
pub fn display(path: &Path) -> String {
    path.components()
        .map(|c| c.as_os_str().to_string_lossy())
        .collect::<Vec<_>>()
        .join("/")
}
pub fn subdir(root: &Path, rel: &Path) -> io::Result<PathBuf> {
    if directory(root)? != root {
        return Err(invalid());
    }
    let mut dir = root.to_owned();
    for c in rel.components() {
        let Component::Normal(name) = c else {
            return Err(invalid());
        };
        dir.push(name);
        match fs::create_dir(&dir) {
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
            r => r?,
        }
        if directory(&dir)? != dir {
            return Err(invalid());
        }
    }
    Ok(dir)
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Entry {
    path: PathBuf,
    file_name: String,
    relative_path: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    reason: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    extension: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    format: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    size_bytes: Option<u64>,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Limits {
    max_files: usize,
    max_total_bytes: u64,
    max_file_bytes: u64,
    max_depth: usize,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Discovery {
    pub folder_root: Option<PathBuf>,
    display_root_name: String,
    max_depth_reached: usize,
    limits: Limits,
    pub files: Vec<Entry>,
    format_counts: BTreeMap<String, usize>,
    total_size_bytes: u64,
    pub skipped_files: Vec<Entry>,
    skipped_truncated: bool,
    ignored_system_file_count: usize,
    pub exceeds_batch_limit: bool,
}
impl Discovery {
    fn skip(&mut self, mut e: Entry, reason: &'static str) {
        e.reason = Some(reason);
        if self.skipped_files.len() < 500 {
            self.skipped_files.push(e)
        } else {
            self.skipped_truncated = true
        }
    }
}
pub fn discover(
    paths: &[String],
    quick: bool,
    depth: usize,
    mut tick: impl FnMut(usize) -> bool,
) -> io::Result<Discovery> {
    if paths.is_empty() || paths.len() > 5000 {
        return Err(invalid());
    }
    let mut stack = vec![];
    let mut common: Option<PathBuf> = None;
    for raw in paths {
        if !tick(0) {
            return Err(io::ErrorKind::Interrupted.into());
        }
        let p = checked(Path::new(raw))?;
        let root = if p.is_dir() {
            p.clone()
        } else {
            p.parent().ok_or_else(invalid)?.to_owned()
        };
        let base = common.get_or_insert_with(|| root.clone());
        while !root.starts_with(&*base) && base.pop() {}
        stack.push((p, root, 0));
    }
    let root = common.filter(|p| stack.iter().all(|(_, r, _)| r.starts_with(p)));
    let mut out = Discovery {
        display_root_name: if paths.len() == 1 {
            root.as_ref()
                .and_then(|r| r.file_name())
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned()
        } else {
            format!("{} 个文件夹与文件", paths.len())
        },
        folder_root: root,
        max_depth_reached: 0,
        limits: Limits {
            max_files: MAX_FILES,
            max_file_bytes: MAX_FILE,
            max_total_bytes: MAX_BYTES,
            max_depth: DEPTH,
        },
        files: vec![],
        format_counts: BTreeMap::new(),
        total_size_bytes: 0,
        skipped_files: vec![],
        skipped_truncated: false,
        ignored_system_file_count: 0,
        exceeds_batch_limit: false,
    };
    let mut seen = BTreeSet::new();
    let mut count = 0;
    while let Some((path, base, d)) = stack.pop() {
        if !tick(out.files.len()) {
            return Err(io::ErrorKind::Interrupted.into());
        }
        count += 1;
        if !seen.insert(path.clone()) {
            continue;
        }
        let name = path
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
        let ext = path
            .extension()
            .unwrap_or_default()
            .to_string_lossy()
            .to_ascii_lowercase();
        let rel = path
            .strip_prefix(out.folder_root.as_ref().unwrap_or(&base))
            .map_err(|_| invalid())?;
        let mut entry = Entry {
            path: path.clone(),
            relative_path: display(rel),
            file_name: name.clone(),
            extension: Some(ext.clone()),
            reason: None,
            format: None,
            size_bytes: None,
        };
        let Ok(meta) = fs::symlink_metadata(&path) else {
            out.skip(entry, "PermissionDenied");
            continue;
        };
        if storage::linked(&meta) {
            out.skip(entry, "SymbolicLink");
            continue;
        }
        if name.starts_with(['.'])
            || name.starts_with("~$")
            || name.eq_ignore_ascii_case("thumbs.db")
            || name.eq_ignore_ascii_case("desktop.ini")
        {
            out.ignored_system_file_count += 1;
            continue;
        }
        if !checked(&path).is_ok_and(|p| p.starts_with(&base) && p == path)
            || path.to_str().is_none()
        {
            out.skip(entry, "PermissionDenied");
            continue;
        }
        let level = rel
            .components()
            .count()
            .saturating_sub(usize::from(!meta.is_dir()));
        if d > depth.min(DEPTH) || level > DEPTH {
            out.skip(entry, "DepthExceeded");
            continue;
        }
        out.max_depth_reached = out.max_depth_reached.max(level);
        if meta.is_dir() {
            let Ok(children) = fs::read_dir(&path) else {
                out.skip(entry, "PermissionDenied");
                continue;
            };
            for child in children {
                if !tick(out.files.len()) {
                    return Err(io::ErrorKind::Interrupted.into());
                }
                if count + stack.len() >= 5000 {
                    out.skipped_truncated = true;
                    out.exceeds_batch_limit = true;
                    break;
                }
                match child {
                    Ok(c) => stack.push((
                        c.path(),
                        base.clone(),
                        d + usize::from(c.file_type().is_ok_and(|t| t.is_dir())),
                    )),
                    Err(_) => {
                        out.skip(entry, "PermissionDenied");
                        break;
                    }
                }
            }
            continue;
        }
        let reason = if !meta.is_file() {
            Some("UnsupportedFormat")
        } else if matches!(
            ext.as_str(),
            "doc" | "xls" | "ppt" | "pptm" | "docm" | "xlsm" | "xlsb"
        ) {
            Some("LegacyFormat")
        } else if Format::parse(&name).is_err() {
            Some("UnsupportedFormat")
        } else if quick && ext == "pdf" {
            Some("QuickModePdfSkipped")
        } else if meta.len() > MAX_FILE {
            Some("FileTooLarge")
        } else {
            None
        };
        if let Some(reason) = reason {
            out.skip(entry, reason);
            continue;
        }
        if out.files.len() == 500 {
            out.exceeds_batch_limit = true;
            out.skipped_truncated = true;
            break;
        }
        entry.extension = None;
        entry.format = Some(ext.clone());
        entry.size_bytes = Some(meta.len());
        *out.format_counts.entry(ext).or_default() += 1;
        out.total_size_bytes += meta.len();
        out.files.push(entry);
        out.exceeds_batch_limit |= out.files.len() > MAX_FILES || out.total_size_bytes > MAX_BYTES;
    }
    out.files.sort_by(|a, b| a.path.cmp(&b.path));
    Ok(out)
}
