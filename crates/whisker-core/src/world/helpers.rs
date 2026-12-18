//! `World` 的开箱步骤应用、声音门控、退出编排、朝向/注视/穿透同步、工作区选择与气泡裁剪辅助函数。
//! 子模块导航：动作单调步进、落地与照顾变体门控 `step`。

mod step;

use super::*;

impl World {
    pub(super) fn apply_onboard_act_affect(&mut self, act: OnboardAct) {
        use crate::affect::AffectChannel;
        match act {
            OnboardAct::Flee => self.affect.apply_impulse(AffectChannel::Fear, 0.75),
            OnboardAct::Calm => {
                self.affect.apply_impulse(AffectChannel::Fear, -0.45);
                self.affect.apply_impulse(AffectChannel::Joy, 0.15);
            }
            _ => {}
        }
    }

    /// 经由 `SoundGate` 校验静默门控与冷却节流后产出 `Effect::PlaySound`。
    pub(super) fn try_emit_sound(
        &mut self,
        cue: SoundCue,
        gain: f32,
        now: MonoMs,
    ) -> Option<Effect> {
        let ctx = SoundGateContext {
            quiet: self.perception.has_fullscreen(),
            do_not_disturb: self.do_not_disturb || self.pomodoro.is_quiet_focus(),
            password_focus: self.perception.password_focus || self.cover.is_active(),
            onboarding: self.onboard.is_some(),
        };
        self.sound_gate.try_emit(cue, gain, now, ctx)
    }

