//! 窗口地形快通道跟踪更新：复用最近一次慢通道遮挡栈对单个已跟踪窗口进行重裁与原位平台更新。

use super::*;

impl TerrainMap {
    /// 快通道复用最近一次慢通道中位于 `id` 之上的遮挡窗重新裁剪其顶边。
    /// 返回 `(新平台段, 上方是否存在遮挡窗)`；未知 `id` 返回空列表。
    pub fn clip_tracked_window(&self, id: SurfaceId, rect: Rect) -> (Vec<Platform>, bool) {
        if rect.w <= 0 || rect.h <= 0 {
            return (Vec::new(), false);
        }
        let Some(meta) = self.window_meta.iter().find(|m| m.id == id) else {
            return (Vec::new(), false);
        };
        let above = &self.occluders[..meta.occ_end.min(self.occluders.len())];
        let geom = BuildGeom::new(self.area, self.window, self.scale());
        let mut out = Vec::with_capacity(MAX_SEGMENTS_PER_WINDOW);
        build_window_platforms(id, rect, above, meta.stable_since, &geom, &mut out);
        (out, !above.is_empty())
    }

    /// 快通道确认某窗口合法平移/缩放后，原位同步其 `rect`、稳定锚点、遮挡矩形与平台段。
    /// 若矩形变化，同步重裁 Z 序位于其下方的窗口平台，并确保 `WorkFloor` 恒保留且总平台数不超上限。
    pub fn apply_tracked_update(
        &mut self,
        id: SurfaceId,
        rect: Rect,
        new_segs: &[Platform],
        now: MonoMs,
    ) {
        let s = self.scale();
        let tol = i64::from(scale_px(STABLE_TOL_PX, s));
        let Some(meta_idx) = self.window_meta.iter().position(|m| m.id == id) else {
            return;
        };
        let (old_rect, occ_end, stable_since) = {
            let meta = &mut self.window_meta[meta_idx];
            let old_rect = meta.rect;
            let (anchor, since) = next_stability(
                Some((meta.stable_anchor, meta.stable_since)),
                rect,
                tol,
                now,
            );
            meta.stable_anchor = anchor;
            meta.stable_since = since;
            meta.rect = rect;
            (old_rect, meta.occ_end, since)
        };
        if let Some(occ) = self.occluders.get_mut(occ_end) {
            *occ = rect;
        }
        let rect_changed = rect != old_rect;
        let work_floor = self.work_floor();
        let mut before = Vec::new();
        let mut after = Vec::new();
        for p in self.platforms.drain(..) {
            if p.id.is_work_floor() || p.id == id {
                continue;
            }
            let Some(p_idx) = self.window_meta.iter().position(|m| m.id == p.id) else {
                continue;
            };
            if p_idx < meta_idx {
                before.push(p);
            } else if !rect_changed {
                after.push(p);
            }
        }
        let mut id_segs: Vec<Platform> = new_segs
            .iter()
            .copied()
            .filter(|p| p.id == id && p.safe_l <= p.safe_r)
            .take(MAX_SEGMENTS_PER_WINDOW)
            .map(|p| Platform { stable_since, ..p })
            .collect();
        id_segs.sort_by_key(|p| (p.raw_l, p.raw_r, p.seg));
        for (i, seg) in id_segs.iter_mut().enumerate() {
            seg.seg = i as u8;
        }
        let cap = MAX_PLATFORMS.saturating_sub(1);
        if before.len() + id_segs.len() > cap {
            before.truncate(cap.saturating_sub(id_segs.len()));
        }
        let mut after_room = cap.saturating_sub(before.len() + id_segs.len());
        if rect_changed && after_room > 0 {
            let geom = BuildGeom::new(self.area, self.window, s);
            let mut seg_buf = Vec::with_capacity(MAX_SEGMENTS_PER_WINDOW);
            for m in &self.window_meta[meta_idx + 1..] {
                if after_room == 0 {
                    break;
                }
                seg_buf.clear();
                let above = &self.occluders[..m.occ_end.min(self.occluders.len())];
                build_window_platforms(m.id, m.rect, above, m.stable_since, &geom, &mut seg_buf);
                let take = seg_buf.len().min(after_room);
                after.extend(seg_buf.iter().take(take).copied());
                after_room -= take;
            }
        } else {
            after.truncate(after_room);
        }
        self.platforms.extend(before);
        self.platforms.extend(id_segs);
        self.platforms.extend(after);
        self.platforms.push(work_floor);
        self.bump_revision();
    }
}
