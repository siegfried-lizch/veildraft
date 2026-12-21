use std::{
    fs, io,
    path::{Path, PathBuf},
};

/// macOS 把整个 .app 看作可执行文件，避免在签名包内写入数据。
pub fn launch_dir(exe: &Path) -> io::Result<&Path> {
    let parent = exe
        .parent()
        .ok_or_else(|| io::Error::other("无法定位程序目录"))?;
    #[cfg(target_os = "macos")]
    if parent.ends_with("Contents/MacOS")
        && let Some(bundle) = parent.ancestors().nth(2)
        && bundle.extension().is_some_and(|ext| ext == "app")
    {
        return bundle
            .parent()
            .ok_or_else(|| io::Error::other("无法定位应用包目录"));
    }
    Ok(parent)
}

pub(crate) fn linked(meta: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;
        meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
    }
    #[cfg(not(windows))]
    meta.is_symlink()
}

/// 仅在标记确实不存在时回到标准模式。异常时不得静默切换存储位置。
pub fn portable_data(dir: &Path) -> io::Result<Option<PathBuf>> {
    match fs::symlink_metadata(dir.join("portable.flag")) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e),
        Ok(m) if linked(&m) || !m.is_file() => {
            return Err(io::Error::other("portable.flag 必须是普通文件"));
        }
        Ok(_) => {}
    }
    let data = dir.join("data");
    let meta = match fs::symlink_metadata(&data) {
        Ok(meta) => meta,
        Err(e) if e.kind() == io::ErrorKind::NotFound => {
            if let Err(e) = fs::create_dir(&data)
                && e.kind() != io::ErrorKind::AlreadyExists
            {
                return Err(e);
            }
            fs::symlink_metadata(&data)?
        }
        Err(e) => return Err(e),
    };
    if linked(&meta) || !meta.is_dir() {
        return Err(io::Error::other("data 必须是同级真实目录"));
    }
    Ok(Some(data))
}

pub fn check_directory(path: &Path) -> io::Result<()> {
    let meta = fs::symlink_metadata(path)?;
    if linked(&meta) || !meta.is_dir() {
        return Err(io::Error::other("映射本必须位于真实目录"));
    }
    Ok(())
}

pub fn check_optional_file(path: &Path) -> io::Result<bool> {
    match fs::symlink_metadata(path) {
        Ok(m) if !linked(&m) && m.is_file() => Ok(true),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(e),
        _ => Err(io::Error::other("拒绝链接或特殊文件")),
    }
}

pub fn read_file(path: &Path) -> io::Result<Vec<u8>> {
    if !check_optional_file(path)? {
        return Err(io::ErrorKind::NotFound.into());
    }
    fs::read(path)
}

pub(crate) fn sync_directory(_dir: &Path) -> io::Result<()> {
    #[cfg(unix)]
    fs::File::open(_dir)?.sync_all()?;
    Ok(())
}

/// 同目录临时文件保证不跨卷。只允许库内明确指定的目标覆盖。
pub(crate) fn atomic_write(path: &Path, data: &[u8], replace: bool) -> io::Result<()> {
    use std::io::Write;
    let dir = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let mut tmp = tempfile::NamedTempFile::new_in(dir)?;
    tmp.write_all(data)?;
    tmp.as_file().sync_all()?;
    if replace {
        tmp.persist(path)
    } else {
        tmp.persist_noclobber(path)
    }
    .map_err(|e| e.error)?;
    sync_directory(dir)
}

pub fn write_new(path: &Path, data: &[u8]) -> io::Result<()> {
    atomic_write(path, data, false)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_marker_no_side_effect() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(portable_data(dir.path()).unwrap(), None);
        assert!(!dir.path().join("data").exists());
    }

    #[test]
    fn portable_is_relative_to_executable_and_preserves_data() {
        let dir = tempfile::tempdir().unwrap();
        let exe = dir.path().join("VeilDraft.exe");
        let base = launch_dir(&exe).unwrap();
        fs::write(base.join("portable.flag"), []).unwrap();
        let data = portable_data(base).unwrap().unwrap();
        assert_eq!(data, dir.path().join("data"));
        fs::write(data.join("probe"), b"ok").unwrap();
        assert_eq!(portable_data(base).unwrap(), Some(data.clone()));
        assert_eq!(fs::read(data.join("probe")).unwrap(), b"ok");
    }

    #[test]
    fn invalid_marker_is_an_error() {
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir(dir.path().join("portable.flag")).unwrap();
        assert!(portable_data(dir.path()).is_err());
    }

    #[test]
    fn conflicting_file_is_not_overwritten() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("portable.flag"), []).unwrap();
        fs::write(dir.path().join("data"), b"preserve").unwrap();
        assert!(portable_data(dir.path()).is_err());
        assert_eq!(fs::read(dir.path().join("data")).unwrap(), b"preserve");
    }

    #[cfg(unix)]
    #[test]
    fn refuses_linked_marker() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("marker"), []).unwrap();
        std::os::unix::fs::symlink("marker", dir.path().join("portable.flag")).unwrap();
        assert!(portable_data(dir.path()).is_err());
        assert!(!dir.path().join("data").exists());
    }

    #[cfg(unix)]
    #[test]
    fn refuses_linked_directory() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("portable.flag"), []).unwrap();
        std::os::unix::fs::symlink(dir.path(), dir.path().join("data")).unwrap();
        assert!(portable_data(dir.path()).is_err());
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn outside_signed_bundle() {
        let exe = Path::new("/Applications/VeilDraft.app/Contents/MacOS/veildraft");
        assert_eq!(launch_dir(exe).unwrap(), Path::new("/Applications"));
    }
}
