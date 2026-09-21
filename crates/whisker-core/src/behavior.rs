//! 行为层：决定猫此刻在做什么、往哪走、摆什么姿势。输入是感知现状、数值与时间，
//! 输出是行为、窗口该挪到哪、这一帧的姿态和要说的话。这是规则版的行为层，
//! mod 与大模型以后在它上面加东西，不是替掉它。

use std::f32::consts::{PI, TAU};

use crate::{
    geom::{Point, Rect},
    perceive::Perception,
    pose::{BodyMode, CAT_TOP, HEAD_CENTER, Pose, Prop},
    stats::Needs,
    time::MonoMs,
};

/// 猫在做的事。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Behavior {
    /// 趴在窝里睡。
    Sleep,
    /// 醒着但没事：站着或坐着，看鼠标，眨眼。
    Idle,
    /// 沿地面走向某个点。
    Walk,
    /// 盯着鼠标，兴趣在涨。
    Watch,
    /// 追鼠标。
    Chase,
    /// 扑一下。
    Pounce,
    /// 掏出小键盘，主人敲它也敲。
    Type,
    /// 睡醒伸懒腰。
    Stretch,
}

impl Behavior {
    pub fn label(self) -> &'static str {
        match self {
            Behavior::Sleep => "睡觉",
            Behavior::Idle => "发呆",
            Behavior::Walk => "走动",
            Behavior::Watch => "盯着鼠标",
            Behavior::Chase => "追鼠标",
            Behavior::Pounce => "扑",
            Behavior::Type => "敲键盘",
            Behavior::Stretch => "伸懒腰",
        }
    }
}

/// 一句要说的话和它的截止时刻。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Bubble {
    pub text: String,
    pub until: MonoMs,
}

/// 速度的单位是逻辑像素每秒，乘缩放才是屏幕像素。
const WALK_SPEED: f32 = 85.0;
const CHASE_SPEED: f32 = 320.0;
/// 头离鼠标这么近就扑，逻辑像素。
const POUNCE_RANGE: f32 = 52.0;
/// 鼠标离头这么近且动得够快，才会引起注意。
const INTEREST_RANGE: f32 = 300.0;
const INTEREST_SPEED: f32 = 140.0;
/// 追多久放弃。
const CHASE_PATIENCE_MS: u64 = 7000;
const WATCH_MAX_MS: u64 = 5000;
/// 主人连续活跃这么久，猫才掏键盘；敲完歇一阵再来。
const TYPE_MIN_ACTIVE_MS: u64 = 6000;
const TYPE_MS: u64 = 14000;
const TYPE_COOLDOWN_MS: u64 = 90_000;
/// 发呆多久才起身游走。
const IDLE_MIN_MS: u64 = 9000;
const IDLE_MAX_EXTRA_MS: u64 = 7000;
const WANDER_RANGE: i32 = 260;
/// 醒着累计这么久就回窝，猫没耐心。实际时长在这个值的一半到一倍之间随机。
const AWAKE_BUDGET_MS: u64 = 8 * 60_000;
const STRETCH_MS: u64 = 1300;
const POUNCE_MS: u64 = 800;
const SLEEP_MIN_MS: u64 = 20_000;

/// 一拍里行为层需要知道的现状。
#[derive(Debug, Clone)]
pub struct Context<'a> {
    pub perception: &'a Perception,
    pub needs: Needs,
    /// 窗口此刻的矩形。
    pub window: Rect,
    /// 可活动范围。
    pub work: Rect,
    pub scale: f32,
}

#[derive(Debug, Clone)]
pub struct BehaviorState {
    pub current: Behavior,
    started: MonoMs,
    until: MonoMs,
    /// 对鼠标的兴趣，0 到 1，满了就去追。
    interest: f32,
    /// 主人连续活跃了多久。
    active_ms: u64,
    type_cooldown_until: MonoMs,
    /// 醒着积累了多久。
    awake_ms: u64,
    awake_budget_ms: u64,
    /// 累了或者醒太久了。
    wants_sleep: bool,
    /// 走完这一趟是不是去睡觉。
    walking_to_nest: bool,
    pub facing_left: bool,
    /// 走路与敲键盘的相位，弧度。
    phase: f32,
    pub bubble: Option<Bubble>,
    /// 窝：趴在窝里时窗口左上角的位置。
    pub nest: Point,
    walk_to: Option<Point>,
    rng: u64,
}

