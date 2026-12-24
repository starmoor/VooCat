//! 独立发言气泡弹窗管理：按纯系统 DPI 排版渲染、随猫头动态定位与贴边夹紧、支持上下翻边及按钮点击回传。

use whisker_core::{
    behavior::SpeechKind,
    event::Event,
    geom::{Point, Rect, safe_scale},
    pose::{CAT_TOP, SCENE_SIZE},
    rig::RigPose,
    time::MonoMs,
};
use whisker_render::bubble::{
    self, BubbleAction, BubbleHit, BubbleKind, BubbleSkin, BubbleStyle, BubbleTailSide,
    POPOVER_MAX_HEIGHT, POPOVER_MAX_TEXT_WIDTH, PopoverMeasure, SpeechBubble,
};

use super::super::*;
use super::render::to_bubble_kind;
use super::render_overlays::scene_style_from_settings;

/// 独立气泡距显示器工作区四边的最小留白（逻辑像素）。
const WORK_MARGIN_LOGICAL: f32 = 8.0;
/// 独立气泡尾尖与猫耳朵（或猫脚底）之间的视觉空隙（逻辑像素）。
const HEAD_GAP_LOGICAL: f32 = 4.0;
/// 「稍后10分」按钮对应的推迟时长（毫秒）。
const SNOOZE_MS: u64 = 10 * 60 * 1000;

/// 独立气泡在屏幕上的计算结果。
#[derive(Debug, Clone, Copy, PartialEq)]
pub(in crate::runtime) struct PopoverPlacement {
    /// 独立气泡窗口左上角的物理屏幕坐标。
    pub pos: Point,
    /// 尾尖在气泡局部逻辑坐标系中的水平位置（已按圆角内侧安全区夹紧）。
    pub tail_x: f32,
    /// 尾巴附着在底边（气泡在猫上方）还是顶边（气泡翻至猫下方）。
    pub tail_side: BubbleTailSide,
}

#[derive(Debug, Clone, PartialEq)]
struct MeasureCache {
    text: String,
    kind: BubbleKind,
    snooze_label: Option<String>,
    measure: PopoverMeasure,
}

