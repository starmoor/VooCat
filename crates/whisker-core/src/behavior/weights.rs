//! 自主日常动作候选池的权重接口、门控状态诊断与调试直触入口。子模块导航：状态诊断快照与静默原因 `status`。

use crate::{
    stats::{Needs, Personality},
    time::MonoMs,
};

use super::{
    Behavior, BehaviorState, Context, WanderFrequency, modulate,
    select::focus_ambient_factor,
    spec::AmbientPolicy,
    state::{ActionPayload, PlanStep, StepFail},
};

/// 开发期调试默认开关：正式运行为 `false`（启用性格与生理数值调制），调试面板可按需切回 `true` 使用固定基准权重 `ActionWeights::DEV_FIXED`。
pub const USE_FIXED_DEV_WEIGHTS: bool = false;

mod status;

/// 自主日常候选池 `{Walk, Jump, Groom, Yawn, Idle}` 的权重集合。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ActionWeights {
    pub walk: f32,
    pub jump: f32,
    pub groom: f32,
    pub yawn: f32,
    pub idle: f32,
}

impl ActionWeights {
    /// 开发期固定基准权重。
    pub const DEV_FIXED: Self = Self {
        walk: 1.80,
        jump: 0.55,
        groom: 0.40,
        yawn: 0.22,
        idle: 1.00,
    };

    /// 按性格、生理数值、年龄与近期理毛触发状态计算调制后权重（保留的正式计算接口）。
    pub fn from_state(p: &Personality, n: &Needs, age_months: f32, recent_groom: bool) -> Self {
        let lively = p.effective_lively(n, age_months);
        Self {
            walk: Self::DEV_FIXED.walk * modulate::walk_mod(lively, n),
            jump: Self::DEV_FIXED.jump * modulate::jump_mod(lively, n),
            groom: Self::DEV_FIXED.groom * modulate::groom_mod(lively, recent_groom),
            yawn: Self::DEV_FIXED.yawn * modulate::yawn_mod(lively, n),
            idle: Self::DEV_FIXED.idle,
        }
    }

    /// 按 `use_fixed` 返回开发期固定权重或状态调制后的计算权重。
    pub fn effective(
        use_fixed: bool,
        p: &Personality,
        n: &Needs,
        age_months: f32,
        recent_groom: bool,
    ) -> Self {
        if use_fixed {
            Self::DEV_FIXED
        } else {
            Self::from_state(p, n, age_months, recent_groom)
        }
    }

    /// 取出对应自主候选动作的权重值。
    pub const fn for_action(self, action: AmbientAction) -> f32 {
        match action {
            AmbientAction::Walk => self.walk,
            AmbientAction::Jump => self.jump,
            AmbientAction::Groom => self.groom,
            AmbientAction::Yawn => self.yawn,
            AmbientAction::Idle => self.idle,
        }
    }
}

impl Default for ActionWeights {
    fn default() -> Self {
        Self::DEV_FIXED
    }
}

/// 参与 `roll_ambient` 随机抽样的 5 个自主日常动作。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AmbientAction {
    Walk,
    Jump,
    Groom,
    Yawn,
    Idle,
}

impl AmbientAction {
    pub const ALL: [Self; 5] = [Self::Walk, Self::Jump, Self::Groom, Self::Yawn, Self::Idle];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Walk => "散步",
            Self::Jump => "跳窗",
            Self::Groom => "理毛",
            Self::Yawn => "打哈欠",
            Self::Idle => "发呆",
        }
    }

    pub const fn behavior(self) -> Behavior {
        match self {
            Self::Walk => Behavior::Walk,
            Self::Jump => Behavior::Jump,
            Self::Groom => Behavior::Groom,
            Self::Yawn => Behavior::Yawn,
            Self::Idle => Behavior::Idle,
        }
    }
}