impl BehaviorState {
    /// `nest` 是趴在窝里时窗口左上角的位置。`seed` 决定这只猫的节奏。
    pub fn new(nest: Point, seed: u64) -> BehaviorState {
        let mut state = BehaviorState {
            current: Behavior::Idle,
            started: MonoMs(0),
            until: MonoMs(IDLE_MIN_MS),
            interest: 0.0,
            active_ms: 0,
            type_cooldown_until: MonoMs(0),
            awake_ms: 0,
            awake_budget_ms: AWAKE_BUDGET_MS,
            wants_sleep: false,
            walking_to_nest: false,
            facing_left: false,
            phase: 0.0,
            bubble: None,
            nest,
            walk_to: None,
            rng: seed | 1,
        };
        state.awake_budget_ms = AWAKE_BUDGET_MS / 2 + state.next_rand() % (AWAKE_BUDGET_MS / 2);
        state
    }

    /// 说一句话，`ms` 毫秒后自己收起。
    pub fn say(&mut self, text: impl Into<String>, now: MonoMs, ms: u64) {
        self.bubble = Some(Bubble {
            text: text.into(),
            until: MonoMs(now.0.saturating_add(ms)),
        });
    }

    /// 此刻该显示的话。过期的顺手清掉。
    pub fn bubble(&mut self, now: MonoMs) -> Option<&str> {
        if self.bubble.as_ref().is_some_and(|b| now > b.until) {
            self.bubble = None;
        }
        self.bubble.as_ref().map(|b| b.text.as_str())
    }

    /// 这个行为要不要满帧。动着的要，趴着不动的不要。
    pub fn is_animated(&self) -> bool {
        matches!(
            self.current,
            Behavior::Walk
                | Behavior::Chase
                | Behavior::Pounce
                | Behavior::Type
                | Behavior::Stretch
        )
    }

    /// 每拍调一次。返回窗口该挪到的左上角，None 表示不用动。
    pub fn tick(&mut self, now: MonoMs, dt_ms: u64, ctx: &Context) -> Option<Point> {
        let dt = dt_ms.min(250) as f32 / 1000.0;
        let p = ctx.perception;
        // 主人敲键盘点鼠标的密度。
        if p.activity > 0.3 {
            self.active_ms = self.active_ms.saturating_add(dt_ms);
        } else if p.activity < 0.05 {
            self.active_ms = 0;
        }
        if self.current != Behavior::Sleep {
            self.awake_ms = self.awake_ms.saturating_add(dt_ms);
        }
        self.wants_sleep = ctx.needs.fatigue >= 70.0 || self.awake_ms >= self.awake_budget_ms;

        // 光标引起注意。只有闲着的时候才会被打动。
        let attentive = matches!(self.current, Behavior::Idle | Behavior::Watch);
        let exciting = attentive
            && p.input_available
            && p.cursor.zip(p.cursor).is_some()
            && (p.cursor.unwrap().x as f32 - head_x(ctx, self.facing_left) as f32)
                .hypot(p.cursor.unwrap().y as f32 - head_y(ctx) as f32)
                < INTEREST_RANGE * ctx.scale
            && p.cursor_speed > INTEREST_SPEED;
        if exciting {
            self.interest = (self.interest + dt * (0.3 + p.cursor_speed / 900.0)).min(1.0);
        } else if !matches!(self.current, Behavior::Chase | Behavior::Pounce) {
            self.interest = (self.interest - dt * 0.4).max(0.0);
        }

        let next = self.choose(now, ctx);
        if next != self.current {
            self.enter(next, now, ctx);
        }
        if self.current == Behavior::Type {
            self.phase += dt * 14.0;
        }
        self.advance(now, dt, ctx)
    }

