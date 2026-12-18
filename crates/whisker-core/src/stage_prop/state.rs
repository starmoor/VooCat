//! 舞台道具生命周期推进状态机：管理借用入场、稳态驱动、打断退场与切换衔接。

use super::{PropKind, PropPhase, StageProp, finite_unit};

/// 超过该帧间隔（毫秒）视为跳帧或暂停恢复，道具直接贴合目标阶段不做拖影。
const PROP_SNAP_GAP_MS: f32 = 250.0;

/// 行为借用道具与打断自动退场的状态追踪器（由 `World` 每拍推进）。
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct StagePropState {
    current: Option<StageProp>,
    pending: Option<(PropKind, f32)>,
}

impl StagePropState {
    /// 创建空道具状态。
    pub const fn new() -> Self {
        Self {
            current: None,
            pending: None,
        }
    }

    /// 当前需要渲染的道具快照。
    pub const fn current(&self) -> Option<StageProp> {
        self.current
    }

    /// 是否正在入场或退场过渡中。
    pub const fn is_animating(&self) -> bool {
        match self.current {
            Some(sp) => sp.phase.is_transitioning(),
            None => false,
        }
    }

    /// 立刻清空当前道具与排队目标（如进入或结束开箱时）。
    pub fn clear(&mut self) {
        self.current = None;
        self.pending = None;
    }

    /// 显式覆写当前道具阶段（如 `Depart` 演出直接控制小木门开合进度）。
    pub fn set_direct(&mut self, prop: StageProp) {
        self.current = Some(prop.sanitized());
        self.pending = None;
    }

    /// 打断当前借用：若道具正处于入场或激活态，立刻转入对应进度的退场阶段并清空排队项。
    pub fn interrupt(&mut self) {
        self.pending = None;
        if let Some(sp) = &mut self.current {
            match sp.phase {
                PropPhase::Entering(u) => {
                    sp.phase = PropPhase::Exiting((1.0 - finite_unit(u)).clamp(0.0, 1.0));
                }
                PropPhase::Active(_) => {
                    sp.phase = PropPhase::Exiting(0.0);
                }
                PropPhase::Exiting(_) => {}
            }
        }
    }

    /// 按当前目标道具声明 `(kind, param)` 与帧步长推进生命周期状态机。
    pub fn sync(&mut self, desired: Option<(PropKind, f32)>, dt_ms: f32) -> Option<StageProp> {
        let dt = if dt_ms.is_finite() && dt_ms > 0.0 {
            dt_ms
        } else {
            0.0
        };
        let desired = desired.map(|(k, p)| (k, if p.is_finite() { p } else { 0.0 }));

        if dt >= PROP_SNAP_GAP_MS {
            self.pending = None;
            self.current = desired.map(|(k, p)| StageProp::active(k, p));
            return self.current;
        }

        match (self.current, desired) {
            (None, None) => {
                self.pending = None;
            }
            (None, Some((kind, param))) => {
                self.pending = None;
                self.start_enter(kind, param, dt);
            }
            (Some(sp), None) => {
                self.pending = None;
                self.step_exit(sp, dt, 1.0);
            }
            (Some(sp), Some((want, param))) if sp.kind == want => {
                self.pending = None;
                self.step_same(sp, param, dt);
            }
            (Some(sp), Some((want, param))) => {
                // 切换道具时先将旧道具加速退场，再无缝展开新道具。
                self.pending = Some((want, param));
                self.step_exit(sp, dt, 1.8);
                if self.current.is_none()
                    && let Some((next_kind, next_param)) = self.pending.take()
                {
                    self.start_enter(next_kind, next_param, 0.0);
                }
            }
        }
        self.current
    }

    fn start_enter(&mut self, kind: PropKind, param: f32, dt: f32) {
        let u = dt / kind.enter_ms();
        let phase = if u >= 1.0 {
            PropPhase::Active(param)
        } else {
            PropPhase::Entering(u.clamp(0.0, 1.0))
        };
        self.current = Some(StageProp { kind, phase });
    }

    fn step_same(&mut self, sp: StageProp, param: f32, dt: f32) {
        let phase = match sp.phase {
            PropPhase::Entering(u) => {
                let next = finite_unit(u) + dt / sp.kind.enter_ms();
                if next >= 1.0 {
                    PropPhase::Active(param)
                } else {
                    PropPhase::Entering(next)
                }
            }
            PropPhase::Active(_) => PropPhase::Active(param),
            PropPhase::Exiting(u) => {
                let resumed = (1.0 - finite_unit(u)) + dt / sp.kind.enter_ms();
                if resumed >= 1.0 {
                    PropPhase::Active(param)
                } else {
                    PropPhase::Entering(resumed.clamp(0.0, 1.0))
                }
            }
        };
        self.current = Some(StageProp {
            kind: sp.kind,
            phase,
        });
    }

    fn step_exit(&mut self, sp: StageProp, dt: f32, speed: f32) {
        let base = match sp.phase {
            PropPhase::Entering(u) => 1.0 - finite_unit(u),
            PropPhase::Active(_) => 0.0,
            PropPhase::Exiting(u) => finite_unit(u),
        };
        let next = base + (dt * speed) / sp.kind.exit_ms();
        if next >= 1.0 {
            self.current = None;
        } else {
            self.current = Some(StageProp {
                kind: sp.kind,
                phase: PropPhase::Exiting(next.clamp(0.0, 1.0)),
            });
        }
    }
}