    pub(super) fn apply_onboard_step(&mut self, step: OnboardStep, now: MonoMs) -> Vec<Effect> {
        let mut effects = Vec::new();
        if let Some(meta) = step.note_meta {
            self.breed = meta.breed;
            self.age_months = crate::stats::sanitize_age(meta.age_months);
        }
        if let Some(act) = step.entered_act {
            self.apply_onboard_act_affect(act);
        }
        if let Some(pos) = step.move_to {
            let pos = self.clamped(pos);
            if pos != self.pos {
                self.pos = pos;
                effects.push(Effect::MoveWindow { pos });
            }
        }
        if let Some((cue, gain)) = step.sound
            && let Some(fx) = self.try_emit_sound(cue, gain, now)
        {
            effects.push(fx);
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
            self.last_tick_at = None;
            self.behavior.reset_clock();
            self.stage_prop.clear();
            self.rig_blender.reset();
            self.current_rig = None;
            self.calibrate_support_after_restore();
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

    pub(super) fn request_quit(&mut self, reason: &str, now: MonoMs) -> Vec<Effect> {
        if self.quit {
            return vec![];
        }
        // 二次点击退出或开箱流程中不播放关门演出，立刻退出避免拖延或卡住用户。
        if self.depart.is_some() || self.onboard.is_some() {
            self.depart = None;
            return self.quit(reason);
        }
        let was_held = self.behavior.is_held();
        self.behavior.cancel_occlusion_in_place(now);
        self.behavior.cancel_physical(now);
        self.clear_support();
        self.landing_fx_ms = None;
        self.last_tick_at = Some(now);
        self.last_tick = now;
        let facing_left = self.anim.facing_left();
        let theme = crate::depart::DepartTheme::pick(self.behavior.local_hour(), self.seed ^ now.0);
        let depart = DepartState::with_theme(now, reason.to_string(), facing_left, theme);
        self.stage_prop.set_direct(depart.stage_prop());
        self.depart = Some(depart);
        self.rig_blender.reset();
        self.current_rig = None;
        let mut effects = Vec::new();
        self.flush_peek_restore(&mut effects);
        if was_held {
            effects.push(Effect::CaptureMouse { on: false });
        }
        effects.push(Effect::Present);
        effects
    }

    pub(super) fn quit(&mut self, reason: &str) -> Vec<Effect> {
        self.depart = None;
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

    /// 同步内核最近已知的单调时钟（仅向前推进，不触发任何 `dt` 积分），供 `Event::Windows` 或热重载前对齐时间戳。
    pub fn note_mono(&mut self, now: MonoMs) {
        self.bump_mono(now);
    }

    /// 单调推进已见到的最大单调时刻（倒退时忽略，不回写）。
    pub(super) fn bump_mono(&mut self, now: MonoMs) {
        if self.last_mono.is_none_or(|prev| now > prev) {
            self.last_mono = Some(now);
        }
    }

    /// 以当前世界快照构造只读 `BehaviorContext` 并可变借用 `self.behavior` 执行回调，避免重复拼装。
    pub(super) fn with_behavior<R>(
        &mut self,
        f: impl FnOnce(&mut BehaviorState, &BehaviorContext<'_>) -> R,
    ) -> R {
        let now = self.last_mono.unwrap_or_default();
        let rect = Rect::new(self.pos.x, self.pos.y, self.size.x, self.size.y);
        let area = self.area();
        let quiet_focus = self.pomodoro.is_quiet_focus();
        let dnd_span = if quiet_focus {
            None
        } else {
            self.dnd_blank_span()
        };
        let jump_envelope = self.effective_jump_envelope();
        let max_jump_hops = self.effective_max_jump_hops();
        let action_weights = self.effective_action_weights(now);
        let use_fixed_action_weights = self.debug.use_fixed_action_weights;
        let window_pass_mode = self.debug.window_pass_mode;
        let allow_pass_without_exit = self.debug.allow_pass_without_exit;
        let ctx = BehaviorContext {
            perception: &self.perception,
            needs: self.stats.needs(),
            personality: self.personality,
            age_months: self.age_months,
            window: rect,
            work: area,
            scale: self.scale,
            peers: &self.peers,
            terrain: &self.terrain,
            support: self.support,
            window_terrain: self.window_terrain,
            do_not_disturb: self.do_not_disturb || quiet_focus,
            dnd_span,
            jump_envelope,
            max_jump_hops,
            action_weights,
            use_fixed_action_weights,
            window_pass_mode,
            allow_pass_without_exit,
            affect: self.affect,
        };
        f(&mut self.behavior, &ctx)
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

    /// 若非拖拽打断探头后猫脚仍位于背景墙前原遮挡窗内部，退回窗外安全 `retreat_x` 并返回移动效果。
    pub(super) fn restore_peek_pos_if_enclosed(
        &mut self,
        win_id: crate::terrain::SurfaceId,
        retreat_x: i32,
    ) -> Option<Effect> {
        let crate::terrain::SurfaceId::WindowTop { id, pid } = win_id else {
            return None;
        };
        let win_rect = crate::terrain::find_floating_window(
            &self.perception.windows,
            id,
            pid,
            self.area(),
            self.scale,
        )?
        .rect;
        let rect = self.rect();
        let cur_fx = self.pos.x.saturating_add(crate::terrain::half_win_w(&rect));
        let (pl, pr) = crate::terrain::padded_blocker_x(win_rect, self.scale);
        if cur_fx > pl && cur_fx < pr {
            let pos = self.clamped(Point::new(retreat_x, self.pos.y));
            if pos != self.pos {
                self.pos = pos;
                return Some(Effect::MoveWindow { pos });
            }
        }
        None
    }

    /// 消费挂起的探头退回坐标并按需追加 `MoveWindow`。
    pub(super) fn flush_peek_restore(&mut self, effects: &mut Vec<Effect>) {
        if let Some((win_id, rx)) = self.behavior.take_peek_restore()
            && let Some(mv) = self.restore_peek_pos_if_enclosed(win_id, rx)
        {
            effects.push(mv);
        }
    }

    /// 睡着/拖拽/下落/跳跃时密码框聚焦不中断；若密码框一直没失焦而猫回到普通态，立刻补上捂眼。
    pub(super) fn sync_password_cover(&mut self, now: MonoMs) {
        if self.perception.password_focus
            && !self.behavior.suppresses_password_cover()
            && !self.cover.is_covering()
            && self.cover.set_password_focus(true, false, now)
        {
            self.behavior.stop_for_privacy(now);
        }
    }

    pub(super) fn sync_external_gaze(&mut self) {
        if self.gaze.external() != self.explicit_look {
            self.gaze.set_external(self.explicit_look);
        }
    }

    /// 点击穿透只在“已知光标压在透明处且没在拖动”时打开。光标位置未知时保持可点，
    /// 免得启动瞬间猫点不动。状态没变就不发效果。
    pub(super) fn sync_click_through(&mut self) -> Vec<Effect> {
        let want = self.cursor.is_some() && !self.behavior.is_held() && !self.on_body;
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
pub(super) fn pick_area_idx(areas: &[Rect], window: Rect) -> usize {
    let center = window.center();
    areas
        .iter()
        .position(|area| area.contains(center))
        .or_else(|| {
            areas
                .iter()
                .position(|area| center.x >= area.x && center.x < area.right())
        })
        .or_else(|| {
            areas
                .iter()
                .position(|area| center.y >= area.y && center.y < area.bottom())
        })
        .or_else(|| {
            areas
                .iter()
                .enumerate()
                .max_by_key(|(_, area)| overlap(**area, window))
                .map(|(idx, _)| idx)
        })
        .unwrap_or(0)
}

pub(super) fn pick_area(areas: &[Rect], window: Rect) -> Option<Rect> {
    if areas.is_empty() {
        None
    } else {
        areas.get(pick_area_idx(areas, window)).copied()
    }
}

/// 两个矩形的重叠面积，不相交是 0。
pub(super) fn overlap(a: Rect, b: Rect) -> i64 {
    let w = i64::from(a.right().min(b.right())) - i64::from(a.x.max(b.x));
    let h = i64::from(a.bottom().min(b.bottom())) - i64::from(a.y.max(b.y));
    if w > 0 && h > 0 { w * h } else { 0 }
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

    #[test]
    fn onboard_note_meta_syncs_world_and_skips_replay() {
        use crate::{
            onboard::{OnboardAct, OnboardInput},
            stats::{Breed, MAX_AGE_MONTHS, age_from_seed},
        };
        let work = Rect::new(0, 0, 1920, 1040);
        let mut world = World::new(Point::new(100, 100), Point::new(192, 288), work, 1);
        world.handle(Event::OnboardStart {
            act: OnboardAct::Package,
            replay: false,
            name: String::new(),
            now: MonoMs(0),
        });
        world.handle(Event::OnboardInput {
            input: OnboardInput::SetNoteMeta {
                breed: Breed::Ragdoll,
                age_months: 999.0,
            },
        });
        assert_eq!(world.breed(), Breed::Ragdoll);
        assert_eq!(world.age_months(), MAX_AGE_MONTHS);

        world.handle(Event::OnboardInput {
            input: OnboardInput::ShuffleNote { seed: 7 },
        });
        let expected_breed = Breed::from_seed(7);
        let expected_age = age_from_seed(7);
        assert_eq!(world.breed(), expected_breed);
        assert_eq!(world.age_months(), expected_age);

        // 重播模式下修改便签不得覆盖 World 既有品种与月龄。
        world.handle(Event::OnboardStart {
            act: OnboardAct::Package,
            replay: true,
            name: String::new(),
            now: MonoMs(100),
        });
        world.handle(Event::OnboardInput {
            input: OnboardInput::SetNoteMeta {
                breed: Breed::Siamese,
                age_months: 6.0,
            },
        });
        world.handle(Event::OnboardInput {
            input: OnboardInput::ShuffleNote { seed: 99 },
        });
        assert_eq!(world.breed(), expected_breed);
        assert_eq!(world.age_months(), expected_age);
    }
}