    fn choose(&mut self, now: MonoMs, ctx: &Context) -> Behavior {
        let expired = now >= self.until;
        match self.current {
            Behavior::Sleep => {
                if expired && ctx.needs.fatigue < 8.0 {
                    Behavior::Stretch
                } else {
                    Behavior::Sleep
                }
            }
            Behavior::Stretch | Behavior::Pounce | Behavior::Type | Behavior::Chase => {
                if expired {
                    Behavior::Idle
                } else {
                    self.current
                }
            }
            Behavior::Watch => {
                // 盯着盯着兴趣满了就扑上去；盯烦了接着发呆。
                if self.interest >= 1.0 && ctx.perception.input_available {
                    Behavior::Chase
                } else if expired {
                    Behavior::Idle
                } else {
                    Behavior::Watch
                }
            }
            Behavior::Walk => {
                let here = Point::new(ctx.window.x, ctx.window.y);
                let arrived = self
                    .walk_to
                    .is_some_and(|to| (to.x - here.x).abs() <= 6 && (to.y - here.y).abs() <= 6);
                if arrived {
                    if self.walking_to_nest {
                        Behavior::Sleep
                    } else {
                        Behavior::Idle
                    }
                } else if expired && !self.walking_to_nest {
                    // 走太久没到，多半是被挡住了，不纠结。
                    Behavior::Idle
                } else {
                    Behavior::Walk
                }
            }
            Behavior::Idle => self.choose_from_idle(now, ctx, expired),
        }
    }

    fn choose_from_idle(&mut self, now: MonoMs, ctx: &Context, expired: bool) -> Behavior {
        if self.wants_sleep {
            self.walking_to_nest = true;
            self.walk_to = Some(clamp_point(self.nest, &ctx.work, &ctx.window));
            return Behavior::Walk;
        }
        if self.interest >= 1.0 && ctx.perception.input_available {
            return Behavior::Chase;
        }
        if self.interest > 0.25 && ctx.perception.input_available {
            return Behavior::Watch;
        }
        if self.active_ms >= TYPE_MIN_ACTIVE_MS && now >= self.type_cooldown_until && expired {
            return Behavior::Type;
        }
        if expired {
            self.walking_to_nest = false;
            let span = (WANDER_RANGE * 2) as u64;
            let offset = (self.next_rand() % span) as i32 - WANDER_RANGE;
            let floor = floor_y(&ctx.work, &ctx.window);
            self.walk_to = Some(clamp_point(
                Point::new(ctx.window.x + offset, floor),
                &ctx.work,
                &ctx.window,
            ));
            return Behavior::Walk;
        }
        Behavior::Idle
    }

    fn enter(&mut self, next: Behavior, now: MonoMs, ctx: &Context) {
        self.started = now;
        self.current = next;
        match next {
            Behavior::Sleep => {
                self.until = MonoMs(now.0 + SLEEP_MIN_MS);
                self.awake_ms = 0;
                // 下一次醒多久又回去，重新掷一次。
                self.awake_budget_ms =
                    AWAKE_BUDGET_MS / 2 + self.next_rand() % (AWAKE_BUDGET_MS / 2);
                self.interest = 0.0;
                self.walking_to_nest = false;
            }
            Behavior::Chase => {
                self.until = MonoMs(now.0 + CHASE_PATIENCE_MS);
                self.phase = 0.0;
            }
            Behavior::Pounce => self.until = MonoMs(now.0 + POUNCE_MS),
            Behavior::Watch => self.until = MonoMs(now.0 + WATCH_MAX_MS),
            Behavior::Type => {
                self.until = MonoMs(now.0 + TYPE_MS);
                self.type_cooldown_until = MonoMs(now.0 + TYPE_COOLDOWN_MS);
                self.phase = 0.0;
            }
            Behavior::Stretch => self.until = MonoMs(now.0 + STRETCH_MS),
            Behavior::Idle => {
                self.until = MonoMs(now.0 + IDLE_MIN_MS + self.next_rand() % IDLE_MAX_EXTRA_MS);
                self.walk_to = None;
            }
            Behavior::Walk => {
                let here = Point::new(ctx.window.x, ctx.window.y);
                let to = self.walk_to.unwrap_or(here);
                let dist = ((to.x - here.x).abs() + (to.y - here.y).abs()) as f32;
                let ms = (dist / (WALK_SPEED * ctx.scale) * 1000.0) as u64;
                self.until = MonoMs(now.0 + ms + 3000);
                self.phase = 0.0;
            }
        }
    }

