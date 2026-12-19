//! 首次开箱各幕道具视觉参数合成（包裹、名牌与呼叫动画）。

use super::*;

impl OnboardState {
    /// 这一刻开箱道具的渲染参数。
    pub fn visual(&self) -> OnboardVisual {
        let sec = self.act_ms as f32 / 1000.0;
        match self.act {
            OnboardAct::Package => {
                let (show_cat, package) = self.package.visual(self.package_note());
                OnboardVisual {
                    show_cat,
                    package,
                    tag: None,
                    call: None,
                }
            }
            OnboardAct::Flee | OnboardAct::Calm | OnboardAct::Settle => OnboardVisual {
                show_cat: true,
                package: None,
                tag: None,
                call: None,
            },
            OnboardAct::Nameplate => OnboardVisual {
                show_cat: true,
                package: Some(PackageVisual {
                    lift: 0.0,
                    squash: 1.0,
                    tilt: 0.0,
                    open: 1.0,
                    dust: 0.0,
                    offset_x: -36.0,
                    show_label: true,
                    note: self.package_note(),
                    in_front_of_cat: false,
                }),
                tag: Some(self.nameplate.visual()),
                call: None,
            },
            OnboardAct::Call => OnboardVisual {
                show_cat: true,
                package: None,
                tag: None,
                call: Some(CallVisual {
                    phase: sec * if self.call_busy { 2.4 } else { 1.1 },
                    signal: self.signal,
                    calling: self.call_busy,
                }),
            },
        }
    }

    fn package_note(&self) -> Option<String> {
        (!self.shipping_note.is_empty()).then(|| self.shipping_note.clone())
    }
}
