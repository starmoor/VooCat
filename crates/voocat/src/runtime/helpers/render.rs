//! 运行时整窗渲染组装、窗口定位与常驻气泡动作按钮命中点击辅助。

use super::super::*;

/// 画一整窗：猫加上它此刻的话。没有字体就只画猫，窗口大小不变。
/// 每一帧都是整窗，所以说话与收话时窗口不改尺寸，猫也不会上下跳；`relayout` 报给内核的
/// 头部位置里带着气泡区的 96，只有整窗才对得上。
#[cfg(test)]
pub(in crate::runtime) fn render(app: &App, pose: &Pose) -> io::Result<Frame> {
    render_rig_scene(app, &whisker_core::rig::RigPose::from_pose(pose)).map(|s| s.frame)
}

fn to_bubble_kind(kind: whisker_core::behavior::SpeechKind) -> whisker_render::bubble::BubbleKind {
    match kind {
        whisker_core::behavior::SpeechKind::Passive => whisker_render::bubble::BubbleKind::Passive,
        whisker_core::behavior::SpeechKind::Interactive => {
            whisker_render::bubble::BubbleKind::Interactive
        }
        whisker_core::behavior::SpeechKind::AckRequired => {
            whisker_render::bubble::BubbleKind::AckRequired
        }
    }
}

/// 按连续骨骼姿态画一整窗：猫加上它此刻的话（仅返回帧像素）。
pub(in crate::runtime) fn render_rig(
    app: &App,
    rig: &whisker_core::rig::RigPose,
) -> io::Result<Frame> {
    render_rig_scene(app, rig).map(|s| s.frame)
}

/// 按连续骨骼姿态画一整窗（含三档发言气泡与动作按钮命中区）。
pub(in crate::runtime) fn render_rig_scene(
    app: &App,
    rig: &whisker_core::rig::RigPose,
) -> io::Result<scene::Scene> {
    let now = app.clock.mono();
    let speech = app.font.as_ref().and_then(|_| {
        app.world.speech_bubble(now).map(|(text, kind)| {
            let mut bubble = whisker_render::bubble::SpeechBubble::new(text, to_bubble_kind(kind));
            if kind == whisker_core::behavior::SpeechKind::AckRequired
                && app.active_reminder.is_some()
                && app.world.bubble_reminder_id(now).is_some()
            {
                bubble = bubble.with_snooze("稍后10分");
            }
            bubble
        })
    });
    let onboard = app.world.onboard_visual();
    let occluders: Vec<_> = app
        .world
        .window_occluders()
        .into_iter()
        .map(|occ| whisker_core::behavior::WindowOccluder {
            rect: Rect::new(
                occ.rect.x.saturating_sub(app.world.pos.x),
                occ.rect.y.saturating_sub(app.world.pos.y),
                occ.rect.w,
                occ.rect.h,
            ),
            style: occ.style,
        })
        .collect();
    let use_sprite = onboard.is_none()
        && !app.world.is_departing()
        && app.world.cover_phase() == whisker_core::gaze::CoverPhase::Off;
    let sprite = use_sprite
        .then(|| app.mods.sprite_pack())
        .flatten()
        .map(|pack| {
            let behavior_key = mods::behavior_key(app.world.behavior());
            scene::SpriteOverlay {
                pack,
                behavior_key,
                phase: pack.phase_at(behavior_key, app.clock.mono().0),
            }
        });
    scene::render_rig_with_sprite(
        rig,
        &app.look,
        speech,
        onboard.as_ref(),
        app.font.as_ref(),
        app.scale,
        &occluders,
        crate::settings::shadow_style_to_render(app.settings.shadow_style),
        sprite,
    )
}

/// 开窗前的第一帧：默认姿态的猫站在整窗里，没有话，所以用不着字体。
/// 窗口按它的尺寸开，首帧上屏才不用改窗口大小。
pub(in crate::runtime) fn first_frame(look: &Look, scale: f32) -> io::Result<Frame> {
    scene::render(&Pose::default(), look, None, None, scale)
        .map(|scene| scene.frame)
        .map_err(|e| io::Error::other(format!("渲染失败：{e}")))
}

/// 开窗的位置是主屏上的窝：右下角往里留一点边。与换屏时搬窝用的是内核里同一个算法。
pub(in crate::runtime) fn default_pos(size: Point, primary: &Monitor) -> Point {
    whisker_core::behavior::home_nest(&primary.work, &Rect::new(0, 0, size.x, size.y))
}

/// 窗口落在这块屏幕上就用哪块显示器的下标。写死 0 会在副屏排前面时把窗口夹到别的屏。
pub(in crate::runtime) fn monitor_of(monitors: &[Monitor], pos: Point, size: Point) -> usize {
    let center = Rect::new(pos.x, pos.y, size.x, size.y).center();
    Monitor::index_containing(monitors, center).unwrap_or(0)
}

impl App {
    /// 光标是否命中当前帧气泡内的可点击动作按钮（如常驻提醒气泡的「知道了」按钮）。
    pub(super) fn bubble_action_at(
        &self,
        cursor: Point,
    ) -> Option<whisker_render::bubble::BubbleAction> {
        if self.bubble_actions.is_empty() {
            return None;
        }
        let scale = whisker_core::geom::safe_scale(self.scale);
        let lx = cursor.x.saturating_sub(self.world.pos.x) as f32 / scale;
        let ly = cursor.y.saturating_sub(self.world.pos.y) as f32 / scale;
        self.bubble_actions
            .iter()
            .find(|hit| hit.rect.contains(lx, ly))
            .map(|hit| hit.action)
    }

    /// 若窗口局部点击坐标命中常驻气泡动作按钮：命中「知道了」派发 `Event::BubbleAck`，
    /// 命中「稍后10分」则执行稍后 10 分钟提醒并记录日志，均清空当前命中区并返回 `true` 拦截拖拽。
    pub(in crate::runtime) fn try_ack_bubble_click(
        &mut self,
        x: i32,
        y: i32,
        events: &mut Vec<Event>,
    ) -> bool {
        const SNOOZE_MS: u64 = 10 * 60 * 1000;
        let screen_pos = Point::new(
            self.world.pos.x.saturating_add(x),
            self.world.pos.y.saturating_add(y),
        );
        match self.bubble_action_at(screen_pos) {
            Some(whisker_render::bubble::BubbleAction::Ack) => {
                self.bubble_actions.clear();
                events.push(Event::BubbleAck);
                true
            }
            Some(whisker_render::bubble::BubbleAction::Snooze) => {
                self.bubble_actions.clear();
                if self.snooze_active_reminder(SNOOZE_MS) {
                    self.logger
                        .info("reminder", "用户点击气泡按钮：稍后 10 分钟再提醒");
                }
                true
            }
            None => false,
        }
    }

    /// 光标是否压在猫身上可点像素或气泡动作按钮上（窗后遮挡矩形内一律视为穿透，气泡按钮优先）。
    pub(in crate::runtime) fn on_body(&self, cursor: Point) -> bool {
        if self.bubble_action_at(cursor).is_some() {
            return true;
        }
        if self
            .world
            .window_occluders()
            .iter()
            .any(|occ| occ.rect.contains(cursor))
        {
            return false;
        }
        self.frame.is_opaque_at(
            cursor.x.saturating_sub(self.world.pos.x),
            cursor.y.saturating_sub(self.world.pos.y),
        )
    }
}