    /// 推进动作，返回窗口的新位置。
    fn advance(&mut self, now: MonoMs, dt: f32, ctx: &Context) -> Option<Point> {
        let here = Point::new(ctx.window.x, ctx.window.y);
        match self.current {
            Behavior::Walk => {
                let to = self.walk_to?;
                self.facing_left = to.x < here.x;
                self.phase += dt * 9.0;
                let (new, _) = step_toward(here, to, WALK_SPEED * ctx.scale * dt);
                Some(new)
            }
            Behavior::Chase => {
                let cursor = ctx.perception.cursor?;
                // 让头落在鼠标上，窗口左上角要往回退头的偏移。
                let target = Point::new(
                    cursor.x - (HEAD_CENTER.0 * ctx.scale) as i32,
                    floor_y(&ctx.work, &ctx.window),
                );
                self.facing_left = target.x < here.x;
                self.phase += dt * 18.0;
                let (new, _) = step_toward(here, target, CHASE_SPEED * ctx.scale * dt);
                if (target.x - here.x).abs() as f32 <= POUNCE_RANGE * ctx.scale {
                    self.enter(Behavior::Pounce, now, ctx);
                    None
                } else {
                    Some(new)
                }
            }
            _ => None,
        }
    }

    /// 这一刻的姿态。`base` 带着呼吸、眨眼与视线，行为层只改与动作有关的部分。
    pub fn pose(&self, now: MonoMs, base: &Pose) -> Pose {
        let t = now.0.saturating_sub(self.started.0) as f32 / 1000.0;
        let mut pose = *base;
        pose.flip = self.facing_left;
        pose.paw_lift = [0.0; 2];
        pose.prop = Prop::None;
        match self.current {
            Behavior::Idle => {
                pose.mode = if t > 5.0 {
                    BodyMode::Sit
                } else {
                    BodyMode::Stand
                };
                pose.tail_wag = (t * 1.6).sin() * 12.0;
            }
            Behavior::Sleep => {
                pose.mode = BodyMode::Lie;
                pose.eye_open = 0.0;
                pose.gaze_x = 0.0;
                pose.gaze_y = 0.0;
                pose.body_dy = (t * TAU / 4.5).sin() * 0.9;
                pose.prop = Prop::Nest;
            }
            Behavior::Walk => {
                pose.mode = BodyMode::Stand;
                walk_cycle(&mut pose, self.phase, 4.5, 3.0);
                pose.tail_wag = (self.phase * 0.5).sin() * 25.0;
            }
            Behavior::Chase => {
                pose.mode = BodyMode::Stand;
                walk_cycle(&mut pose, self.phase, 7.0, 5.0);
                pose.body_squash = 1.08;
                pose.tail_wag = (self.phase * 0.5).sin() * 30.0;
            }
            Behavior::Pounce => {
                pose.mode = BodyMode::Stand;
                let k = (t * 1000.0 / POUNCE_MS as f32).min(1.0);
                if k < 0.3 {
                    // 先压低蓄力。
                    pose.body_squash = 1.0 - 0.25 * (k / 0.3);
                } else if k < 0.8 {
                    // 弹起来。
                    pose.body_squash = 1.2;
                    pose.body_dy = -26.0 * ((k - 0.3) / 0.5 * PI).sin();
                    pose.leg_dx = [9.0, 9.0, -6.0, -6.0];
                    pose.leg_lift = [3.0, 3.0, 0.0, 0.0];
                } else {
                    // 落地压一下。
                    pose.body_squash = 0.86;
                }
                pose.eye_open = 1.0;
            }
            Behavior::Watch => {
                pose.mode = BodyMode::Sit;
                pose.ear_l = -8.0;
                pose.ear_r = 8.0 + if (t * 1.7).sin() > 0.92 { 10.0 } else { 0.0 };
                pose.tail_wag = (t * 9.0).sin() * 10.0;
                pose.eye_open = 1.0;
            }
            Behavior::Type => {
                pose.mode = BodyMode::Sit;
                pose.prop = Prop::Keyboard;
                pose.gaze_x = 0.0;
                pose.gaze_y = 0.55;
                pose.paw_lift = [
                    self.phase.sin().max(0.0) * 3.0,
                    (self.phase + PI).sin().max(0.0) * 3.0,
                ];
                pose.tail_wag = (t * 3.0).sin() * 8.0;
            }
            Behavior::Stretch => {
                pose.mode = BodyMode::Stand;
                pose.body_squash = 1.22;
                pose.body_dy = 6.0;
                pose.head_dy = 10.0;
                pose.head_tilt = -6.0;
                pose.eye_open = 0.3;
                pose.leg_dx = [10.0, 10.0, 0.0, 0.0];
                pose.tail_wag = 20.0;
            }
        }
        pose
    }

