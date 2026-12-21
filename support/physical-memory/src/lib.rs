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
