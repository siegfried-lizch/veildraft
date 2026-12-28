// 仅在独立快照中计数，不把测量接口或运行开关编入产品。
use std::sync::atomic::AtomicU64;
static CALLS: AtomicU64 = AtomicU64::new(0);
static ORT_NS: AtomicU64 = AtomicU64::new(0);

pub fn bench_counters() -> (u64, u64) {
    (
        CALLS.swap(0, Ordering::Relaxed),
        ORT_NS.swap(0, Ordering::Relaxed),
    )
}