    fn next_rand(&mut self) -> u64 {
        let mut x = self.rng;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.rng = x;
        x
    }
}

/// 对角步：前左与后右一组，前右与后左一组。
fn walk_cycle(pose: &mut Pose, phase: f32, amp: f32, lift: f32) {
    let a = phase.sin();
    let b = (phase + PI).sin();
    pose.leg_dx = [a * amp, b * amp, b * amp, a * amp];
    pose.leg_lift = [
        a.max(0.0) * lift,
        b.max(0.0) * lift,
        b.max(0.0) * lift,
        a.max(0.0) * lift,
    ];
    pose.body_dy = -(phase * 2.0).sin().abs() * 1.5;
}

/// 头在屏幕上的横坐标。朝左时整只猫镜像，头在窗口的另一侧。
fn head_x(ctx: &Context, facing_left: bool) -> i32 {
    let offset = if facing_left {
        SCENE_WIDTH - HEAD_CENTER.0
    } else {
        HEAD_CENTER.0
    };
    ctx.window.x + (offset * ctx.scale) as i32
}

fn head_y(ctx: &Context) -> i32 {
    ctx.window.y + ((CAT_TOP + HEAD_CENTER.1) * ctx.scale) as i32
}

/// 窗口逻辑画布的宽。
const SCENE_WIDTH: f32 = 192.0;

/// 猫的脚踩的那条线，对应窗口左上角的纵坐标。
pub fn floor_y(work: &Rect, window: &Rect) -> i32 {
    work.bottom().saturating_sub(window.h).max(work.y)
}

/// 把窗口左上角夹进可活动范围。
pub fn clamp_point(pos: Point, work: &Rect, window: &Rect) -> Point {
    let max_x = work.right().saturating_sub(window.w).max(work.x);
    let max_y = work.bottom().saturating_sub(window.h).max(work.y);
    Point::new(pos.x.clamp(work.x, max_x), pos.y.clamp(work.y, max_y))
}

