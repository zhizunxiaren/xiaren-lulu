//! 显卡计时：每个通道开头和结尾各盖一个时间戳，过几帧读回来。显卡不支持时什么都不做。
use std::sync::atomic::{AtomicU8, Ordering};

use super::*;
use crate::base::meter::{add, Spans};

/// 一帧最多量多少个通道
const MAX: u32 = 48;
/// 同时在路上的帧数。都没读回来就跳过这一帧，不等显卡
const RING: usize = 4;

struct Slot {
    buf: wgpu::Buffer,
    names: Vec<&'static str>,
    /// 量的是第几次画、什么时候交给显卡的
    turn: u32,
    sent: f64,
    /// 0 空着，1 等显卡，2 可以读，3 读不了
    state: Arc<AtomicU8>,
}
/// 显卡画完的一张：第几次画，忙了多少毫秒；从交过去算起，过了多久动手、多久画完。
/// 显卡和处理器的钟不是从同一刻走起的，后两个数差着一个常数，只能互相比
#[derive(Clone, Copy, Debug)]
pub(super) struct Drawn {
    pub turn: u32,
    pub ms: f32,
    pub start: f64,
    pub end: f64,
}
pub(super) struct Clock {
    set: wgpu::QuerySet,
    resolve: wgpu::Buffer,
    slots: Vec<Slot>,
    /// 一个刻度多少毫秒
    tick: f32,
    /// 处理器这边的钟从什么时候走起
    zero: std::time::Instant,
}
impl Clock {
    /// 需要向显卡申请的功能，没有就是空的
    pub fn wants(ad: &wgpu::Adapter) -> wgpu::Features {
        ad.features() & wgpu::Features::TIMESTAMP_QUERY
    }
    pub fn new(dev: &wgpu::Device, queue: &wgpu::Queue) -> Option<Clock> {
        let tick = queue.get_timestamp_period() / 1e6;
        if !dev.features().contains(wgpu::Features::TIMESTAMP_QUERY) || tick <= 0.0 {
            return None;
        }
        let buf = |usage| dev.create_buffer(&wgpu::BufferDescriptor { label: Some("计时"), size: MAX as u64 * 16, usage, mapped_at_creation: false });
        use wgpu::BufferUsages as U;
        Some(Clock {
            set: dev.create_query_set(&wgpu::QuerySetDescriptor { label: Some("计时"), ty: wgpu::QueryType::Timestamp, count: MAX * 2 }),
            resolve: buf(U::QUERY_RESOLVE | U::COPY_SRC),
            slots: (0..RING).map(|_| Slot { buf: buf(U::COPY_DST | U::MAP_READ), names: vec![], turn: 0, sent: 0.0, state: Default::default() }).collect(),
            tick,
            zero: std::time::Instant::now(),
        })
    }
    pub fn ready(&self) -> bool {
        self.slots.iter().any(|s| s.state.load(Ordering::Acquire) == 0)
    }
    /// 第 k 个通道的时间戳写在哪
    pub fn stamp(&self, k: usize) -> Option<wgpu::RenderPassTimestampWrites<'_>> {
        ((k as u32) < MAX).then(|| wgpu::RenderPassTimestampWrites {
            query_set: &self.set,
            beginning_of_pass_write_index: Some(k as u32 * 2),
            end_of_pass_write_index: Some(k as u32 * 2 + 1),
        })
    }
    /// 所有通道录完以后，把时间戳抄进空着的缓冲
    pub fn copy(&self, enc: &mut wgpu::CommandEncoder, passes: usize) {
        let n = passes.min(MAX as usize) as u32;
        if let Some(s) = self.slots.iter().find(|s| s.state.load(Ordering::Acquire) == 0) {
            enc.resolve_query_set(&self.set, 0..n * 2, &self.resolve, 0);
            enc.copy_buffer_to_buffer(&self.resolve, 0, &s.buf, 0, n as u64 * 16);
        }
    }
    pub fn now(&self) -> f64 {
        self.zero.elapsed().as_secs_f64() * 1000.0
    }
    /// 提交以后调用，和 copy 用的是同一个缓冲。at 是交过去的时刻
    pub fn sent(&mut self, turn: u32, at: f64, mut names: Vec<&'static str>) {
        names.truncate(MAX as usize);
        if let Some(s) = self.slots.iter_mut().find(|s| s.state.load(Ordering::Acquire) == 0) {
            (s.names, s.turn, s.sent) = (names, turn, at);
            s.state.store(1, Ordering::Release);
            let st = s.state.clone();
            s.buf.map_async(wgpu::MapMode::Read, .., move |r| st.store(if r.is_ok() { 2 } else { 3 }, Ordering::Release));
        }
    }
    /// 收走已经读回来的帧
    pub fn collect(&mut self) -> Vec<(Drawn, Spans)> {
        let mut out = vec![];
        for s in &mut self.slots {
            let st = s.state.load(Ordering::Acquire);
            if st < 2 {
                continue;
            }
            if st == 2 {
                if let Ok(d) = s.buf.get_mapped_range(..) {
                    let t: Vec<u64> = d.chunks_exact(8).map(|b| u64::from_le_bytes(b.try_into().unwrap())).collect();
                    let mut l = vec![];
                    for (name, t) in s.names.iter().zip(t.chunks_exact(2)) {
                        // 有的驱动在换频率时会给出倒着走的时间，当成 0
                        let ms = t[1].saturating_sub(t[0]) as f32 * self.tick;
                        add(&mut l, name, if ms < 5000.0 { ms } else { 0.0 });
                    }
                    let at = |t: Option<&u64>| t.map_or(0.0, |t| *t as f64 * self.tick as f64 - s.sent);
                    let n = s.names.len() * 2;
                    let ms = l.iter().map(|s| s.1).sum();
                    out.push((Drawn { turn: s.turn, ms, start: at(t[..n].iter().min()), end: at(t[..n].iter().max()) }, l));
                }
                s.buf.unmap();
            }
            s.state.store(0, Ordering::Release);
        }
        out
    }
}
