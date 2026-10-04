//! 行为层：决定猫此刻在做什么、往哪走、摆什么姿势，是规则版的行为层。
//! 输入是感知现状、数值与时间，输出是行为、窗口该挪到哪、这一帧的姿态和要说的话。
//! mod 与大模型在它上面加东西，不是替掉它。

use std::f32::consts::{PI, TAU};

use crate::{
    anim::{INTERACT_DWELL_MS, INTERACT_RANGE},
    event::PeerCat,
    geom::{Point, Rect},
    perceive::Perception,
    pose::{BodyMode, CAT_TOP, Emotion, HEAD_CENTER, Pose, Prop},
    stats::Needs,
    time::MonoMs,
};

mod geom;
mod poses;
mod wander;
pub use geom::{clamp_point, floor_y, home_nest};
use geom::{
    head_x, head_y, nearest_peer, smoothstep, step_toward, walk_cycle, within_nuzzle_range,
};
use wander::WANDER_RARE_MIN_MS;
pub use wander::WanderFrequency;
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
    /// 看到同伴猫，停下来互相看一眼。
    Greet,
    /// 跑到同伴身边蹭一蹭。
    Nuzzle,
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
            Behavior::Greet => "对看",
            Behavior::Nuzzle => "蹭蹭",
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
/// 鼠标在互动区停留满阈值后，逻辑速度超过这么多才会引起追逐兴趣（逻辑像素/秒）。
const INTEREST_SPEED: f32 = 140.0;
/// 追多久放弃。
const CHASE_PATIENCE_MS: u64 = 7000;
const WATCH_MAX_MS: u64 = 5000;
/// 主人连续活跃这么久，猫才掏键盘；敲完歇一阵再来。
const TYPE_MIN_ACTIVE_MS: u64 = 6000;
const TYPE_MS: u64 = 14000;
const TYPE_COOLDOWN_MS: u64 = 90_000;
/// 发呆期节奏：同时驱动敲键盘检查与 `Normal` 模式下的散步间隔。
pub(super) const IDLE_MIN_MS: u64 = 9000;
pub(super) const IDLE_MAX_EXTRA_MS: u64 = 7000;
/// 醒着累计这么久就回窝，猫没耐心。实际时长在这个值的一半到一倍之间随机。
const AWAKE_BUDGET_MS: u64 = 8 * 60_000;
const STRETCH_MS: u64 = 1300;
const POUNCE_MS: u64 = 800;
const SLEEP_MIN_MS: u64 = 20_000;
/// 一觉最多睡这么久，实际在这个值的一半到一倍之间随机。猫打盹，不一睡不起。
const SLEEP_MAX_MS: u64 = 12 * 60_000;
/// 同伴猫互动参数：同屏 900 逻辑像素内互相看到 -> 对看 1.6s -> 追过去 -> 蹭蹭 2.2s -> 冷却 25s。
const PEER_DETECT_RANGE: f32 = 900.0;
const PEER_NUZZLE_RANGE: f32 = 175.0;
const PEER_NUZZLE_RANGE_Y: f32 = 120.0;
const PEER_STOP_OFFSET: f32 = 148.0;
const PEER_GREET_MS: u64 = 1600;
const PEER_NUZZLE_MS: u64 = 2200;
const PEER_COOLDOWN_MS: u64 = 25_000;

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
    /// 同机其他活着的猫。
    pub peers: &'a [PeerCat],
}

