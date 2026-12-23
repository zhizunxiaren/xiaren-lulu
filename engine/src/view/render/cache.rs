//! 编好的显卡程序存在磁盘上，下次启动直接用。
//! 一份存盘只认同一块显卡、同一版驱动、同一套着色器；坏了、不匹配、不支持时当作没有，照常重新生成。
use std::path::{Path, PathBuf};


const MARK: &[u8; 8] = b"LULUPSO1";

pub(super) struct Cache {
    pub live: wgpu::PipelineCache,
    path: PathBuf,
    /// 从磁盘读来的内容的校验码；没有读到就是空的
    had: Option<u64>,
}
fn digest(d: &[u8]) -> u64 {
    d.iter().fold(0xcbf29ce484222325, |h, b| (h ^ *b as u64).wrapping_mul(0x100000001b3))
}
/// 前面加记号和校验码，读的时候能看出有没有坏
fn seal(d: &[u8]) -> Vec<u8> {
    [&MARK[..], &digest(d).to_le_bytes(), d].concat()
}
fn unseal(d: &[u8]) -> Option<&[u8]> {
    let (head, body) = d.split_at_checked(16)?;
    (head[..8] == MARK[..] && head[8..] == digest(body).to_le_bytes()).then_some(body)
}
/// 正在试用的存盘放在这个名字下
fn trial(p: &Path) -> PathBuf {
    p.with_extension("trying")
}
impl Cache {
    /// 需要向显卡申请的功能，没有就是空的
    pub fn wants(ad: &wgpu::Adapter) -> wgpu::Features {
        ad.features() & wgpu::Features::PIPELINE_CACHE
    }
    /// 文件名里有显卡、驱动和着色器。这一类显卡接口不支持存盘时是 None
    fn name(info: &wgpu::AdapterInfo, shaders: &[&str]) -> Option<String> {
        let kind = wgpu::util::pipeline_cache_key(info)?;
        let all = [&[info.name.as_str(), &info.driver, &info.driver_info], shaders].concat().join("\n");
        Some(format!("{kind}_{:016x}.bin", digest(all.as_bytes())))
    }
    pub fn open(dev: &wgpu::Device, info: &wgpu::AdapterInfo, shaders: &[&str], dir: &Path) -> Option<Cache> {
        if !dev.features().contains(wgpu::Features::PIPELINE_CACHE) {
            return None;
        }
        let path = dir.join(Cache::name(info, shaders)?);
        // 先改名再用，画出画面以后才改回来：万一驱动读了它就崩，下次启动找不到它，自然重新生成
        let _ = std::fs::remove_file(trial(&path));
        let file = std::fs::rename(&path, trial(&path)).and_then(|_| std::fs::read(trial(&path))).ok();
        let data = file.as_deref().and_then(unseal);
        let errors = dev.push_error_scope(wgpu::ErrorFilter::Validation);
        // 内容只来自 `keep` 写下的 get_data，校验码对得上才交给显卡
        let live = unsafe { dev.create_pipeline_cache(&wgpu::PipelineCacheDescriptor { label: Some("存盘"), data, fallback: true }) };
        match pollster::block_on(errors.pop()) {
            None => Some(Cache { live, path, had: data.map(digest) }),
            Some(_) => None,
        }
    }
    /// 是不是用上了上次存的
    pub fn hit(&self) -> bool {
        self.had.is_some()
    }
    /// 画面已经出来了：把这次的内容存好。写不了也没关系，下次重新生成
    pub fn keep(self) {
        let Some(d) = self.live.get_data() else { return };
        if self.had == Some(digest(&d)) {
            let _ = std::fs::rename(trial(&self.path), &self.path);
            return;
        }
        let new = self.path.with_extension("new");
        let dir = self.path.parent().unwrap_or(Path::new("."));
        let done = std::fs::create_dir_all(dir).and_then(|_| std::fs::write(&new, seal(&d))).and_then(|_| std::fs::rename(&new, &self.path));
        let _ = std::fs::remove_file(trial(&self.path));
        if done.is_ok() {
            self.tidy(dir);
        }
    }
    /// 同一块显卡换过驱动或着色器以后，旧的那份再也用不上，删掉
    fn tidy(&self, dir: &Path) {
        let name = |p: &Path| p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        let mine = name(&self.path);
        let Some((kind, _)) = mine.rsplit_once('_') else { return };
        for f in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            let n = name(&f.path());
            if n != mine && n.ends_with(".bin") && n.rsplit_once('_').is_some_and(|(k, _)| k == kind) {
                let _ = std::fs::remove_file(f.path());
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::view::render::{all, instance, shot_format, Renderer};
    #[test]
    fn damage_shows() {
        let good = seal(b"0123456789");
        assert_eq!(unseal(&good), Some(&b"0123456789"[..]));
        for k in 0..good.len() {
            let mut bad = good.clone();
            bad[k] ^= 1;
            assert_eq!(unseal(&bad), None, "第 {k} 字节坏了没看出来");
            assert_eq!(unseal(&good[..k]), None);
        }
    }
    /// 第二次启动用得上；存盘坏了、写不进去，照样能启动
    #[test]
    fn second_start_reuses_and_damage_is_harmless() {
        let dir = std::env::temp_dir().join(format!("lulu-pso-{}", std::process::id()));
        let start = |dir: &Path| {
            let mut r = Renderer::open(None, &instance(None, all()), Some(shot_format()), Some(dir)).unwrap();
            let able = Cache::name(&r.adapter_h.get_info(), &[]).is_some() && !Cache::wants(&r.adapter_h).is_empty();
            let hit = r.kept;
            if let Some(h) = r.keep() {
                h.join().unwrap();
            }
            (able, hit)
        };
        let files = || std::fs::read_dir(&dir).unwrap().map(|f| f.unwrap().path()).collect::<Vec<_>>();
        let (able, hit) = start(&dir);
        assert!(!hit);
        if able {
            assert!(start(&dir).1 && start(&dir).1, "存了却没用上");
            let f = files();
            assert!(f.len() == 1 && f[0].extension().unwrap() == "bin", "{f:?}");
            std::fs::write(&f[0], b"broken").unwrap();
            assert!(!start(&dir).1 && start(&dir).1, "坏了以后没有重新存好");
            // 用着它时崩了：没有改回名字，下次就不再碰它
            std::fs::rename(&f[0], trial(&f[0])).unwrap();
            assert!(!start(&dir).1);
            // 驱动换了：旧的删掉
            let old = f[0].with_file_name(f[0].file_name().unwrap().to_string_lossy().rsplit_once('_').unwrap().0.to_string() + "_0.bin");
            std::fs::write(&old, b"").unwrap();
            std::fs::write(&f[0], b"broken").unwrap();
            start(&dir);
            assert_eq!(files(), f);
        }
        std::fs::remove_dir_all(&dir).unwrap();
        // 文件夹的位置上是一个文件：写不进去
        std::fs::write(&dir, b"").unwrap();
        assert!(!start(&dir).1);
        std::fs::remove_file(&dir).unwrap();
    }
}
