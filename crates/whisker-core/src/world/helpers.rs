//! `World` 的开箱步骤应用、朝向/注视/穿透同步、工作区选择与气泡文本裁剪辅助函数。

use super::*;

impl World {
    pub(super) fn apply_onboard_step(&mut self, step: OnboardStep) -> Vec<Effect> {
        let mut effects = Vec::new();
        if let Some(pos) = step.move_to {
            let pos = self.clamped(pos);
            if pos != self.pos {
                self.pos = pos;
                effects.push(Effect::MoveWindow { pos });
            }
        }
        if let Some(name) = step.save_name {
            effects.push(Effect::OnboardSaveName { name });
        }
        if step.save_llm {
            effects.push(Effect::OnboardSaveLlm);
        }
        if let Some(flags) = step.progress {
            effects.push(Effect::OnboardProgress(flags));
        }
        if step.finished
            && let Some(ob) = self.onboard.take()
        {
            if !ob.is_replay() {
                self.behavior.nest = self.clamped(ob.nest());
            }
            self.smoothed_pose = None;
            self.rig_blender.reset();
            self.current_rig = None;
        }
        effects
    }

    /// 定稿的焦点时段变成持久化效果。写不写盘由运行时决定。
    pub(super) fn usage_effects(&mut self) -> Vec<Effect> {
        self.perception
            .take_closed_spans()
            .into_iter()
            .map(Effect::RecordUsage)
            .collect()
    }

    pub(super) fn quit(&mut self, reason: &str) -> Vec<Effect> {
        self.quit = true;
        // 还在进行的那一段也落定，否则最后一次切换窗口之后的时间整段丢失。
        let mut effects = Vec::new();
        if let Some(now) = self.last_now {
            self.perception.interrupt(now);
            effects.extend(self.usage_effects());
        }
        effects.extend([
            Effect::Log {
                level: LogLevel::Info,
                target: "world".into(),
                message: format!("quit: {reason}"),
            },
            Effect::Quit { code: 0 },
        ]);
        effects
    }

    /// 瞬移、布局变更或切换开箱时清零速度与坠落状态，避免产生虚假惯性冲量。
    pub(super) fn reset_motion(&mut self) {
        self.prev_pos = self.pos;
        self.win_vel = [0.0, 0.0];
        self.fall_target_y = None;
        self.fall_vy = 0.0;
    }

    pub(super) fn wake_behavior(&mut self, now: MonoMs) {
        let ctx = BehaviorContext {
            perception: &self.perception,
            needs: self.stats.needs(),
            window: self.rect(),
            work: self.area(),
            scale: self.scale,
            peers: &self.peers,
        };
        self.behavior.wake(now, &ctx);
    }

    pub(super) fn perform_behavior(&mut self, behavior: Behavior, now: MonoMs) {
        let ctx = BehaviorContext {
            perception: &self.perception,
            needs: self.stats.needs(),
            window: self.rect(),
            work: self.area(),
            scale: self.scale,
            peers: &self.peers,
        };
        self.behavior.perform(behavior, now, &ctx);
    }

    /// 朝向只有一个事实源：发呆与盯着鼠标时是动画层跟着光标转出来的方向，行为层拿它算头的位置；
    /// 其余行为是行为层自己的方向，动画层跟着对齐，猫才不会睡着或敲着键盘翻身。
    pub(super) fn sync_facing(&mut self) {
        if self.behavior.has_heading() {
            self.anim.face(self.behavior.facing_left);
        } else {
            self.behavior.facing_left = self.anim.facing_left();
        }
    }

    /// 睡着时密码框聚焦不叫醒猫；若密码框一直没失焦而猫后来醒了，立刻补上捂眼。
    pub(super) fn sync_password_cover(&mut self, now: MonoMs) {
        if self.perception.password_focus
            && self.behavior.current != Behavior::Sleep
            && !self.cover.is_covering()
            && self.cover.set_password_focus(true, false, now)
        {
            self.behavior.stop_for_privacy(now);
        }
    }

    pub(super) fn sync_external_gaze(&mut self) {
        let target = self
            .explicit_look
            .or_else(|| self.behavior.peer_gaze_target());
        if self.gaze.external() != target {
            self.gaze.set_external(target);
        }
    }

    /// 点击穿透只在“已知光标压在透明处且没在拖动”时打开。光标位置未知时保持可点，
    /// 免得启动瞬间猫点不动。状态没变就不发效果。
    pub(super) fn sync_click_through(&mut self) -> Vec<Effect> {
        let want = self.cursor.is_some() && !self.dragging && !self.on_body;
        if want == self.click_through {
            vec![]
        } else {
            self.click_through = want;
            vec![Effect::SetClickThrough { on: want }]
        }
    }

    pub(super) fn cursor_near(&self) -> bool {
        self.cursor
            .is_some_and(|c| self.rect().inflated(NEAR_MARGIN).contains(c))
    }

    /// 窗口整个留在它所在的那块屏里。屏比窗口还小时贴左上角。
    /// 按并集夹的话，从高屏拖到矮屏时窗口可以停在矮屏下沿外面，整只猫不见了。
    pub(super) fn clamped(&self, pos: Point) -> Point {
        let rect = Rect::new(pos.x, pos.y, self.size.x, self.size.y);
        let area = pick_area(&self.areas, rect).unwrap_or(self.work);
        clamp_point(pos, &area, &rect)
    }

