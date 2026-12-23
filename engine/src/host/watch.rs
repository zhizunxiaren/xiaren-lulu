//! 盯着一个文件夹：里面的文件改了，就把全部内容读出来交给后台去处理，结果送回来。
use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Receiver};
use std::sync::{Arc, Weak};
use std::time::{Duration, SystemTime};

/// 隔多久看一眼
const EVERY: Duration = Duration::from_millis(200);
/// 文件不见了或者空了，再等这么多眼。很多编辑器先清空或删掉再写，不能当真
const DOUBT: u32 = 4;

/// 文件夹里这种后缀的文件：(名字, 内容)，按名字排好
pub fn read(dir: &Path, ext: &str) -> Vec<(String, String)> {
    let mut v: Vec<_> = list(dir, ext).into_iter().filter_map(|(p, ..)| Some((p.file_name()?.to_string_lossy().into_owned(), text(&std::fs::read(p).ok()?)))).collect();
    v.sort();
    v
}
/// 有的编辑器会在开头加看不见的记号；不是 UTF-8 的字变成 �，由后面的检查指出在哪一行
fn text(b: &[u8]) -> String {
    String::from_utf8_lossy(b.strip_prefix(b"\xef\xbb\xbf").unwrap_or(b)).into_owned()
}
type Seen = Vec<(PathBuf, Option<SystemTime>, u64)>;
fn list(dir: &Path, ext: &str) -> Seen {
    let all = std::fs::read_dir(dir).into_iter().flatten().flatten().filter(|e| e.path().extension().is_some_and(|x| x == ext));
    let mut v: Seen = all.filter_map(|e| e.metadata().ok().map(|m| (e.path(), m.modified().ok(), m.len()))).collect();
    v.sort();
    v
}

/// 正在盯着。扔掉它，后台就停下
pub struct Watch<T> {
    rx: Receiver<T>,
    _on: Arc<()>,
}
impl<T: Send + 'static> Watch<T> {
    /// 从现在起，文件的内容一变就在后台交给 work，算出来的东西用 `take` 取
    pub fn new(dir: &Path, ext: &'static str, work: impl Fn(Vec<(String, String)>) -> T + Send + 'static) -> Watch<T> {
        let (tx, rx) = channel();
        let on = Arc::new(());
        let (alive, dir) = (Arc::downgrade(&on), dir.to_path_buf());
        let (mut seen, mut had) = (list(&dir, ext), read(&dir, ext));
        let job = move || {
            crate::base::os::later();
            let mut still = 0;
            let mut stale = false;
            while Weak::upgrade(&alive).is_some() {
                std::thread::sleep(EVERY);
                let now = list(&dir, ext);
                if now != seen {
                    (seen, still, stale) = (now, 0, true);
                    continue;
                }
                // 停下不动了才读，免得读到写了一半的
                still += 1;
                let less = seen.len() < had.len() || seen.iter().any(|f| f.2 == 0);
                if !stale || less && still < DOUBT || seen.is_empty() {
                    continue;
                }
                stale = false;
                let new = read(&dir, ext);
                if new != had {
                    had = new.clone();
                    if tx.send(work(new)).is_err() {
                        return;
                    }
                }
            }
        };
        let _ = std::thread::Builder::new().name("watch".into()).stack_size(16 << 20).spawn(job);
        Watch { rx, _on: on }
    }
    /// 最新的结果；中间的几次不要了
    pub fn take(&self) -> Option<T> {
        self.rx.try_iter().last()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn sees_changes_but_not_half_written_files() {
        let dir = std::env::temp_dir().join(format!("lulu-watch-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (a, b) = (dir.join("a.x"), dir.join("b.x"));
        std::fs::write(&a, "一").unwrap();
        std::fs::write(&b, "二").unwrap();
        let w = Watch::new(&dir, "x", |v| v.into_iter().map(|f| f.1).collect::<String>());
        let wait = |n: u32| {
            std::thread::sleep(EVERY * n);
            w.take()
        };
        assert_eq!(wait(4), None);
        // 开头的记号去掉；别的后缀不管
        std::fs::write(dir.join("c.y"), "别的").unwrap();
        std::fs::write(&a, b"\xef\xbb\xbf3").unwrap();
        assert_eq!(wait(5).as_deref(), Some("3二"));
        // 先清空，过一会儿才写上
        std::fs::write(&a, "").unwrap();
        assert_eq!(wait(2), None);
        std::fs::write(&a, "四").unwrap();
        assert_eq!(wait(5).as_deref(), Some("四二"));
        // 只是又存了一遍
        std::fs::write(&a, "四").unwrap();
        assert_eq!(wait(5), None);
        // 真的删掉
        std::fs::remove_file(&b).unwrap();
        assert_eq!(wait(9).as_deref(), Some("四"));
        std::fs::remove_dir_all(dir).unwrap();
    }
}
