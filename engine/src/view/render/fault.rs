//! 显卡出事：驱动重启、掉线、显存用完。记下原因，不让程序当场退出；窗口那边看到以后重新开一次显卡。
use std::sync::{Arc, Mutex, OnceLock};

#[derive(Debug, Clone, PartialEq)]
pub struct Fault {
    pub why: String,
    /// 是显存用完了，重新打开时要少用一点
    pub full: bool,
}
/// wgpu 自己写的错误日志，最近几句。掉线时只有它说得清驱动回了什么
struct Heard(Mutex<Vec<String>>);
static HEARD: Heard = Heard(Mutex::new(vec![]));
impl log::Log for Heard {
    fn enabled(&self, m: &log::Metadata) -> bool {
        m.level() == log::Level::Error
    }
    fn log(&self, r: &log::Record) {
        if let (true, Ok(mut v)) = (self.enabled(r.metadata()), self.0.lock()) {
            let s = format!("{}：{}", r.target(), r.args());
            if !v.contains(&s) {
                v.push(s);
            }
            if v.len() > 8 {
                v.remove(0);
            }
        }
    }
    fn flush(&self) {}
}
/// 开始听。每次开显卡时调用，听过了就什么也不做
pub(super) fn listen() {
    if log::set_logger(&HEARD).is_ok() {
        log::set_max_level(log::LevelFilter::Error);
    }
}
/// 听到的几句，说过就清掉
pub(super) fn heard() -> String {
    HEARD.0.lock().map(|mut v| std::mem::take(&mut *v).iter().map(|s| format!("\n{s}")).collect()).unwrap_or_default()
}
/// 一块打开了的显卡出过什么事，只记第一件
#[derive(Clone, Default)]
pub(super) struct Alarm(Arc<OnceLock<Fault>>);
impl Alarm {
    /// strict 是没有窗口的时候（测试、截图）：画法写错了就当场停下，不往下走
    pub fn watch(&self, dev: &wgpu::Device, strict: bool) {
        let (a, b) = (self.0.clone(), self.0.clone());
        dev.set_device_lost_callback(move |r, s| {
            let _ = a.set(Fault { why: format!("显卡掉线（{r:?}）：{s}{}", heard()), full: false });
        });
        dev.on_uncaptured_error(Arc::new(move |e: wgpu::Error| {
            // 已经掉线了，后面的错都是它带出来的
            if b.get().is_some() {
                return;
            }
            let full = matches!(e, wgpu::Error::OutOfMemory { .. });
            if strict {
                panic!("显卡报错：{e}");
            }
            let _ = b.set(Fault { why: format!("{}：{e}", if full { "显存不够" } else { "显卡报错" }), full });
        }));
    }
    pub fn get(&self) -> Option<&Fault> {
        self.0.get()
    }
}
