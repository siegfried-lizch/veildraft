//! 只读本机安装的物理内存，失败时由上层保守推荐轻量档。
#[cfg(windows)]
pub fn gib() -> Option<u64> {
    use windows_sys::Win32::System::SystemInformation::GetPhysicallyInstalledSystemMemory;
    let mut kb = 0;
    // SAFETY: 输出参数指向本栈帧独占的 u64，函数同步返回且不保留指针。
    let ok = unsafe { GetPhysicallyInstalledSystemMemory(&mut kb) };
    (ok != 0 && kb != 0).then_some(kb >> 20)
}
#[cfg(target_os = "macos")]
pub fn gib() -> Option<u64> {
    let o = std::process::Command::new("/usr/sbin/sysctl")
        .args(["-n", "hw.memsize"])
        .output()
        .ok()?;
    let bytes = std::str::from_utf8(&o.stdout)
        .ok()?
        .trim()
        .parse::<u64>()
        .ok()?;
    (o.status.success() && bytes > 0).then_some(bytes >> 30)
}
#[cfg(not(any(windows, target_os = "macos")))]
pub fn gib() -> Option<u64> {
    None
}

/// Bytes available now. iOS reports process headroom, Android a system estimate.
/// Neither number guarantees an allocation. Unknown is distinct from zero.
#[cfg(target_os = "ios")]
pub fn available_bytes() -> Option<u64> {
    unsafe extern "C" {
        fn os_proc_available_memory() -> usize;
    }
    // SAFETY: iOS 13+ libSystem, no arguments or borrowed memory.
    let bytes = unsafe { os_proc_available_memory() };
    (bytes != 0).then_some(bytes as u64)
}

#[cfg(target_os = "android")]
pub fn available_bytes() -> Option<u64> {
    mem_available(&std::fs::read_to_string("/proc/meminfo").ok()?)
}

#[cfg(not(any(target_os = "ios", target_os = "android")))]
pub fn available_bytes() -> Option<u64> {
    None
}

#[cfg(any(target_os = "android", test))]
fn mem_available(info: &str) -> Option<u64> {
    let mut fields = info
        .lines()
        .find_map(|line| line.strip_prefix("MemAvailable:"))?
        .split_whitespace();
    let kb = fields.next()?.parse::<u64>().ok()?;
    if fields.next()? != "kB" || fields.next().is_some() {
        return None;
    }
    kb.checked_mul(1024)
}

#[test]
fn available_is_not_free_or_installed() {
    assert_eq!(
        mem_available("MemFree: 3 kB\nMemAvailable:  7 kB\n"),
        Some(7168)
    );
    for input in [
        "MemFree: 9 kB",
        "MemAvailable: -3 kB",
        "MemAvailable: 7 MB",
        "MemAvailable: 18446744073709551615 kB",
    ] {
        assert_eq!(mem_available(input), None);
    }
}
