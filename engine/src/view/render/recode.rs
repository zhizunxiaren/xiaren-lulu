//! 玩着的时候换显卡程序：改过的 WGSL 先查写得对不对，再在后台编好，两帧之间换上。
//! 写错了就照旧画，只说错在哪个文件哪一行。
use std::sync::mpsc::{channel, Receiver, TryRecvError};

use super::setup::{module, ui_pipe, Pipes, CODE};
use super::*;

/// 两份程序的文件名，次序和 `CODE` 一样
pub const NAMES: [&str; 2] = ["scene.wgsl", "post.wgsl"];

type Made = Result<(Pipes, wgpu::RenderPipeline), String>;
pub(super) struct Redo(Receiver<Made>);

/// 编进程序里的那两份
pub fn code() -> [String; 2] {
    CODE.map(String::from)
}
/// 写得对不对。不用显卡
pub fn proof(name: &str, s: &str) -> Result<(), String> {
    use wgpu::naga::valid::{Capabilities, ValidationFlags, Validator};
    let m = wgpu::naga::front::wgsl::parse_str(s).map_err(|e| {
        let at = e.location(s).map_or(0, |l| l.line_number);
        format!("{name}:{at} {}", e.message())
    })?;
    let r = Validator::new(ValidationFlags::all(), Capabilities::default()).validate(&m);
    r.map(|_| ()).map_err(|e| {
        let at = e.location(s).map_or(0, |l| l.line_number);
        // 一层层的原因都写出来，最里面那句才说得清
        let mut why = e.as_inner().to_string();
        let mut x: &dyn std::error::Error = e.as_inner();
        while let Some(y) = x.source() {
            why += &format!("：{y}");
            x = y;
        }
        format!("{name}:{at} {why}")
    })
}
impl Renderer {
    /// 换成这两份。在后台编，好了没有问 `recoded`
    pub fn recode(&mut self, code: [String; 2]) {
        self.coded = code.clone();
        let (tx, rx) = channel();
        let (dev, fmt, forms) = (self.dev.clone(), self.format, self.forms.clone());
        let job = move || {
            crate::base::os::later();
            let made = (|| {
                NAMES.iter().zip(&code).try_for_each(|(n, s)| proof(n, s))?;
                // 查不出来的错（少了入口、接口对不上）由显卡这边报，别当成显卡坏了
                let errors = dev.push_error_scope(wgpu::ErrorFilter::Validation);
                let (scene, post) = (module(&dev, &code[0]), module(&dev, &code[1]));
                let p = forms.pipes(&dev, fmt, &scene, &post, None, None);
                let ui = ui_pipe(&dev, fmt, &post, &forms.post, &forms.tex, None);
                match pollster::block_on(errors.pop()) {
                    Some(e) => Err(format!("显卡程序接不上：{e}")),
                    None => Ok((p, ui)),
                }
            })();
            let _ = tx.send(made);
        };
        if std::thread::Builder::new().name("recode".into()).stack_size(16 << 20).spawn(job).is_ok() {
            self.redo = Some(Redo(rx));
        }
    }
    /// 最近一次要换成的是哪两份；没换过就是编进程序里的
    pub fn coded(&self) -> &[String; 2] {
        &self.coded
    }
    pub fn recoding(&self) -> bool {
        self.redo.is_some()
    }
    /// 编好了就换上。返回这一次的结果，还没好是 None
    pub fn recoded(&mut self) -> Option<Result<(), String>> {
        let r = match self.redo.as_ref()?.0.try_recv() {
            Err(TryRecvError::Empty) => return None,
            Err(TryRecvError::Disconnected) => Err("显卡程序没编成".into()),
            Ok(Err(e)) => Err(e),
            Ok(Ok((p, ui))) => {
                (self.p, self.hands.pipe) = (p, ui);
                Ok(())
            }
        };
        self.redo = None;
        Some(r)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn mistakes_name_the_line() {
        for (n, s) in NAMES.iter().zip(code()) {
            proof(n, &s).unwrap_or_else(|e| panic!("{e}"));
        }
        let e = proof("a.wgsl", "fn f() -> f32 {\n  return 1.0 +;\n}").unwrap_err();
        assert!(e.starts_with("a.wgsl:2 "), "{e}");
        let e = proof("a.wgsl", "fn f() -> f32 {\n  let x = 1.0;\n  return vec2f(x, x);\n}").unwrap_err();
        assert!(e.starts_with("a.wgsl:") && !e.starts_with("a.wgsl:0"), "{e}");
    }
}