/// 单个自主候选动作的实时门控与归一化概率快照。
#[derive(Debug, Clone, PartialEq)]
pub struct AmbientSlotStatus {
    pub action: AmbientAction,
    pub eligible: bool,
    pub effective_weight: f32,
    pub pct: Option<f32>,
    /// 通过门控时为空；被拦住时给出简短中文原因（如 `冷却 11s`、`等待 28s`、`疲劳>75`）。
    pub reason: String,
}

/// 5 个自主候选动作的实时调试快照。
#[derive(Debug, Clone, PartialEq)]
pub struct AmbientPoolDebug {
    pub slots: [AmbientSlotStatus; 5],
}

fn sanitize_weight(raw: f32) -> f32 {
    if raw.is_finite() && raw > 0.0 {
        raw
    } else {
        0.0
    }
}

impl BehaviorState {
    /// 最近是否发生过进食、睡醒或落地，用于理毛权重加权。
    pub fn recent_groom_active(&self, now: MonoMs) -> bool {
        self.recent_groom_trigger(now)
    }

    /// 导出 5 个自主日常动作的实时门控状态、生效权重与归一化抽样概率（与 `roll_ambient` 完全同源）。
    pub fn ambient_pool_status(&self, now: MonoMs, ctx: &Context) -> AmbientPoolDebug {
        status::ambient_pool_status(self, now, ctx)
    }

    /// 供调试面板调用：清空动作/微动作冷却与近期跳跃着陆降权记录。
    pub fn clear_action_cooldowns(&mut self) {
        self.runner.cooldowns.clear_all();
        self.recent_surfaces.clear();
    }

    /// 供调试面板调用：直接切换至指定常规动画行为，跳过日常条件与冷却；触发 `Sleep` 时保留原窝坐标。
    pub fn debug_trigger_behavior(
        &mut self,
        target: Behavior,
        now: MonoMs,
        ctx: &Context,
    ) -> Result<(), &'static str> {
        if self.current.is_physical() {
            return Err("当前处于物理强制态，稍后再试");
        }
        match target {
            Behavior::Idle => {
                self.runner.plan.clear();
                self.runner.pending = None;
                self.enter_idle(now);
                Ok(())
            }
            Behavior::Watch => {
                if self.ambient_policy(ctx) == AmbientPolicy::Quiet || ctx.do_not_disturb {
                    let msg = match (ctx.perception.has_fullscreen(), ctx.perception.in_meeting()) {
                        (true, true) => "全屏/会议静默或免打扰模式下无法盯鼠标",
                        (false, true) => "会议静默或免打扰模式下无法盯鼠标",
                        _ => "全屏安静或免打扰模式下无法盯鼠标",
                    };
                    return Err(msg);
                }
                self.runner.plan.clear();
                self.runner.pending = None;
                self.enter_step(
                    PlanStep::new(Behavior::Watch, ActionPayload::None, StepFail::Abort),
                    now,
                    ctx,
                );
                Ok(())
            }
            Behavior::Sleep => {
                let saved_nest = self.nest;
                self.runner.plan.clear();
                self.runner.pending = None;
                self.enter_step(
                    PlanStep::new(Behavior::Sleep, ActionPayload::None, StepFail::Abort),
                    now,
                    ctx,
                );
                self.nest = saved_nest;
                Ok(())
            }
            Behavior::Groom
            | Behavior::Knead
            | Behavior::Yawn
            | Behavior::Stretch
            | Behavior::Type
            | Behavior::Pounce => {
                let payload = if target == Behavior::Groom {
                    ActionPayload::Groom {
                        style: self.roll_groom_style_at(now),
                    }
                } else {
                    ActionPayload::None
                };
                self.runner.plan.clear();
                self.runner.pending = None;
                self.enter_step(PlanStep::new(target, payload, StepFail::Abort), now, ctx);
                Ok(())
            }
            Behavior::Peek => self.debug_trigger_peek(now, ctx),
            Behavior::Walk
            | Behavior::Jump
            | Behavior::Held
            | Behavior::Drop
            | Behavior::ChaseCursor
            | Behavior::ChasePeer
            | Behavior::Greet
            | Behavior::Nuzzle => Err("该动作需通过专用入口或物理条件触发"),
        }
    }
}
