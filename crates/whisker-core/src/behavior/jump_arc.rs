//! 跳跃防往返记录：4 槽 LRU 近期平台表。

use crate::{terrain::SurfaceId, time::MonoMs};

const RECENT_SURFACE_SLOTS: usize = 4;
const RECENT_SURFACE_WINDOW_MS: u64 = 60_000;

/// 定长 4 槽 LRU 防乒乓往返记录：60 秒内曾落过的平台在自主跳跃抽样中权重乘 `0.2`，满槽时淘汰最久未访槽位。
#[derive(Debug, Clone, Default)]
pub(super) struct RecentSurfaces {
    slots: [Option<(SurfaceId, MonoMs)>; RECENT_SURFACE_SLOTS],
}

impl RecentSurfaces {
    pub fn record(&mut self, id: SurfaceId, now: MonoMs) {
        if let Some((_, ts)) = self.slots.iter_mut().flatten().find(|(sid, _)| *sid == id) {
            *ts = now;
            return;
        }
        if let Some(empty) = self.slots.iter_mut().find(|s| s.is_none()) {
            *empty = Some((id, now));
            return;
        }
        if let Some((idx, _)) = self
            .slots
            .iter()
            .enumerate()
            .min_by_key(|(_, s)| s.map_or(0, |(_, ts)| ts.0))
        {
            self.slots[idx] = Some((id, now));
        }
    }

    pub fn visited_recently(&self, id: SurfaceId, now: MonoMs) -> bool {
        self.slots.iter().any(|slot| {
            slot.is_some_and(|(sid, ts)| {
                sid == id && now >= ts && now.0.saturating_sub(ts.0) < RECENT_SURFACE_WINDOW_MS
            })
        })
    }

    pub fn clear(&mut self) {
        self.slots = [None; RECENT_SURFACE_SLOTS];
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recent_surfaces_evicts_oldest_timestamp_lru() {
        let mut r = RecentSurfaces::default();
        let ids: Vec<SurfaceId> = (1..=5)
            .map(|id| SurfaceId::WindowTop { id, pid: 1 })
            .collect();
        for (i, &id) in ids[..4].iter().enumerate() {
            r.record(id, MonoMs((i as u64 + 1) * 1000));
        }
        // 刷新最早的 id=1，此时最久未访变为 id=2。
        r.record(ids[0], MonoMs(5000));
        r.record(ids[4], MonoMs(6000));
        assert!(r.visited_recently(ids[0], MonoMs(7000)));
        assert!(!r.visited_recently(ids[1], MonoMs(7000)));
        assert!(r.visited_recently(ids[4], MonoMs(7000)));
    }
}
