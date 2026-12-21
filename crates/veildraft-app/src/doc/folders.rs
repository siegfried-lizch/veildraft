use super::*;
use veildraft_core::folder;

#[derive(Deserialize)]
enum Mode {
    Quick,
    Project,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FolderRequest {
    paths: Vec<String>,
    mode: Mode,
    task_id: String,
    max_depth: Option<usize>,
}
pub fn scan_folder(
    state: &AppState,
    r: FolderRequest,
    ch: Option<&Channel<ProgressDto>>,
) -> CmdResult<Value> {
    let mut p = Progress::new(state, &r.task_id, ch);
    let mut last = None;
    let result = folder::discover(
        &r.paths,
        matches!(r.mode, Mode::Quick),
        r.max_depth.unwrap_or(16),
        |n| {
            if last != Some(n) {
                last = Some(n);
                p.send("ScanningFolder", n, 501, "正在查找可处理的文件", true);
            }
            p.check().is_ok()
        },
    );
    p.check()?;
    let out = result.map_err(|e| {
        if e.kind() == std::io::ErrorKind::InvalidInput {
            CommandError::new(Code::InvalidInput)
        } else {
            e.into()
        }
    })?;
    if out.files.is_empty() && !out.exceeds_batch_limit {
        return Err(CommandError::new(Code::FolderEmpty)
            .detail("skippedCount", json!(out.skipped_files.len()))
            .detail("skippedFiles", json!(out.skipped_files)));
    }
    p.send(
        "ScanningFolder",
        out.files.len(),
        out.files.len(),
        "文件夹扫描结束",
        false,
    );
    Ok(json!(out))
}
#[derive(Clone)]
pub(super) struct Origin {
    pub(super) root: PathBuf,
    pub(super) relative: PathBuf,
}
pub(super) fn write_result(root: &Option<PathBuf>, path: &Path, data: &[u8]) -> CmdResult<()> {
    if let Some(root) = root {
        let parent = path.parent().ok_or(CoreError::Invalid)?;
        if !folder::directory(parent)?.starts_with(root) {
            return Err(CoreError::Invalid.into());
        }
    }
    storage::write_new(path, data)?;
    Ok(())
}
pub(super) fn read_source(
    path: &Path,
    origin: Option<&Origin>,
    total: &mut u64,
) -> CmdResult<Vec<u8>> {
    if let Some(origin) = origin
        && folder::checked(path)? != origin.root.join(&origin.relative)
    {
        return Err(CoreError::Invalid.into());
    }
    let data = read_input(path)?;
    *total += data.len() as u64;
    if *total > folder::MAX_BYTES {
        return Err(CommandError::new(Code::FolderLimit));
    }
    Ok(data)
}
pub(super) fn origins(paths: &[String], root: Option<&str>) -> CmdResult<Vec<Option<Origin>>> {
    if paths.len() > folder::MAX_FILES {
        return Err(CommandError::new(Code::FolderLimit));
    }
    let root = root.map(|r| folder::directory(Path::new(r))).transpose()?;
    let mut total = 0;
    paths
        .iter()
        .map(|raw| {
            let path = Path::new(raw);
            let origin = if let Some(root) = &root {
                let real = folder::checked(path)?;
                if !real.is_file() {
                    return Err(CoreError::Invalid.into());
                }
                let relative = folder::relative(root, &real)?;
                Some(Origin {
                    root: root.clone(),
                    relative,
                })
            } else {
                None
            };
            if let Ok(m) = fs::symlink_metadata(path) {
                total += m.len().min(folder::MAX_BYTES + 1);
                if total > folder::MAX_BYTES || (root.is_some() && m.len() > folder::MAX_FILE) {
                    return Err(CommandError::new(Code::FolderLimit));
                }
            }
            Ok(origin)
        })
        .collect()
}
pub(super) fn output_root(
    origin: Option<&Origin>,
    preserve: bool,
    custom: Option<&str>,
    suffix: &str,
    auto: bool,
    fallback: Option<&Path>,
) -> CmdResult<Option<PathBuf>> {
    let Some(o) = origin.filter(|_| preserve) else {
        return Ok(None);
    };
    if let Some(dir) = custom {
        let dir = folder::directory(Path::new(dir))?;
        if dir.starts_with(&o.root) {
            return Err(CoreError::Invalid.into());
        }
        return Ok(Some(dir));
    }
    let parent = o.root.parent().ok_or(CoreError::Invalid)?;
    let mut dir = folder::directory(parent)?;
    if let Some(dest) = fallback
        && !quick::writable(&dir)
    {
        dir = folder::subdir(&folder::directory(dest)?, Path::new("素稿输出"))?;
        if dir.starts_with(&o.root) {
            return Err(CoreError::Invalid.into());
        }
    }
    let name = format!("{}_{suffix}", file_name(&o.root));
    for n in 1..1000 {
        let path = dir.join(if n == 1 {
            name.clone()
        } else {
            format!("{name}_{n}")
        });
        match fs::create_dir(&path) {
            Ok(()) => return Ok(Some(folder::directory(&path)?)),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
                if !auto {
                    break;
                }
            }
            Err(e) => return Err(e.into()),
        }
    }
    Err(CommandError::new(Code::OutputExists))
}
pub(super) fn destination(
    root: &Option<PathBuf>,
    o: Option<&Origin>,
    custom: Option<&str>,
    source: &Path,
) -> CmdResult<PathBuf> {
    if let Some(root) = root {
        let parent = o
            .and_then(|x| x.relative.parent())
            .ok_or(CoreError::Invalid)?;
        let source = &o.ok_or(CoreError::Invalid)?.root;
        if root.join(parent).starts_with(source) {
            return Err(CoreError::Invalid.into());
        }
        return Ok(folder::subdir(root, parent)?);
    }
    output_dir(custom, source)
}
pub(super) fn relative_name(root: &Option<PathBuf>, path: &Path) -> Option<String> {
    root.as_ref()
        .and_then(|r| path.strip_prefix(r).ok())
        .map(folder::display)
}
pub(super) fn saved(root: &Option<PathBuf>, path: &Path, name: &str, r: &ReportDto) -> Value {
    let mut v = json!({"sourceFileName":name,"outputPath":path,"outputFileName":file_name(path),"exactCount":r.total_exact_count,"confirmedSuspectCount":r.total_confirmed_suspect_count,"remainingSuspectCount":r.total_suspect_count});
    if let Some(rel) = relative_name(root, path) {
        v["relativePath"] = json!(rel)
    }
    v
}
pub(super) fn remember_root(state: &AppState, root: &Option<PathBuf>, v: &mut Value) {
    if let Some(dir) = root {
        state.remember_output(dir);
        v["outputRootDir"] = json!(dir)
    }
}

