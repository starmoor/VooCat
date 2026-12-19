//! 首次开箱各幕进入与状态初始化（包裹、惊逃、安抚、铭牌、呼唤、落户）。

use super::*;

impl OnboardState {
    pub(super) fn enter_act(
        &mut self,
        act: OnboardAct,
        cursor: Option<Point>,
        area: Rect,
        size: Point,
        mut step: Option<&mut OnboardStep>,
    ) {
        let prev = self.act;
        self.act = act;
        self.act_ms = 0;
        self.idle_ms = 0;
        self.outro_ms = None;
        self.move_start = self.cur_pos;
        if let Some(s) = step.as_deref_mut() {
            s.entered_act = Some(act);
        }
        match act {
            OnboardAct::Package => {
                self.package.reset();
                self.cur_pos = self.box_pos;
                self.move_start = self.box_pos;
                self.speech = None;
            }
            OnboardAct::Flee => {
                self.flee.reset(cursor);
                self.nest = farthest_corner(area, size, cursor);
                self.facing_left = self.nest.x < self.cur_pos.x;
                self.speech = None;
            }
            OnboardAct::Calm => {
                if prev == OnboardAct::Flee {
                    self.nest = if self.flee.had_cursor() {
                        nearest_corner(area, size, self.cur_pos)
                    } else {
                        farthest_corner(area, size, None)
                    };
                }
                if let Some(s) = step {
                    s.sound = Some((SoundCue::Purr, 0.65));
                }
                self.speech = Some("……你不抓我吗？".to_string());
            }
            OnboardAct::Nameplate => {
                let clamped =
                    layout::clamp_pos(area, size, Point::new(self.cur_pos.x, self.box_pos.y));
                if clamped != self.cur_pos {
                    self.cur_pos = clamped;
                    if let Some(s) = step {
                        s.move_to = Some(clamped);
                    }
                }
                self.move_start = self.cur_pos;
                self.nameplate.reset();
                self.speech = Some("点铭牌开始刻".to_string());
            }
            OnboardAct::Call => {
                self.call_busy = false;
                self.call_ask_keep = false;
                self.signal = 0.0;
                self.speech = Some("喵星……听不见……".to_string());
            }
            OnboardAct::Settle => {
                self.facing_left = self.nest.x < self.cur_pos.x;
                self.speech = None;
            }
        }
    }
}
