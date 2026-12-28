//! 几个核一起算时用哪一组线程。物理和画面都从这里要，免得各开一组、互相抢核。
use rayon::{ThreadPool, ThreadPoolBuilder};
use std::sync::{Arc, OnceLock};

/// 再多的核也只用这么多。几百块东西的活分得太碎，互相等的时候比算的还长：
/// 双路 48 核上，200 个物体最慢的 1% 用 47 个线程要 21 毫秒，用 12 个只要 4 到 9 毫秒
const MOST: usize = 12;
/// 大家合用的一组，留一个核给画面、声音和别的程序。
/// 全占满的话，任何一个线程被抢走，其他线程都得等它，偶尔就会卡一下。线程多少不影响结果
pub fn team() -> Arc<ThreadPool> {
    static TEAM: OnceLock<Arc<ThreadPool>> = OnceLock::new();
    TEAM.get_or_init(|| {
        let set = std::env::var("RAYON_NUM_THREADS").ok().and_then(|n| n.parse().ok());
        let n = set.unwrap_or_else(|| std::thread::available_parallelism().map_or(1, |n| n.get().saturating_sub(1).clamp(1, MOST)));
        Arc::new(ThreadPoolBuilder::new().num_threads(n).start_handler(|_| super::os::first()).build().expect("建不了线程"))
    })
    .clone()
}
/// 只有当前线程自己的一组：东西少时自己算完，不叫醒别的核。
/// 为几个木块叫醒所有核，来回交接比算的还久，叫醒的核一开始也跑不快。
/// 要过这一组的线程以后直接写 `par_iter` 会只在自己身上跑，要几个核一起得用 `together`
pub fn alone() -> Option<Arc<ThreadPool>> {
    thread_local! {
        static ALONE: Option<Arc<ThreadPool>> =
            ThreadPoolBuilder::new().num_threads(1).use_current_thread().build().ok().map(Arc::new);
    }
    ALONE.with(|p| p.clone())
}
/// 在合用的那一组里跑，里面的 `par_iter` 会分给几个核
pub fn together<T: Send>(f: impl FnOnce() -> T + Send) -> T {
    team().install(f)
}
#[cfg(test)]
mod tests {
    #[test]
    fn together_after_alone() {
        let n = std::thread::spawn(|| {
            let _me = super::alone();
            (rayon::current_num_threads(), super::together(rayon::current_num_threads))
        });
        assert_eq!(n.join().unwrap(), (1, super::team().current_num_threads()));
    }
}