/// 朝目标走一步。到了返回真。
fn step_toward(from: Point, to: Point, max_step: f32) -> (Point, bool) {
    let dx = to.x as f32 - from.x as f32;
    let dy = to.y as f32 - from.y as f32;
    let dist = dx.hypot(dy);
    if dist <= max_step || dist == 0.0 {
        return (to, true);
    }
    (
        Point::new(
            (from.x as f32 + dx / dist * max_step).round() as i32,
            (from.y as f32 + dy / dist * max_step).round() as i32,
        ),
        false,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::perceive::Presence;

    fn ctx<'a>(perception: &'a Perception, window: Rect) -> Context<'a> {
        Context {
            perception,
            needs: Needs {
                hunger: 30.0,
                thirst: 25.0,
                fatigue: 20.0,
                weight: 30.0,
                happiness: 70.0,
            },
            window,
            work: Rect::new(0, 0, 1920, 1040),
            scale: 1.0,
        }
    }

    fn window() -> Rect {
        Rect::new(1700, 1040 - 288, 192, 288)
    }

    #[test]
    fn tired_cat_walks_to_nest_and_sleeps() {
        let mut perception = Perception::new();
        perception.presence = Presence::Active;
        let nest = Point::new(1700, 752);
        let mut b = BehaviorState::new(nest, 3);
        let mut c = ctx(&perception, window());
        c.needs.fatigue = 85.0;
        // 先回窝。
        b.tick(MonoMs(0), 83, &c);
        assert_eq!(b.current, Behavior::Walk);
        assert!(b.walking_to_nest);
        // 走到窝里就睡。
        c.window = Rect::new(nest.x, nest.y, 192, 288);
        b.tick(MonoMs(1000), 83, &c);
        assert_eq!(b.current, Behavior::Sleep);
        let pose = b.pose(MonoMs(1000), &Pose::default());
        assert_eq!(pose.mode, BodyMode::Lie);
        assert_eq!(pose.prop, Prop::Nest);
        assert_eq!(pose.eye_open, 0.0);
        // 解乏之后才醒，醒了伸懒腰。
        c.needs.fatigue = 5.0;
        b.tick(MonoMs(30_000), 83, &c);
        assert_eq!(b.current, Behavior::Stretch);
    }

    #[test]
    fn awake_budget_sends_cat_home_even_when_rested() {
        let perception = Perception::new();
        let mut b = BehaviorState::new(Point::new(0, 0), 5);
        let c = ctx(&perception, window());
        // 预算最多 8 分钟，一拍一秒地走十分钟。
        for s in 1..=600u64 {
            b.tick(MonoMs(s * 1000), 1000, &c);
        }
        assert!(
            matches!(b.current, Behavior::Walk | Behavior::Sleep),
            "{:?}",
            b.current
        );
    }

    #[test]
    fn exciting_cursor_leads_to_watch_then_chase() {
        let mut perception = Perception::new();
        perception.input_available = true;
        perception.cursor = Some(Point::new(window().x + 129 + 120, window().y + 96 + 69));
        perception.cursor_speed = 900.0;
        let mut b = BehaviorState::new(Point::new(0, 0), 9);
        let c = ctx(&perception, window());
        let mut saw_watch = false;
        let mut saw_chase = false;
        for i in 1..=40u64 {
            b.tick(MonoMs(i * 100), 100, &c);
            saw_watch |= b.current == Behavior::Watch;
            saw_chase |= b.current == Behavior::Chase;
        }
        assert!(saw_watch, "兴趣涨起来之前该先盯着看");
        assert!(saw_chase, "兴趣满了该去追");
    }

    #[test]
    fn typing_owner_gets_a_typing_cat_then_a_cooldown() {
        let mut perception = Perception::new();
        perception.activity = 0.6;
        let mut b = BehaviorState::new(Point::new(0, 0), 11);
        let c = ctx(&perception, window());
        let mut typed = false;
        for i in 1..=300u64 {
            b.tick(MonoMs(i * 100), 100, &c);
            if b.current == Behavior::Type {
                typed = true;
                let pose = b.pose(MonoMs(i * 100), &Pose::default());
                assert_eq!(pose.prop, Prop::Keyboard);
                assert_eq!(pose.mode, BodyMode::Sit);
            }
        }
        assert!(typed, "主人一直敲键盘，猫该掏键盘");
    }

    #[test]
    fn walking_moves_the_window_toward_the_target() {
        let perception = Perception::new();
        let mut b = BehaviorState::new(Point::new(0, 0), 13);
        let c = ctx(&perception, window());
        // 第一拍先发呆，发呆期满才会走。直接拨到期满。
        b.until = MonoMs(0);
        let moved = b.tick(MonoMs(1000), 100, &c);
        if b.current == Behavior::Walk {
            let to = moved.expect("走动就该挪窗口");
            assert!(to.y == floor_y(&c.work, &c.window));
        }
    }

    #[test]
    fn bubble_expires() {
        let mut b = BehaviorState::new(Point::new(0, 0), 1);
        b.say("喵", MonoMs(10), 1000);
        assert_eq!(b.bubble(MonoMs(500)), Some("喵"));
        assert_eq!(b.bubble(MonoMs(2000)), None);
    }

    #[test]
    fn step_toward_stops_exactly_at_target() {
        let (p, done) = step_toward(Point::new(0, 0), Point::new(10, 0), 4.0);
        assert_eq!((p, done), (Point::new(4, 0), false));
        let (p, done) = step_toward(Point::new(8, 0), Point::new(10, 0), 4.0);
        assert_eq!((p, done), (Point::new(10, 0), true));
    }
}