impl MeasureCache {
    fn matches(&self, text: &str, kind: BubbleKind, snooze_label: Option<&str>) -> bool {
        self.text == text && self.kind == kind && self.snooze_label.as_deref() == snooze_label
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct RenderKey {
    text: String,
    kind: BubbleKind,
    snooze_label: Option<String>,
    skin: BubbleSkin,
    dpi_bits: u32,
    tail_side: BubbleTailSide,
    tail_x_px: i32,
}

impl RenderKey {
    #[allow(clippy::too_many_arguments)]
    fn matches(
        &self,
        text: &str,
        kind: BubbleKind,
        snooze_label: Option<&str>,
        skin: BubbleSkin,
        dpi_bits: u32,
        tail_side: BubbleTailSide,
        tail_x_px: i32,
    ) -> bool {
        self.text == text
            && self.kind == kind
            && self.snooze_label.as_deref() == snooze_label
            && self.skin == skin
            && self.dpi_bits == dpi_bits
            && self.tail_side == tail_side
            && self.tail_x_px == tail_x_px
    }
}

/// 运行时持有的独立发言气泡缓存状态，避免每帧重复排版、分配与无效 Win32 调用。
#[derive(Debug, Default)]
pub(in crate::runtime) struct StandaloneBubbleState {
    pub(super) visible: bool,
    pos: Point,
    dpi_scale: f32,
    kind: BubbleKind,
    actions: Vec<BubbleHit>,
    measure_cache: Option<MeasureCache>,
    last_key: Option<RenderKey>,
    last_head_canvas_x: Option<f32>,
}

/// 将尾尖水平逻辑坐标夹紧到圆角内侧安全区（与 `whisker_render::bubble::paint` 保持同口径）。
fn clamp_tail_x(raw_tail_x: f32, logical_w: f32, style: &BubbleStyle) -> f32 {
    if !raw_tail_x.is_finite() {
        return logical_w * 0.5;
    }
    let min_x = style.radius + style.tail_half;
    let max_x = logical_w - style.radius - style.tail_half;
    if max_x >= min_x {
        raw_tail_x.clamp(min_x, max_x)
    } else {
        logical_w * 0.5
    }
}

/// 根据气泡逻辑尺寸、纯系统 DPI、猫头/猫底屏幕坐标与显示器工作区计算独立气泡窗口位置及动态尾巴参数。
pub(in crate::runtime) fn compute_popover_placement(
    logical_w: f32,
    logical_h: f32,
    dpi_scale: f32,
    head_x: i32,
    ear_top_y: i32,
    cat_bottom_y: i32,
    work: Rect,
) -> PopoverPlacement {
    let style = BubbleStyle::default();
    let dpi = safe_scale(dpi_scale);
    let phys_w = (logical_w * dpi).round().max(1.0) as i32;
    let phys_h = (logical_h * dpi).round().max(1.0) as i32;
    let margin = (WORK_MARGIN_LOGICAL * dpi).round() as i32;
    let gap = (HEAD_GAP_LOGICAL * dpi).round() as i32;

    let min_x = work.x.saturating_add(margin);
    let max_x = work
        .x
        .saturating_add(work.w)
        .saturating_sub(margin)
        .saturating_sub(phys_w)
        .max(min_x);
    let desired_x = head_x.saturating_sub(phys_w / 2);
    let win_x = desired_x.clamp(min_x, max_x);
    let raw_tail_x = head_x.saturating_sub(win_x) as f32 / dpi;
    let tail_x = clamp_tail_x(raw_tail_x, logical_w, &style);

    let min_y = work.y.saturating_add(margin);
    let work_bottom = work.y.saturating_add(work.h).saturating_sub(margin);
    let max_y = work_bottom.saturating_sub(phys_h).max(min_y);
    let above_y = ear_top_y.saturating_sub(gap).saturating_sub(phys_h);

    let (win_y, tail_side) = if above_y >= min_y {
        (above_y.clamp(min_y, max_y), BubbleTailSide::Bottom)
    } else {
        let space_above = ear_top_y.saturating_sub(min_y);
        let space_below = work_bottom.saturating_sub(cat_bottom_y);
        if space_below >= phys_h.saturating_add(gap) || space_below > space_above {
            let below_y = cat_bottom_y.saturating_add(gap);
            (below_y.clamp(min_y, max_y), BubbleTailSide::Top)
        } else {
            (min_y, BubbleTailSide::Bottom)
        }
    };

    PopoverPlacement {
        pos: Point::new(win_x, win_y),
        tail_x,
        tail_side,
    }
}

impl App {
    /// 当前实例是否启用独立发言气泡弹窗（有真实窗口且平台支持独立分层气泡）。
    pub(in crate::runtime) fn uses_standalone_bubble(&self) -> bool {
        self.surface.is_some() && self.platform.supports_standalone_bubble()
    }

    /// 隐藏独立发言气泡弹窗并清空本地缓存状态。
    pub(in crate::runtime) fn hide_standalone_bubble(&mut self) {
        if self.standalone_bubble.visible {
            self.platform.hide_speech_bubble();
            self.standalone_bubble.visible = false;
        }
        self.standalone_bubble.actions.clear();
        self.standalone_bubble.last_key = None;
    }

    /// 在 `Effect::Present` 阶段按纯系统 DPI 同步独立发言气泡窗口；无发言或被抑制时隐藏。
    pub(in crate::runtime) fn sync_standalone_bubble(
        &mut self,
        rig: &RigPose,
        now: MonoMs,
    ) -> io::Result<()> {
        if !self.uses_standalone_bubble() {
            return Ok(());
        }
        let raw_x = rig.head_in_canvas().0;
        let head_canvas_x = if raw_x.is_finite() {
            raw_x
        } else {
            SCENE_SIZE.0 * 0.5
        };
        self.standalone_bubble.last_head_canvas_x = Some(head_canvas_x);
        self.sync_standalone_bubble_at(head_canvas_x, now)
    }

    /// 在 `Effect::MoveWindow` 或按钮操作后立即同步独立气泡位置与显隐。
    pub(in crate::runtime) fn reposition_standalone_bubble(&mut self) -> io::Result<()> {
        if !self.uses_standalone_bubble() || !self.standalone_bubble.visible {
            return Ok(());
        }
        let head_canvas_x = self
            .standalone_bubble
            .last_head_canvas_x
            .filter(|v| v.is_finite())
            .unwrap_or(SCENE_SIZE.0 * 0.5);
        self.sync_standalone_bubble_at(head_canvas_x, self.clock.mono())
    }

    fn sync_standalone_bubble_at(&mut self, head_canvas_x: f32, now: MonoMs) -> io::Result<()> {
        let onboard = self.world.onboard_visual();
        let speech_opt = self.world.speech_bubble(now);
        // 与 `scene::bubble::place_bubble` 保持一致：第三幕铭牌占区时抑制「点铭牌开始刻」提示。
        let suppress_hint = onboard
            .as_ref()
            .and_then(|ob| ob.tag.as_ref())
            .is_some_and(|tag| tag.dimmed && speech_opt.is_some_and(|(t, _)| t == "点铭牌开始刻"));

        let Some((text_ref, speech_kind)) =
            speech_opt.filter(|(t, _)| !suppress_hint && !t.trim().is_empty())
        else {
            self.hide_standalone_bubble();
            return Ok(());
        };
        let Some(font) = self.font.as_ref() else {
            self.hide_standalone_bubble();
            return Ok(());
        };

        let kind = to_bubble_kind(speech_kind);
        let snooze_label = (speech_kind == SpeechKind::AckRequired
            && self.active_reminder.is_some()
            && self.world.bubble_reminder_id(now).is_some())
        .then_some("稍后10分");

        let style = BubbleStyle::default();
        let measured = if let Some(cache) = self.standalone_bubble.measure_cache.as_ref()
            && cache.matches(text_ref, kind, snooze_label)
        {
            cache.measure
        } else {
            let mut msg = SpeechBubble::new(text_ref, kind);
            if let Some(label) = snooze_label {
                msg = msg.with_snooze(label);
            }
            let m = bubble::measure_popover(msg, font, &style);
            self.standalone_bubble.measure_cache = Some(MeasureCache {
                text: text_ref.to_string(),
                kind,
                snooze_label: snooze_label.map(str::to_string),
                measure: m,
            });
            m
        };

        let skin = scene_style_from_settings(&self.settings).bubble_skin;
        let dpi = safe_scale(self.surface.as_ref().map_or(1.0, |s| s.dpi_scale()));
        let dpi_bits = dpi.to_bits();

        let pet_scale = safe_scale(self.scale);
        let head_x = self
            .world
            .pos
            .x
            .saturating_add((head_canvas_x * pet_scale).round() as i32);
        let ear_top_y = self
            .world
            .pos
            .y
            .saturating_add((CAT_TOP * pet_scale).round() as i32);
        let cat_bottom_y = self
            .world
            .pos
            .y
            .saturating_add((SCENE_SIZE.1 * pet_scale).round() as i32);
        let work = self
            .monitors
            .get(self.monitor)
            .map(|m| m.work)
            .unwrap_or_else(|| self.world.work());

        let placement = compute_popover_placement(
            measured.width,
            measured.height,
            dpi,
            head_x,
            ear_top_y,
            cat_bottom_y,
            work,
        );
        let tail_x_px = placement.tail_x.round() as i32;

        if self.standalone_bubble.visible
            && self.standalone_bubble.last_key.as_ref().is_some_and(|k| {
                k.matches(
                    text_ref,
                    kind,
                    snooze_label,
                    skin,
                    dpi_bits,
                    placement.tail_side,
                    tail_x_px,
                )
            })
        {
            if self.standalone_bubble.pos != placement.pos {
                self.platform.move_speech_bubble(placement.pos)?;
                self.standalone_bubble.pos = placement.pos;
            }
            return Ok(());
        }

        let mut msg = SpeechBubble::new(text_ref, kind);
        if let Some(label) = snooze_label {
            msg = msg.with_snooze(label);
        }
        let rendered = bubble::render_speech_popover(
            msg,
            font,
            measured.font_size,
            POPOVER_MAX_TEXT_WIDTH,
            dpi,
            &style,
            Some(POPOVER_MAX_HEIGHT),
            skin,
            Some(placement.tail_x),
            placement.tail_side,
        )?;
        let clickable = kind != BubbleKind::Passive;
        self.platform
            .sync_speech_bubble(placement.pos, &rendered.frame, clickable)?;

        self.standalone_bubble.visible = true;
        self.standalone_bubble.pos = placement.pos;
        self.standalone_bubble.dpi_scale = dpi;
        self.standalone_bubble.kind = kind;
        self.standalone_bubble.actions = rendered.actions;
        self.standalone_bubble.last_key = Some(RenderKey {
            text: text_ref.to_string(),
            kind,
            snooze_label: snooze_label.map(str::to_string),
            skin,
            dpi_bits,
            tail_side: placement.tail_side,
            tail_x_px,
        });
        Ok(())
    }

    /// 取走独立发言气泡弹窗内的点击事件并路由到「知道了」「稍后10分」或互动快捷聊天。
    pub(in crate::runtime) fn drain_standalone_bubble_clicks(&mut self, events: &mut Vec<Event>) {
        if !self.uses_standalone_bubble() {
            return;
        }
        let clicks = self.platform.drain_speech_bubble_clicks();
        if clicks.is_empty() || !self.standalone_bubble.visible {
            return;
        }
        let dpi = safe_scale(self.standalone_bubble.dpi_scale);
        for pt in clicks {
            let lx = pt.x as f32 / dpi;
            let ly = pt.y as f32 / dpi;
            let hit = self
                .standalone_bubble
                .actions
                .iter()
                .find(|h| h.rect.contains(lx, ly))
                .map(|h| h.action);
            match hit {
                Some(BubbleAction::Ack) => {
                    self.standalone_bubble.actions.clear();
                    events.push(Event::BubbleAck);
                    break;
                }
                Some(BubbleAction::Snooze) => {
                    self.standalone_bubble.actions.clear();
                    if self.snooze_active_reminder(SNOOZE_MS) {
                        self.logger
                            .info("reminder", "用户点击气泡按钮：稍后 10 分钟再提醒");
                        if let Err(e) = self.reposition_standalone_bubble() {
                            self.logger
                                .warn("bubble", &format!("稍后提醒后刷新独立气泡失败：{e}"));
                            self.hide_standalone_bubble();
                        }
                    }
                    break;
                }
                None => {
                    if self.standalone_bubble.kind == BubbleKind::Interactive
                        && !self.quick_chat_blocked()
                    {
                        self.open_quick_chat();
                        break;
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn centers_above_head_in_open_work_area() {
        let work = Rect::new(0, 0, 1920, 1040);
        let p = compute_popover_placement(200.0, 60.0, 1.0, 960, 500, 700, work);
        assert_eq!(p.tail_side, BubbleTailSide::Bottom);
        assert_eq!(p.pos, Point::new(860, 436));
        assert!((p.tail_x - 100.0).abs() < 0.01);
    }

    #[test]
    fn clamps_horizontally_near_edges_and_shifts_tail_within_safe_corner_zone() {
        let work = Rect::new(0, 0, 1920, 1040);
        let style = BubbleStyle::default();
        let min_safe = style.radius + style.tail_half;
        let max_safe = 200.0 - min_safe;

        // 靠左边缘：气泡窗口夹到 left = 8，尾巴水平坐标左移指向猫头 x = 40。
        let left = compute_popover_placement(200.0, 60.0, 1.0, 40, 500, 700, work);
        assert_eq!(left.tail_side, BubbleTailSide::Bottom);
        assert_eq!(left.pos.x, 8);
        assert!((left.tail_x - 32.0).abs() < 0.01);

        // 极靠左边缘（猫头在 x = 10）：tail_x 应被提前夹紧到 min_safe，避免缓存键抖动。
        let extreme_left = compute_popover_placement(200.0, 60.0, 1.0, 10, 500, 700, work);
        assert!((extreme_left.tail_x - min_safe).abs() < 0.01);

        // 极靠右边缘（猫头在 x = 1915）：tail_x 应被提前夹紧到 max_safe，避免右下角猫窝每帧重绘。
        let extreme_right = compute_popover_placement(200.0, 60.0, 1.0, 1915, 500, 700, work);
        assert_eq!(extreme_right.pos.x, 1712);
        assert!((extreme_right.tail_x - max_safe).abs() < 0.01);
    }

    #[test]
    fn flips_below_cat_with_top_tail_near_screen_top() {
        let work = Rect::new(0, 0, 1920, 1040);
        // 猫耳朵在 y = 40，上方放不下 60px 高的气泡，翻到猫脚底 y = 220 下方。
        let p = compute_popover_placement(200.0, 60.0, 1.0, 960, 40, 220, work);
        assert_eq!(p.tail_side, BubbleTailSide::Top);
        assert_eq!(p.pos, Point::new(860, 224));
        assert!((p.tail_x - 100.0).abs() < 0.01);
    }

    #[test]
    fn respects_high_dpi_without_pet_scale_distortion() {
        let work = Rect::new(0, 0, 3840, 2080);
        // 2.0 DPI 下 200×60 逻辑气泡占 400×120 物理像素，gap = 8 物理像素。
        let p = compute_popover_placement(200.0, 60.0, 2.0, 1000, 600, 800, work);
        assert_eq!(p.tail_side, BubbleTailSide::Bottom);
        assert_eq!(p.pos, Point::new(800, 472));
        assert!((p.tail_x - 100.0).abs() < 0.01);
    }
}
