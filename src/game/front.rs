//! 界面现在是什么样：开着哪一页、正显示着哪些话、放置工具选着什么。
//! 画在 hud.rs 和各页自己的文件里，按键在 mod.rs。这里的东西都不进存档，也不影响世界。
use super::{keys, settings};
use engine::content::lang::Program;

pub(crate) struct Toast {
    pub text: String,
    pub age: f32,
    pub n: u32,
}
pub struct Front {
    // ── 开着哪一页 ──
    pub paused: bool,
    /// 放置工具的清单
    pub menu: bool,
    /// 正看着背包里
    pub packing: bool,
    /// 打开的是见闻本，不是背包；看到第几页；上次看时发生过几件事、记了哪几条
    pub reading: bool,
    pub(super) leaf: usize,
    pub(super) told: Option<(usize, Vec<String>)>,
    pub map: bool,
    /// 地图的底图，第一次打开时算
    pub(super) chart: Vec<(f32, f32, f32, [f32; 4])>,
    pub help: bool,
    /// 主菜单里打开了选章节那一页
    pub picking: bool,
    pub(super) page: settings::Page,
    pub(super) keypage: keys::Page,
    // ── 正显示着什么 ──
    /// 玩家没有收起界面
    pub hud: bool,
    /// 远距离移动后画面从黑里亮起来
    pub(super) veil: f32,
    pub stats: String,
    pub notice: String,
    pub(crate) toasts: Vec<Toast>,
    pub(crate) cheer: Option<(String, f32)>,
    /// 内容文件里现在有哪些错
    pub(crate) errors: Vec<String>,
    /// 上次没存成是为什么；已经为这个拦过一次要走的人
    pub(super) unsaved: Option<String>,
    pub(super) warned: bool,
    // ── 选着什么，等着再按一次确认什么 ──
    /// 放置工具选中的物体
    pub place: usize,
    pub(crate) placeable: Vec<(String, String)>,
    pub(crate) new_ask: f32,
    pub(super) reset_ask: f32,
}
impl Front {
    pub fn new(errors: Vec<String>) -> Front {
        Front {
            paused: false,
            menu: false,
            packing: false,
            reading: false,
            leaf: 0,
            told: None,
            map: false,
            chart: vec![],
            help: false,
            picking: false,
            page: Default::default(),
            keypage: Default::default(),
            hud: true,
            veil: 0.0,
            stats: String::new(),
            notice: String::new(),
            toasts: vec![],
            cheer: None,
            errors,
            unsaved: None,
            warned: false,
            place: 0,
            placeable: vec![],
            new_ask: 0.0,
            reset_ask: 0.0,
        }
    }
    /// 进了另一个世界：开着的页都合上，说过的话都收走。帮助、设置和收起界面照旧
    pub(super) fn enter(&mut self) {
        self.shut();
        (self.paused, self.told, self.cheer) = (false, None, None);
        self.toasts.clear();
    }
    /// 合上挡在眼前的页：清单、背包、见闻本、地图
    pub(super) fn shut(&mut self) {
        (self.menu, self.packing, self.map) = (false, false, false);
    }
    /// 正翻着清单、背包或见闻本
    pub(super) fn busy(&self) -> bool {
        self.menu || self.packing
    }
    /// 有一页挡在眼前，要用鼠标点
    pub(super) fn open(&self) -> bool {
        self.busy() || self.map || self.paused
    }
    /// 过了一帧：话过一阵就收走，黑幕亮起来，没再按一次的就不等了
    pub(super) fn pass(&mut self, dt: f32) {
        self.reset_ask -= dt;
        self.new_ask -= dt;
        self.veil -= dt * 1.6;
        self.age(dt);
    }
    pub(super) fn age(&mut self, dt: f32) {
        self.toasts.iter_mut().for_each(|t| t.age += dt);
        self.toasts.retain(|t| t.age < 6.0);
    }
    /// 同一句话刚说过就只记一次数
    pub(super) fn say(&mut self, text: String) {
        if let Some(t) = self.toasts.iter_mut().find(|t| t.text == text && t.age < 5.0) {
            t.n += 1;
            t.age = t.age.min(0.4);
            return;
        }
        self.toasts.push(Toast { text, age: 0.0, n: 1 });
        if self.toasts.len() > 6 {
            self.toasts.remove(0);
        }
    }
    /// 放置工具能放的东西；选着的那样还在就接着选着
    pub(super) fn stock(&mut self, pg: &Program) {
        let now = self.placeable.get(self.place).map_or("crate".into(), |a| a.0.clone());
        self.placeable = pg.order.iter().map(|n| (n.clone(), pg.assets[n].title.clone())).collect();
        self.place = self.placeable.iter().position(|a| a.0 == now).unwrap_or(0);
    }
}