pub(super) fn stage(
    root: &Option<PathBuf>,
    path: &Path,
    data: &[u8],
) -> CmdResult<tempfile::NamedTempFile> {
    use std::io::Write;
    let parent = path.parent().ok_or(CoreError::Invalid)?;
    storage::check_directory(parent)?;
    if let Some(root) = root
        && !folder::directory(parent)?.starts_with(root)
    {
        return Err(CoreError::Invalid.into());
    }
    if storage::check_optional_file(path)? {
        return Err(CommandError::new(Code::OutputExists));
    }
    let mut tmp = tempfile::NamedTempFile::new_in(parent)?;
    tmp.write_all(data)?;
    tmp.as_file().sync_all()?;
    Ok(tmp)
}
/// 只回收本次已发布且仍指向原文件的路径，目标被抢占时绝不覆盖。
pub(super) fn publish(
    staged: Vec<tempfile::NamedTempFile>,
    targets: &[PathBuf],
) -> Result<(), (std::io::Error, bool)> {
    let mut published = Vec::<(std::fs::File, &PathBuf)>::new();
    for (tmp, target) in staged.into_iter().zip(targets) {
        match tmp.persist_noclobber(target) {
            Ok(handle) => published.push((handle, target)),
            Err(err) => {
                let mut incomplete = false;
                for (handle, path) in published {
                    let same = same_file::Handle::from_file(handle).and_then(|original| {
                        let current = same_file::Handle::from_path(path)?;
                        Ok(current == original && fs::symlink_metadata(path)?.is_file())
                    });
                    if !matches!(same, Ok(true)) || fs::remove_file(path).is_err() {
                        incomplete = true;
                    }
                }
                return Err((err.error, incomplete));
            }
        }
    }
    Ok(())
}

#[test]
fn publication_collision_preserves_existing_and_removes_only_own_output() {
    let dir = tempfile::tempdir().unwrap();
    let paths = [dir.path().join("合成甲"), dir.path().join("合成乙")];
    let staged = paths
        .iter()
        .map(|p| stage(&None, p, b"new").unwrap())
        .collect();
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 2);
    fs::write(&paths[1], b"existing").unwrap();
    let (e, left) = publish(staged, &paths).unwrap_err();
    assert_eq!(e.kind(), std::io::ErrorKind::AlreadyExists);
    assert!(!left && !paths[0].exists());
    assert_eq!(fs::read(&paths[1]).unwrap(), b"existing");
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
}