    /// 窗口换了屏就把窝搬过去。窝留在别的屏上，回窝只是走到这块屏的边上，睡在屏缝里。
    pub(super) fn move_nest_with_the_window(&mut self) {
        let area = self.area();
        if area == self.home_area {
            return;
        }
        self.home_area = area;
        if !area.contains(self.behavior.nest) {
            self.behavior.nest = home_nest(&area, &self.rect());
        }
    }
}

/// 挑窗口该算在哪块屏上：中心落在哪块就用哪块。
/// 落在屏与屏之间的缝里时，先看横坐标落在哪块屏的范围内，再看纵坐标。各屏高度不同时，
/// 从高屏往矮屏拖，窗口会先停在矮屏下沿以外，按横坐标认屏，猫才会被夹上矮屏而不是贴在高屏边上不动。
/// 都不落时取与窗口重叠面积最大的那块。
pub(super) fn pick_area(areas: &[Rect], window: Rect) -> Option<Rect> {
    let center = window.center();
    areas
        .iter()
        .copied()
        .find(|area| area.contains(center))
        .or_else(|| {
            areas
                .iter()
                .copied()
                .find(|area| center.x >= area.x && center.x < area.right())
        })
        .or_else(|| {
            areas
                .iter()
                .copied()
                .find(|area| center.y >= area.y && center.y < area.bottom())
        })
        .or_else(|| {
            areas
                .iter()
                .copied()
                .max_by_key(|area| overlap(*area, window))
        })
}

/// 两个矩形的重叠面积，不相交是 0。
pub(super) fn overlap(a: Rect, b: Rect) -> i64 {
    let w = i64::from(a.right().min(b.right())) - i64::from(a.x.max(b.x));
    let h = i64::from(a.bottom().min(b.bottom())) - i64::from(a.y.max(b.y));
    if w > 0 && h > 0 { w * h } else { 0 }
}

/// 帧率无关的指数平滑：把连续姿态参数向目标拉近，同时保留离散状态、眨眼、腮红与捂眼曲线精确不变。
pub(super) fn smooth_pose(
    prev: crate::pose::Pose,
    target: crate::pose::Pose,
    dt_ms: f32,
) -> crate::pose::Pose {
    let alpha = 1.0 - (-dt_ms / POSE_SMOOTH_TAU_MS).exp();
    let gaze_alpha = 1.0 - (-dt_ms / GAZE_SMOOTH_TAU_MS).exp();
    let lerp = |a: f32, b: f32, k: f32| a + (b - a) * k;
    let mut out = target;
    out.body_dx = lerp(prev.body_dx, target.body_dx, alpha);
    out.body_dy = lerp(prev.body_dy, target.body_dy, alpha);
    out.body_squash = lerp(prev.body_squash, target.body_squash, alpha);
    out.head_dx = lerp(prev.head_dx, target.head_dx, alpha);
    out.head_dy = lerp(prev.head_dy, target.head_dy, alpha);
    out.head_tilt = lerp(prev.head_tilt, target.head_tilt, alpha);
    out.ear_l = lerp(prev.ear_l, target.ear_l, alpha);
    out.ear_r = lerp(prev.ear_r, target.ear_r, alpha);
    out.gaze_x = lerp(prev.gaze_x, target.gaze_x, gaze_alpha);
    out.gaze_y = lerp(prev.gaze_y, target.gaze_y, gaze_alpha);
    out.tail_lift = lerp(prev.tail_lift, target.tail_lift, alpha);
    out.tail_wag = lerp(prev.tail_wag, target.tail_wag, alpha);
    for i in 0..4 {
        out.leg_dx[i] = lerp(prev.leg_dx[i], target.leg_dx[i], alpha);
        out.leg_lift[i] = lerp(prev.leg_lift[i], target.leg_lift[i], alpha);
    }
    for i in 0..2 {
        out.paw_lift[i] = lerp(prev.paw_lift[i], target.paw_lift[i], alpha);
    }
    out.sanitized()
}

/// 把一句话修进气泡：超过 [`MAX_SPEECH_CHARS`] 的截掉，留个省略号。按字数算，不按字节。
/// 运行时比较大模型的话与规则版的那句是不是同一句时也用它，比的是屏幕上看得到的那一句。
pub fn fit_speech(text: &str) -> String {
    let mut indices = text.char_indices();
    if let Some((cut, _)) = indices.nth(MAX_SPEECH_CHARS - 1)
        && indices.next().is_some()
    {
        let mut kept = String::with_capacity(cut + '…'.len_utf8());
        kept.push_str(&text[..cut]);
        kept.push('…');
        kept
    } else {
        text.to_string()
    }
}

#[cfg(test)]
mod helper_tests {
    use super::*;

    #[test]
    fn overlap_handles_extreme_disjoint_rects() {
        let a = Rect::new(i32::MIN, i32::MIN, 10, 10);
        let b = Rect::new(i32::MAX - 10, i32::MAX - 10, 10, 10);
        assert_eq!(overlap(a, b), 0);
    }
}
