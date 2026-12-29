//! 让同一台电脑上的别的程序连进来说话：只听本机，一行一问，一行一答。
//! 口令每次启动都换，写在一个只有自己的程序会去读的文件里；网页和别的电脑连不进来。
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{Ipv4Addr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// 一问最长多少字节。改内容时会带上整个文件
const LONG: u64 = 8 << 20;

/// 有人问了一句，答话写回 `back`
pub struct Ask {
    pub text: String,
    pub back: Sender<String>,
}
/// 开着的门。扔掉它，门就关上，口令也收走
pub struct Link {
    rx: Receiver<Ask>,
    /// 现在连着几个
    guests: Arc<AtomicUsize>,
    /// 连着的线。关门时要亲手挂断：这个程序开过别的程序的话，线可能被那边也攥着，光退出那头听不到断
    wires: Arc<Mutex<Vec<TcpStream>>>,
    _open: Arc<()>,
    file: PathBuf,
    key: String,
}
/// 猜不到的口令：标准库给每张哈希表的随机种子来自操作系统
fn secret() -> String {
    use std::hash::{BuildHasher, Hasher};
    (0..4).map(|k| {
        let mut h = std::collections::hash_map::RandomState::new().build_hasher();
        h.write_u64(k);
        format!("{:016x}", h.finish())
    }).collect()
}
impl Link {
    /// 开门，把门牌和口令写进 file
    pub fn open(file: &Path) -> std::io::Result<Link> {
        let door = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
        door.set_nonblocking(true)?;
        let key = secret();
        write_own(file, &format!("{} {key}\n", door.local_addr()?.port()))?;
        let (tx, rx) = channel();
        let (open, guests) = (Arc::new(()), Arc::new(AtomicUsize::new(0)));
        let (alive, count, pass) = (Arc::downgrade(&open), guests.clone(), key.clone());
        let wires = Arc::new(Mutex::new(Vec::<TcpStream>::new()));
        let kept = wires.clone();
        let job = move || {
            crate::base::os::later();
            while alive.strong_count() > 0 {
                let Ok((s, _)) = door.accept() else {
                    std::thread::sleep(Duration::from_millis(50));
                    continue;
                };
                let (who, kept) = (s.peer_addr().ok(), kept.clone());
                if let (Ok(mut v), Ok(w)) = (kept.lock(), s.try_clone()) {
                    v.push(w);
                }
                let (tx, count, pass, alive) = (tx.clone(), count.clone(), pass.clone(), alive.clone());
                let talk = move || {
                    crate::base::os::later();
                    count.fetch_add(1, Ordering::Relaxed);
                    let _ = serve(s, &pass, &tx, &alive);
                    count.fetch_sub(1, Ordering::Relaxed);
                    // 断了的不留着
                    if let Ok(mut v) = kept.lock() {
                        v.retain(|w| w.peer_addr().is_ok_and(|p| Some(p) != who));
                    }
                };
                let _ = std::thread::Builder::new().name("guest".into()).spawn(talk);
            }
        };
        std::thread::Builder::new().name("door".into()).spawn(job)?;
        Ok(Link { rx, guests, wires, _open: open, file: std::path::absolute(file)?, key })
    }
    /// 等着回答的下一问
    pub fn take(&self) -> Option<Ask> {
        self.rx.try_recv().ok()
    }
    pub fn guests(&self) -> usize {
        self.guests.load(Ordering::Relaxed)
    }
}
impl Drop for Link {
    fn drop(&mut self) {
        for w in self.wires.lock().map(|mut v| std::mem::take(&mut *v)).unwrap_or_default() {
            let _ = w.shutdown(std::net::Shutdown::Both);
        }
        // 后开的那个游戏会写上它自己的，别把人家的删了
        if std::fs::read_to_string(&self.file).is_ok_and(|s| s.contains(&self.key)) {
            let _ = std::fs::remove_file(&self.file);
        }
    }
}
fn write_own(file: &Path, s: &str) -> std::io::Result<()> {
    let _ = std::fs::remove_file(file);
    let mut o = std::fs::OpenOptions::new();
    o.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut o, 0o600);
    o.open(file)?.write_all(s.as_bytes())
}
fn line(r: &mut BufReader<TcpStream>) -> std::io::Result<Option<String>> {
    let mut b = vec![];
    r.by_ref().take(LONG).read_until(b'\n', &mut b)?;
    if b.last() != Some(&b'\n') {
        return Ok(None);
    }
    Ok(Some(String::from_utf8_lossy(&b).trim_end().to_string()))
}
fn serve(s: TcpStream, key: &str, tx: &Sender<Ask>, alive: &std::sync::Weak<()>) -> std::io::Result<()> {
    s.set_nonblocking(false)?;
    s.set_nodelay(true)?;
    // 先对口令，十秒不说就挂断
    s.set_read_timeout(Some(Duration::from_secs(10)))?;
    let mut w = s.try_clone()?;
    let mut r = BufReader::new(s);
    if line(&mut r)?.as_deref() != Some(key) {
        return Ok(());
    }
    r.get_ref().set_read_timeout(None)?;
    writeln!(w, "ok")?;
    while let Some(text) = line(&mut r)? {
        let (back, answer) = channel();
        if tx.send(Ask { text, back }).is_err() {
            return Ok(());
        }
        // 问的事可能要做很久；游戏关了就不等了
        let said = loop {
            match answer.recv_timeout(Duration::from_millis(500)) {
                Ok(s) => break s,
                Err(std::sync::mpsc::RecvTimeoutError::Timeout) if alive.strong_count() > 0 => {}
                Err(_) => return Ok(()),
            }
        };
        writeln!(w, "{}", said.replace('\n', " "))?;
    }
    Ok(())
}