#[derive(Debug, Clone)]
pub struct BehaviorState {
    pub current: Behavior,
    started: MonoMs,
    until: MonoMs,
    /// 对鼠标的兴趣，0 到 1，满了就去追。
    interest: f32,
    /// 光标停留在互动区内的累计毫秒数，满阈值才允许涨兴趣。
    near_cursor_ms: u64,
    /// 主人连续活跃了多久。
    active_ms: u64,
    type_cooldown_until: MonoMs,
    /// 醒着积累了多久。
    awake_ms: u64,
    awake_budget_ms: u64,
    /// 累了或者醒太久了。话还挂着的时候不算。
    wants_sleep: bool,
    /// 这一觉打算睡多久。
    sleep_budget_ms: u64,
    /// 走完这一趟是不是去睡觉。
    walking_to_nest: bool,
    /// 自主散步频率设置；与发呆 `until` 分开计时，避免拉长敲键盘触发周期。
    wander: WanderFrequency,
    wander_idle_ms: u64,
    wander_target_ms: u64,
    /// 朝向。走动、追、扑按前进方向；其余行为在 World 里从动画层同步过来，进了睡、敲键盘、
    /// 伸懒腰就停在那个方向。
    pub facing_left: bool,
    /// 走路与敲键盘的相位，弧度。
    phase: f32,
    pub bubble: Option<Bubble>,
    /// 窝：趴在窝里时窗口左上角的位置。
    pub nest: Point,
    walk_to: Option<Point>,
    /// 正在互动的同伴猫 id 与它最近的头部位置。
    peer_target: Option<String>,
    peer_head: Option<Point>,
    peer_cooldown_until: MonoMs,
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
            near_cursor_ms: 0,
            active_ms: 0,
            type_cooldown_until: MonoMs(0),
            awake_ms: 0,
            awake_budget_ms: AWAKE_BUDGET_MS,
            wants_sleep: false,
            sleep_budget_ms: SLEEP_MAX_MS,
            walking_to_nest: false,
            wander: WanderFrequency::default(),
            wander_idle_ms: 0,
            wander_target_ms: WANDER_RARE_MIN_MS,
            facing_left: false,
            phase: 0.0,
            bubble: None,
            nest,
            walk_to: None,
            peer_target: None,
            peer_head: None,
            peer_cooldown_until: MonoMs(0),
            rng: seed | 1,
        };
        state.awake_budget_ms = AWAKE_BUDGET_MS / 2 + state.next_rand() % (AWAKE_BUDGET_MS / 2);
        state.wander_target_ms = state.roll_wander_target();
        state
    }

    pub fn wander(&self) -> WanderFrequency {
        self.wander
    }

    /// 更改自主散步频率并重掷下一次散步等待时长。
    pub fn set_wander(&mut self, mode: WanderFrequency) {
        if self.wander != mode {
            self.wander = mode;
            self.wander_idle_ms = 0;
            self.wander_target_ms = self.roll_wander_target();
        }
    }

    fn roll_wander_target(&mut self) -> u64 {
        let r = self.next_rand();
        self.wander.roll_delay(r)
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

    /// 叫醒。睡着时坐起来发一会儿呆，别的行为不动。
    pub fn wake(&mut self, now: MonoMs, ctx: &Context) {
        if self.current == Behavior::Sleep {
            self.enter(Behavior::Idle, now, ctx);
        }
    }

    /// 让猫立刻做一件短事，比如伸个懒腰。做完自己回到发呆。
    pub fn perform(&mut self, behavior: Behavior, now: MonoMs, ctx: &Context) {
        if matches!(
            behavior,
            Behavior::Stretch | Behavior::Pounce | Behavior::Type | Behavior::Watch
        ) {
            self.enter(behavior, now, ctx);
        }
    }

    /// 输密码捂眼时立刻停下当前活动并保持安静，不叫醒睡着的猫。
    pub fn stop_for_privacy(&mut self, now: MonoMs) {
        if self.current == Behavior::Sleep {
            return;
        }
        self.current = Behavior::Idle;
        self.started = now;
        self.until = MonoMs(now.0.saturating_add(IDLE_MIN_MS));
        self.walk_to = None;
        self.walking_to_nest = false;
        self.wander_idle_ms = 0;
        self.clear_peer();
        self.interest = 0.0;
        self.near_cursor_ms = 0;
        self.active_ms = 0;
        self.bubble = None;
    }

    fn clear_peer(&mut self) {
        self.peer_target = None;
        self.peer_head = None;
    }

    /// 正在与同伴互动时返回对方的头部位置，供视线状态机盯过去。
    pub fn peer_gaze_target(&self) -> Option<Point> {
        if self.peer_target.is_some()
            && matches!(
                self.current,
                Behavior::Greet | Behavior::Chase | Behavior::Nuzzle
            )
        {
            self.peer_head
        } else {
            None
        }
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
                | Behavior::Nuzzle
        )
    }

    /// 行为自带朝向，不跟光标翻身：走动、追、扑按前进方向，睡、敲键盘、伸懒腰保持着进去时的方向。
    /// 只有发呆与盯着鼠标跟着光标转身，那两种的朝向归动画层。
    pub fn has_heading(&self) -> bool {
        !matches!(self.current, Behavior::Idle | Behavior::Watch)
    }

    /// 是否正在坐着竖腿舔毛。舔毛期间不因光标转身，也不累计互动追逐兴趣。
    pub fn is_grooming(&self, now: MonoMs) -> bool {
        if self.current != Behavior::Idle {
            return false;
        }
        let t = now.0.saturating_sub(self.started.0) as f32 / 1000.0;
        t >= 8.0 && (t - 8.0).rem_euclid(16.0) < 5.0
    }

    /// 每拍调一次。返回窗口该挪到的左上角，None 表示不用动。
    pub fn tick(&mut self, now: MonoMs, dt_ms: u64, ctx: &Context) -> Option<Point> {
        let dt_clamped = dt_ms.min(250);
        let dt = dt_clamped as f32 / 1000.0;
        let p = ctx.perception;
        // 走到一半显示器布局可能变了，旧目标落在活动范围外就永远走不到。每拍按当前范围重新夹一遍。
        if let Some(to) = self.walk_to {
            self.walk_to = Some(clamp_point(to, &ctx.work, &ctx.window));
        }
        // 主人敲键盘点鼠标的密度。
        if p.activity > 0.3 {
            self.active_ms = self.active_ms.saturating_add(dt_ms);
        } else if p.activity < 0.05 {
            self.active_ms = 0;
        }
        if self.current != Behavior::Sleep {
            self.awake_ms = self.awake_ms.saturating_add(dt_ms);
        }
        if self.current == Behavior::Idle {
            self.wander_idle_ms = self.wander_idle_ms.saturating_add(dt_ms);
        }
        // 话还挂在头上的时候不起回窝的念头。`wake` 只把猫切到发呆，累坏的猫疲劳还在，
        // 下一拍就又回窝，大模型隔几秒才接的那句话就对着闭眼的猫挂到截止。
        let speaking = self.bubble.as_ref().is_some_and(|b| now <= b.until);
        self.wants_sleep =
            !speaking && (ctx.needs.fatigue >= 70.0 || self.awake_ms >= self.awake_budget_ms);

        // 光标引起注意：需先在对称互动区内停留满阈值，且未在舔毛、晃动够快，避免路过时突然追上去。
        let head = self.body_mode(now).head_center();
        let scale = if ctx.scale.is_finite() && ctx.scale > 0.0 {
            ctx.scale.max(0.25)
        } else {
            1.0
        };
        let attentive = matches!(self.current, Behavior::Idle | Behavior::Watch);
        let grooming = self.is_grooming(now);
        let anchor_x = (ctx.window.x + ctx.window.w / 2) as f32;
        let anchor_y = head_y(ctx, head) as f32;
        let near_cursor = attentive
            && !grooming
            && p.input_available
            && p.cursor.is_some_and(|c| {
                let d = (c.x as f32 - anchor_x).hypot(c.y as f32 - anchor_y);
                d.is_finite() && d <= INTERACT_RANGE * scale
            });
        if near_cursor {
            self.near_cursor_ms = self.near_cursor_ms.saturating_add(dt_clamped);
        } else {
            self.near_cursor_ms = self
                .near_cursor_ms
                .saturating_sub(dt_clamped.saturating_mul(3));
        }
        let speed_logical = p.cursor_speed / scale;
        let exciting = near_cursor
            && self.near_cursor_ms >= INTERACT_DWELL_MS
            && speed_logical > INTEREST_SPEED;
        if exciting {
            self.interest = (self.interest + dt * (0.3 + speed_logical / 900.0)).min(1.0);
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
                // 睡够解乏，或者睡满了这一觉的额度，二选一先到就醒。
                if now.0.saturating_sub(self.started.0) >= self.sleep_budget_ms
                    || (expired && ctx.needs.fatigue < 8.0)
                {
                    Behavior::Stretch
                } else {
                    Behavior::Sleep
                }
            }
            Behavior::Stretch | Behavior::Pounce | Behavior::Type => {
                if expired {
                    Behavior::Idle
                } else {
                    self.current
                }
            }
            Behavior::Chase => {
                if self.peer_target.is_some() {
                    if expired || self.find_peer(ctx).is_none() {
                        self.clear_peer();
                        self.peer_cooldown_until = MonoMs(now.0.saturating_add(PEER_COOLDOWN_MS));
                        Behavior::Idle
                    } else {
                        Behavior::Chase
                    }
                } else if expired {
                    // 耐心用完就是没兴趣了。不清的话兴趣还满着，发呆一拍又追上去，等于从不放弃。
                    self.interest = 0.0;
                    self.near_cursor_ms = 0;
                    Behavior::Idle
                } else {
                    Behavior::Chase
                }
            }
            Behavior::Greet => {
                let Some(peer) = self.find_peer(ctx).cloned() else {
                    self.clear_peer();
                    return Behavior::Idle;
                };
                self.peer_head = Some(peer.head);
                self.facing_left = peer.head.x < ctx.window.center().x;
                if expired {
                    if within_nuzzle_range(Point::new(ctx.window.x, ctx.window.y), &peer, ctx.scale)
                    {
                        Behavior::Nuzzle
                    } else {
                        Behavior::Chase
                    }
                } else {
                    Behavior::Greet
                }
            }
            Behavior::Nuzzle => {
                if let Some(peer) = self.find_peer(ctx).cloned() {
                    self.peer_head = Some(peer.head);
                    self.facing_left = peer.head.x < ctx.window.center().x;
                }
                if expired {
                    self.clear_peer();
                    self.peer_cooldown_until = MonoMs(now.0.saturating_add(PEER_COOLDOWN_MS));
                    Behavior::Idle
                } else {
                    Behavior::Nuzzle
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
                    .is_none_or(|to| (to.x - here.x).abs() <= 6 && (to.y - here.y).abs() <= 6);
                if arrived {
                    // 回窝路上来了句话，走到窝门口话还没说完就先坐着，说完在发呆里再起意回窝。
                    if self.walking_to_nest && self.wants_sleep {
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
            self.peer_target = None;
            self.peer_head = None;
            return Behavior::Chase;
        }
        if self.interest > 0.25 && ctx.perception.input_available {
            return Behavior::Watch;
        }
        if now >= self.peer_cooldown_until
            && let Some(peer) = nearest_peer(ctx)
        {
            self.peer_target = Some(peer.id.clone());
            self.peer_head = Some(peer.head);
            self.facing_left = peer.head.x < ctx.window.center().x;
            return Behavior::Greet;
        }
        if self.active_ms >= TYPE_MIN_ACTIVE_MS && now >= self.type_cooldown_until && expired {
            return Behavior::Type;
        }
        if expired {
            self.until = MonoMs(
                now.0
                    .saturating_add(IDLE_MIN_MS + self.next_rand() % IDLE_MAX_EXTRA_MS),
            );
        }
        if self.wander != WanderFrequency::Off && self.wander_idle_ms >= self.wander_target_ms {
            self.walking_to_nest = false;
            self.wander_idle_ms = 0;
            self.wander_target_ms = self.roll_wander_target();
            let r = self.next_rand();
            self.walk_to = Some(self.wander.pick_target(ctx, r));
            return Behavior::Walk;
        }
        Behavior::Idle
    }

    fn enter(&mut self, next: Behavior, now: MonoMs, ctx: &Context) {
        self.started = now;
        self.current = next;
        if next != Behavior::Idle {
            self.wander_idle_ms = 0;
        }
        if !matches!(next, Behavior::Greet | Behavior::Chase | Behavior::Nuzzle) {
            self.clear_peer();
        }
        match next {
            Behavior::Sleep => {
                self.until = MonoMs(now.0 + SLEEP_MIN_MS);
                self.sleep_budget_ms = SLEEP_MAX_MS / 2 + self.next_rand() % (SLEEP_MAX_MS / 2);
                self.awake_ms = 0;
                // 睡在哪，哪就是窝。换了屏之后窝被夹到这块屏上，下次回的还是这里。
                self.nest = Point::new(ctx.window.x, ctx.window.y);
                // 下一次醒多久又回去，重新掷一次。
                self.awake_budget_ms =
                    AWAKE_BUDGET_MS / 2 + self.next_rand() % (AWAKE_BUDGET_MS / 2);
                self.interest = 0.0;
                self.near_cursor_ms = 0;
                self.walking_to_nest = false;
            }
            Behavior::Chase => {
                self.until = MonoMs(now.0 + CHASE_PATIENCE_MS);
                self.phase = 0.0;
            }
            Behavior::Pounce => {
                self.until = MonoMs(now.0 + POUNCE_MS);
                // 扑过了这一轮就结束，想再追得重新看上它。不然扑完发呆一拍又追，停不下来。
                self.interest = 0.0;
                self.near_cursor_ms = 0;
            }
            Behavior::Watch => self.until = MonoMs(now.0 + WATCH_MAX_MS),
            Behavior::Type => {
                self.until = MonoMs(now.0 + TYPE_MS);
                self.type_cooldown_until = MonoMs(now.0 + TYPE_COOLDOWN_MS);
                self.phase = 0.0;
            }
            Behavior::Stretch => self.until = MonoMs(now.0 + STRETCH_MS),
            Behavior::Greet => {
                self.until = MonoMs(now.0 + PEER_GREET_MS);
                self.phase = 0.0;
            }
            Behavior::Nuzzle => {
                self.until = MonoMs(now.0 + PEER_NUZZLE_MS);
                self.phase = 0.0;
            }
            Behavior::Idle => {
                self.until = MonoMs(
                    now.0
                        .saturating_add(IDLE_MIN_MS + self.next_rand() % IDLE_MAX_EXTRA_MS),
                );
                self.walk_to = None;
                self.wander_idle_ms = 0;
                self.wander_target_ms = self.roll_wander_target();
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
                // 纯竖直的一步没有左右可言，保持原来的朝向。横坐标相同还硬比大小，会把它翻成朝右。
                if to.x != here.x {
                    self.facing_left = to.x < here.x;
                }
                self.phase += dt * 9.0;
                let (new, _) = step_toward(here, to, WALK_SPEED * ctx.scale * dt);
                Some(new)
            }
            Behavior::Chase => {
                if self.peer_target.is_some() {
                    let peer = self.find_peer(ctx)?.clone();
                    self.peer_head = Some(peer.head);
                    let offset = (PEER_STOP_OFFSET * ctx.scale).round() as i32;
                    let side_x = if here.x <= peer.pos.x {
                        peer.pos.x.saturating_sub(offset)
                    } else {
                        peer.pos.x.saturating_add(offset)
                    };
                    let target = clamp_point(
                        Point::new(side_x, floor_y(&ctx.work, &ctx.window)),
                        &ctx.work,
                        &ctx.window,
                    );
                    if target.x != here.x {
                        self.facing_left = target.x < here.x;
                    }
                    self.phase += dt * 16.0;
                    let (new, arrived) =
                        step_toward(here, target, CHASE_SPEED * 0.85 * ctx.scale * dt);
                    if within_nuzzle_range(new, &peer, ctx.scale) {
                        let new_center_x = new.x.saturating_add(ctx.window.w / 2);
                        self.facing_left = peer.head.x < new_center_x;
                        self.enter(Behavior::Nuzzle, now, ctx);
                        return Some(new);
                    }
                    if arrived {
                        // 已经贴到工作区边缘仍够不到同伴（例如对方在另一块屏或被拖到高处），结束追逐。
                        self.clear_peer();
                        self.peer_cooldown_until = MonoMs(now.0.saturating_add(PEER_COOLDOWN_MS));
                        self.enter(Behavior::Idle, now, ctx);
                        return Some(new);
                    }
                    return Some(new);
                }
                let cursor = ctx.perception.cursor?;
                // 让头落在鼠标上，窗口左上角要往回退头的偏移。
                let target = Point::new(
                    cursor.x - (HEAD_CENTER.0 * ctx.scale) as i32,
                    floor_y(&ctx.work, &ctx.window),
                );
                if target.x != here.x {
                    self.facing_left = target.x < here.x;
                }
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

    fn find_peer<'a>(&self, ctx: &Context<'a>) -> Option<&'a PeerCat> {
        let id = self.peer_target.as_deref()?;
        ctx.peers.iter().find(|peer| peer.id == id)
    }

    /// 此刻的身体形态。发呆超过 5 秒就坐下，与 `pose` 里的画法一致。
    pub fn body_mode(&self, now: MonoMs) -> BodyMode {
        let t = now.0.saturating_sub(self.started.0) as f32 / 1000.0;
        match self.current {
            Behavior::Sleep => BodyMode::Lie,
            Behavior::Watch | Behavior::Type => BodyMode::Sit,
            Behavior::Idle if t > 5.0 => BodyMode::Sit,
            _ => BodyMode::Stand,
        }
    }

    /// 此刻头在屏幕上的位置，物理像素。
    pub fn head_center(&self, now: MonoMs, ctx: &Context) -> Point {
        let head = self.body_mode(now).head_center();
        Point::new(head_x(ctx, self.facing_left, head), head_y(ctx, head))
    }

    pub fn pose(&self, now: MonoMs, base: &Pose) -> Pose {
        let t = now.0.saturating_sub(self.started.0) as f32 / 1000.0;
        let mut pose = *base;
        // 只有发呆与盯着鼠标跟着光标转身，其余行为用行为层的朝向。
        if self.has_heading() {
            pose.flip = self.facing_left;
        }
        pose.paw_lift = [0.0; 2];
        pose.prop = Prop::None;
        match self.current {
            Behavior::Idle => {
                pose.mode = if t > 5.0 {
                    BodyMode::Sit
                } else {
                    BodyMode::Stand
                };
                // 坐着发呆久了，偶尔自然地竖起后腿舔几下毛再放下（复用真实三段式舔毛节律）。
                if self.is_grooming(now) {
                    poses::apply_idle_groom(t, &mut pose);
                } else {
                    let breathe = (t * 1.4).sin();
                    pose.spine_arch = 0.04 * breathe;
                    pose.tail_wag = (t * 1.5).sin() * 14.0 + (t * 0.6).cos() * 4.0;
                    pose.tail_lift = 4.0 * (t * 0.9).sin();
                    pose.pupil_scale = 1.0;
                }
            }
            _ => self.apply_active_pose(t, &mut pose),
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

#[cfg(test)]
mod tests;
