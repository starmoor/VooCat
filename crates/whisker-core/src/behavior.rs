//! 行为层：决定猫此刻在做什么、往哪走、摆什么姿势，是规则版的行为层。
//! 输入是感知现状、数值与时间，输出是行为、窗口该挪到哪、这一帧的姿态和要说的话。
//! mod 与大模型在它上面加东西，不是替掉它。

use std::f32::consts::{PI, TAU};

use crate::{
    event::PeerCat,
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
            active_ms: 0,
            type_cooldown_until: MonoMs(0),
            awake_ms: 0,
            awake_budget_ms: AWAKE_BUDGET_MS,
            wants_sleep: false,
            sleep_budget_ms: SLEEP_MAX_MS,
            walking_to_nest: false,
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
        self.clear_peer();
        self.interest = 0.0;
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

    /// 每拍调一次。返回窗口该挪到的左上角，None 表示不用动。
    pub fn tick(&mut self, now: MonoMs, dt_ms: u64, ctx: &Context) -> Option<Point> {
        let dt = dt_ms.min(250) as f32 / 1000.0;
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
        // 话还挂在头上的时候不起回窝的念头。`wake` 只把猫切到发呆，累坏的猫疲劳还在，
        // 下一拍就又回窝，大模型隔几秒才接的那句话就对着闭眼的猫挂到截止。
        let speaking = self.bubble.as_ref().is_some_and(|b| now <= b.until);
        self.wants_sleep =
            !speaking && (ctx.needs.fatigue >= 70.0 || self.awake_ms >= self.awake_budget_ms);

        // 光标引起注意。只有闲着的时候才会被打动。
        let head = self.body_mode(now).head_center();
        let attentive = matches!(self.current, Behavior::Idle | Behavior::Watch);
        let exciting = attentive
            && p.input_available
            && p.cursor.zip(p.cursor).is_some()
            && (p.cursor.unwrap().x as f32 - head_x(ctx, self.facing_left, head) as f32)
                .hypot(p.cursor.unwrap().y as f32 - head_y(ctx, head) as f32)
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
            Behavior::Greet => {
                pose.mode = BodyMode::Stand;
                pose.ear_l = -10.0;
                pose.ear_r = 10.0;
                pose.head_tilt = (t * 2.5).sin() * 5.0;
                pose.tail_lift = 12.0;
                pose.tail_wag = (t * 4.5).sin() * 14.0;
                pose.eye_open = 1.0;
            }
            Behavior::Nuzzle => {
                pose.mode = BodyMode::Stand;
                pose.blush = 1.0;
                pose.head_tilt = (t * 7.0).sin() * 11.0;
                pose.head_dx = (t * 7.0).sin() * 4.0;
                pose.body_squash = 0.94 + 0.06 * (t * 7.0).cos();
                pose.eye_open = 0.25;
                pose.tail_lift = 18.0;
                pose.tail_wag = (t * 8.0).sin() * 24.0;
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
fn head_x(ctx: &Context, facing_left: bool, head: (f32, f32)) -> i32 {
    let offset = if facing_left {
        SCENE_WIDTH - head.0
    } else {
        head.0
    };
    ctx.window.x + (offset * ctx.scale) as i32
}

fn head_y(ctx: &Context, head: (f32, f32)) -> i32 {
    ctx.window.y + ((CAT_TOP + head.1) * ctx.scale) as i32
}

/// 两只猫是否已经贴近到可以蹭蹭的二维距离内。
fn within_nuzzle_range(pos: Point, peer: &PeerCat, scale: f32) -> bool {
    (peer.pos.x - pos.x).abs() as f32 <= PEER_NUZZLE_RANGE * scale
        && (peer.pos.y - pos.y).abs() as f32 <= PEER_NUZZLE_RANGE_Y * scale
}

/// 挑同一块工作区里最近且在视线范围内的同伴猫。
fn nearest_peer<'a>(ctx: &Context<'a>) -> Option<&'a PeerCat> {
    let max_dist = PEER_DETECT_RANGE * ctx.scale;
    let me = ctx.window.center();
    ctx.peers
        .iter()
        .filter(|peer| ctx.work.contains(peer.head) || ctx.work.contains(peer.pos))
        .filter_map(|peer| {
            let dist = (peer.head.x as f32 - me.x as f32).hypot(peer.head.y as f32 - me.y as f32);
            (dist <= max_dist).then_some((dist, peer))
        })
        .min_by(|a, b| a.0.total_cmp(&b.0))
        .map(|(_, peer)| peer)
}

/// 窗口逻辑画布的宽。
const SCENE_WIDTH: f32 = 192.0;

/// 猫的脚踩的那条线，对应窗口左上角的纵坐标。
pub fn floor_y(work: &Rect, window: &Rect) -> i32 {
    work.bottom().saturating_sub(window.h).max(work.y)
}

/// 一块屏上默认的窝：右下角往里留一点边，窗口整个在屏内。换屏时窝搬到这里。
pub fn home_nest(area: &Rect, window: &Rect) -> Point {
    const MARGIN: i32 = 24;
    let x = area
        .right()
        .saturating_sub(window.w)
        .saturating_sub(MARGIN)
        .max(area.x);
    let y = area
        .bottom()
        .saturating_sub(window.h)
        .saturating_sub(MARGIN)
        .max(area.y);
    Point::new(x, y)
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
mod tests;