/// 连到开着的门上
pub struct Call {
    r: BufReader<TcpStream>,
    w: TcpStream,
}
impl Call {
    /// file 是开门的那一方写下的；没人开着门时是 None
    pub fn dial(file: &Path) -> Option<Call> {
        let s = std::fs::read_to_string(file).ok()?;
        let (port, key) = s.trim().split_once(' ')?;
        let at = (Ipv4Addr::LOCALHOST, port.parse().ok()?).into();
        let w = TcpStream::connect_timeout(&at, Duration::from_secs(2)).ok()?;
        w.set_nodelay(true).ok()?;
        w.set_read_timeout(Some(Duration::from_secs(5))).ok()?;
        let mut c = Call { r: BufReader::new(w.try_clone().ok()?), w };
        let said = c.ask(key).ok()?;
        c.w.set_read_timeout(None).ok()?;
        (said == "ok").then_some(c)
    }
    pub fn ask(&mut self, text: &str) -> std::io::Result<String> {
        // 一次写完，免得换行符单独走一趟
        self.w.write_all(format!("{}\n", text.replace('\n', " ")).as_bytes())?;
        let mut s = String::new();
        if self.r.read_line(&mut s)? == 0 {
            return Err(std::io::ErrorKind::UnexpectedEof.into());
        }
        Ok(s.trim_end().to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_those_with_the_key_get_answers() {
        let file = std::env::temp_dir().join(format!("lulu-door-{}", std::process::id()));
        assert!(Call::dial(&file).is_none());
        let l = Link::open(&file).unwrap();
        let answer = |l: &Link| loop {
            if let Some(a) = l.take() {
                a.back.send(format!("收到{}\n第二行", a.text)).unwrap();
                break;
            }
            std::thread::sleep(Duration::from_millis(5));
        };
        let f = file.clone();
        let t = std::thread::spawn(move || {
            let mut c = Call::dial(&f).expect("连不上");
            (c.ask("一\n二").unwrap(), c.ask("三").unwrap())
        });
        answer(&l);
        answer(&l);
        // 换行不会把一句拆成两句
        assert_eq!(t.join().unwrap(), ("收到一 二 第二行".into(), "收到三 第二行".into()));
        // 口令不对：不回话，也传不到游戏那里
        let port = std::fs::read_to_string(&file).unwrap().split(' ').next().unwrap().to_string();
        let bad = file.with_extension("bad");
        std::fs::write(&bad, format!("{port} 0000\n")).unwrap();
        assert!(Call::dial(&bad).is_none() && l.take().is_none());
        std::fs::remove_file(bad).unwrap();
        // 门关了，连着的马上知道，哪怕还有别人攥着这根线
        let mut c = {
            let f = file.clone();
            let t = std::thread::spawn(move || Call::dial(&f));
            t.join().unwrap().expect("连不上")
        };
        let held = l.wires.lock().unwrap().iter().map(|w| w.try_clone().unwrap()).collect::<Vec<_>>();
        assert!(!held.is_empty());
        // 后开的占了门牌，先关的不删它
        let two = Link::open(&file).unwrap();
        drop(l);
        assert!(c.ask("还在吗").is_err());
        assert!(file.is_file());
        drop(two);
        assert!(!file.exists());
    }
}
