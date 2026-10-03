//! 行为层：决定猫此刻在做什么、往哪走、摆什么姿势，是规则版的行为层。
//! 输入是感知现状、数值与时间，输出是行为、窗口该挪到哪、这一帧的姿态和要说的话。
//! mod 与大模型在它上面加东西，不是替掉它。

use std::f32::consts::{PI, TAU};

use crate::{
    event::PeerCat,
    geom::{Point, Rect},
    perceive::Perception,
    pose::{BodyMode, CAT_TOP, Emotion, HEAD_CENTER, Pose, Prop},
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
                // 坐着发呆久了，偶尔自然地竖起后腿舔几下毛再放下（复用真实三段式舔毛节律）。
                let groom_window = t >= 8.0 && ((t - 8.0).rem_euclid(16.0) < 5.0);
                if groom_window {
                    let g_t = (t - 8.0).rem_euclid(16.0);
                    let fade_in = (g_t / 0.45).clamp(0.0, 1.0);
                    let fade_out = ((5.0 - g_t) / 0.45).clamp(0.0, 1.0);
                    let w = fade_in.min(fade_out);
                    let (dip, hdx, hdy, tilt, tongue, lick_p, leg_push, eye_open) =
                        crate::onboard::groom_lick_cycle(g_t, 1.35, 0.15, false);
                    pose.hind_antenna = ((0.94 + leg_push * 0.05) * w).clamp(0.0, 1.0);
                    pose.paw_spread = 0.85 * w;
                    pose.head_dip = dip * w;
                    pose.head_dx = hdx * w;
                    pose.head_dy = hdy * w;
                    pose.head_tilt = tilt * w;
                    pose.tongue_out = tongue * w;
                    pose.lick_phase = lick_p;
                    pose.eye_open = pose.eye_open * (1.0 - w) + eye_open * w;
                    if w > 0.2 {
                        pose.gaze_x = -0.92;
                        pose.gaze_y = 0.92;
                    }
                    pose.ear_l = -0.22 * w;
                    pose.ear_r = -0.14 * w;
                    pose.fur_puff = 0.30 * w;
                } else {
                    let breathe = (t * 1.4).sin();
                    pose.spine_arch = 0.04 * breathe;
                    pose.tail_wag = (t * 1.5).sin() * 14.0 + (t * 0.6).cos() * 4.0;
                    pose.tail_lift = 4.0 * (t * 0.9).sin();
                    pose.pupil_scale = 1.0;
                }
            }
            Behavior::Sleep => {
                pose.mode = BodyMode::Lie;
                pose.emotion = Emotion::Sleepy;
                pose.eye_open = 0.0;
                pose.gaze_x = 0.0;
                pose.gaze_y = 0.0;
                // 深睡时缓慢深沉的腹式呼吸与偶发尾尖轻抽。
                let breath = (t * TAU / 4.4).sin();
                pose.body_dy = breath * 1.1;
                pose.body_squash = 0.98 + 0.04 * breath;
                pose.spine_arch = 0.10 + 0.06 * breath;
                pose.head_dy = breath * 0.7;
                pose.head_tilt = 2.0 + breath * 1.2;
                let twitch = ((t * 0.55).sin() - 0.88).max(0.0) * 8.0;
                pose.tail_wag = (t * 9.0).sin() * 10.0 * twitch;
                pose.fur_puff = 0.38;
                pose.pupil_scale = 0.8;
                pose.prop = Prop::Nest;
            }
            Behavior::Walk => {
                pose.mode = BodyMode::Stand;
                // 四拍自然猫步：带弧线抬爪、轻微胸口起伏、头部保持稳定、尾巴轻摇平衡。
                walk_cycle(&mut pose, self.phase, 6.2, 5.2);
                pose.spine_arch = (self.phase * 2.0).sin() * 0.08;
                pose.body_tilt = (self.phase * 2.0).cos() * 1.8;
                pose.head_dy = -pose.body_dy * 0.45;
                pose.head_tilt = (self.phase).sin() * 2.2;
                pose.tail_lift = 10.0 + (self.phase).sin() * 4.0;
                pose.tail_wag = (self.phase * 0.5).sin() * 22.0;
            }
            Behavior::Chase => {
                pose.mode = BodyMode::Stand;
                // 疾跑扑逐：脊柱屈伸波浪（腾空拉长 -> 落地收腰）、身体前倾冲刺、飞机耳、大瞳孔。
                let wave = self.phase.sin();
                let stride_f = self.phase.sin();
                let stride_b = (self.phase + 0.85).sin();
                pose.leg_dx = [
                    stride_f * 10.5,
                    (self.phase + 0.35).sin() * 9.5,
                    -stride_b * 10.0,
                    -(self.phase + 1.2).sin() * 9.0,
                ];
                pose.leg_lift = [
                    stride_f.max(0.0) * 7.5,
                    (self.phase + 0.35).sin().max(0.0) * 7.0,
                    (-stride_b).max(0.0) * 6.5,
                    (-(self.phase + 1.2).sin()).max(0.0) * 6.0,
                ];
                pose.spine_arch = -0.22 * wave;
                pose.body_tilt = 7.5 + 3.5 * wave;
                pose.body_squash = 1.08 + 0.08 * wave;
                pose.body_dy = -3.0 - wave.max(0.0) * 4.5;
                pose.head_dx = 4.5;
                pose.head_dy = 2.0;
                pose.head_tilt = -4.0;
                pose.ear_l = -14.0;
                pose.ear_r = -10.0;
                pose.tail_lift = -4.0;
                pose.tail_wag = (self.phase * 0.5).sin() * 28.0;
                pose.eye_open = 1.0;
                pose.pupil_scale = 1.32;
                pose.fur_puff = 0.28;
                pose.paw_spread = 0.55;
            }
            Behavior::Pounce => {
                pose.mode = BodyMode::Stand;
                let k = (t * 1000.0 / POUNCE_MS as f32).clamp(0.0, 1.0);
                if k < 0.38 {
                    // 1. 蓄力压低 + 经典扭屁股（butt wiggle）准备起跳
                    let u = k / 0.38;
                    let wiggle = (u * PI * 5.0).sin() * (0.4 + 0.6 * u);
                    pose.body_squash = 1.0 - 0.24 * u;
                    pose.body_dx = wiggle * 3.8;
                    pose.body_dy = 5.5 * u;
                    pose.spine_arch = -0.35 * u;
                    pose.body_tilt = 10.0 * u;
                    pose.head_dx = 3.0 * u;
                    pose.head_dy = 6.0 * u;
                    pose.head_tilt = -6.0 * u;
                    pose.ear_l = -16.0 * u;
                    pose.ear_r = -14.0 * u;
                    pose.leg_dx = [-4.0 * u, -4.0 * u, -6.0 * u, -6.0 * u];
                    pose.tail_lift = -8.0 * u;
                    pose.tail_wag = wiggle * 34.0;
                } else if k < 0.78 {
                    // 2. 抛物线腾空扑出：双前爪前伸抓扑、脊柱舒展拉长
                    let u = (k - 0.38) / 0.40;
                    let arc = (u * PI).sin();
                    pose.body_squash = 1.16 + 0.06 * arc;
                    pose.body_dy = -15.0 * arc;
                    pose.spine_arch = -0.25 * arc;
                    pose.body_tilt = -12.0 * (1.0 - 2.0 * u);
                    pose.head_dx = 5.0 * arc;
                    pose.head_dy = -3.0 * arc;
                    pose.head_tilt = -5.0;
                    pose.ear_l = -12.0;
                    pose.ear_r = -10.0;
                    pose.leg_dx = [11.5 * arc, 10.5 * arc, -9.0 * arc, -8.5 * arc];
                    pose.leg_lift = [10.0 * arc, 9.0 * arc, 5.0 * arc, 4.5 * arc];
                    pose.tail_lift = 14.0 * arc;
                    pose.tail_wag = 18.0;
                } else {
                    // 3. 落地缓冲压扁再回弹
                    let u = (k - 0.78) / 0.22;
                    let cushion = (u * PI).sin();
                    pose.body_squash = 1.0 - 0.20 * cushion;
                    pose.body_dy = 4.5 * cushion;
                    pose.spine_arch = 0.25 * cushion;
                    pose.body_tilt = 4.0 * cushion;
                    pose.head_dy = 4.0 * cushion;
                    pose.leg_dx = [
                        4.0 * (1.0 - u),
                        4.0 * (1.0 - u),
                        -2.0 * (1.0 - u),
                        -2.0 * (1.0 - u),
                    ];
                }
                pose.eye_open = 1.0;
                pose.pupil_scale = 1.35;
                pose.fur_puff = 0.55;
                pose.paw_spread = 0.9;
            }
            Behavior::Watch => {
                pose.mode = BodyMode::Sit;
                pose.emotion = Emotion::Curious;
                // 警觉坐姿微前倾，双耳锁定声源，尾尖高频小幅轻甩。
                pose.spine_arch = -0.10;
                pose.body_tilt = 3.5;
                pose.head_dx = 2.5;
                pose.head_dy = 1.5;
                pose.ear_l = -10.0;
                pose.ear_r = 10.0 + if (t * 1.9).sin() > 0.90 { 9.0 } else { 0.0 };
                pose.tail_lift = -4.0;
                pose.tail_wag = (t * 8.5).sin() * 14.0;
                pose.eye_open = 1.0;
                pose.pupil_scale = 1.22;
                pose.paw_spread = 0.2;
            }
            Behavior::Type => {
                pose.mode = BodyMode::Sit;
                pose.prop = Prop::Keyboard;
                // 认真敲键盘：微微前倾，双爪有节奏交替拍打，头部随节奏轻点，偶尔抬眼瞟一眼屏幕。
                let glance = ((t * 0.75).sin() > 0.86) as i32 as f32;
                pose.gaze_x = 0.15 * glance;
                pose.gaze_y = 0.58 * (1.0 - glance) - 0.15 * glance;
                pose.spine_arch = 0.12;
                pose.body_tilt = 4.5;
                pose.head_dy = 2.0 + (self.phase * 0.5).sin().abs() * 1.8;
                pose.head_tilt = (self.phase * 0.5).sin() * 3.5;
                pose.paw_lift = [
                    self.phase.sin().max(0.0) * 5.2,
                    (self.phase + PI).sin().max(0.0) * 5.2,
                ];
                pose.ear_l = -4.0 + self.phase.sin() * 2.5;
                pose.ear_r = 4.0 - self.phase.sin() * 2.5;
                pose.tail_wag = (t * 3.2).sin() * 10.0;
            }
            Behavior::Stretch => {
                pose.mode = BodyMode::Stand;
                // 三段式经典猫咪瑜伽伸懒腰：前俯塌腰 -> 颤抖抻直绽开脚趾 -> 经典大弓背回弹。
                let k = (t * 1000.0 / STRETCH_MS as f32).clamp(0.0, 1.0);
                if k < 0.35 {
                    let s = smoothstep(k / 0.35);
                    pose.spine_arch = -0.68 * s;
                    pose.body_tilt = 13.0 * s;
                    pose.body_squash = 1.0 + 0.24 * s;
                    pose.body_dy = 7.0 * s;
                    pose.head_dx = 5.0 * s;
                    pose.head_dy = 12.0 * s;
                    pose.head_tilt = -8.0 * s;
                    pose.leg_dx = [11.5 * s, 11.0 * s, -3.0 * s, -3.0 * s];
                    pose.tail_lift = 16.0 * s;
                    pose.tail_wag = 18.0 * s;
                    pose.eye_open = 1.0 - 0.72 * s;
                    pose.paw_spread = 0.95 * s;
                } else if k < 0.72 {
                    let tremble = (t * 38.0).sin() * 0.7;
                    pose.spine_arch = -0.68;
                    pose.body_tilt = 13.0;
                    pose.body_squash = 1.24;
                    pose.body_dy = 7.0 + tremble * 0.5;
                    pose.body_dx = tremble;
                    pose.head_dx = 5.0;
                    pose.head_dy = 12.0 + tremble * 0.4;
                    pose.head_tilt = -8.0;
                    pose.leg_dx = [11.5, 11.0, -3.0, -3.0];
                    pose.tail_lift = 18.0;
                    pose.tail_wag = 22.0 + tremble * 3.0;
                    pose.eye_open = 0.22;
                    pose.paw_spread = 1.0;
                } else {
                    // 后段经典向上大弓背，再柔和回正
                    let u = (k - 0.72) / 0.28;
                    let arch_bell = (u * PI).sin();
                    let back = 1.0 - smoothstep(u);
                    pose.spine_arch = -0.68 * back + 0.58 * arch_bell;
                    pose.body_tilt = 13.0 * back - 5.0 * arch_bell;
                    pose.body_squash = 1.0 + 0.24 * back - 0.14 * arch_bell;
                    pose.body_dy = 7.0 * back - 3.5 * arch_bell;
                    pose.head_dx = 5.0 * back;
                    pose.head_dy = 12.0 * back;
                    pose.head_tilt = -8.0 * back + 4.0 * arch_bell;
                    pose.leg_dx = [11.5 * back, 11.0 * back, -3.0 * back, -3.0 * back];
                    pose.tail_lift = 18.0 * back + 12.0 * arch_bell;
                    pose.tail_wag = 20.0 * back;
                    pose.eye_open = 0.22 + 0.78 * u;
                    pose.paw_spread = 1.0 * back;
                }
                pose.fur_puff = 0.3;
            }
            Behavior::Greet => {
                pose.mode = BodyMode::Stand;
                pose.emotion = Emotion::Curious;
                // 友好问候：直立微昂头、好奇歪头、高举问号尾、双耳前倾。
                pose.spine_arch = 0.08;
                pose.body_tilt = -3.0;
                pose.ear_l = -12.0;
                pose.ear_r = 12.0;
                pose.head_tilt = (t * 2.8).sin() * 8.5;
                pose.head_dy = -1.5;
                pose.tail_lift = 20.0;
                pose.tail_wag = (t * 4.5).sin() * 14.0;
                pose.eye_open = 1.0;
                pose.pupil_scale = 1.18;
                pose.fur_puff = 0.22;
            }
            Behavior::Nuzzle => {
                pose.mode = BodyMode::Stand;
                pose.emotion = Emotion::Happy;
                // 亲昵贴贴：脸颊做 8 字形轻蹭、眯眼脸红、身体暖暖贴过去、高尾巴欢快摇摆。
                let w = t * 6.5;
                pose.blush = 1.0;
                pose.spine_arch = 0.18 + 0.08 * w.sin();
                pose.body_tilt = -4.0 + w.cos() * 3.0;
                pose.body_dx = w.sin() * 3.2;
                pose.body_squash = 0.94 + 0.06 * w.cos();
                pose.head_dx = w.sin() * 5.2;
                pose.head_dy = (w * 2.0).sin() * 2.4;
                pose.head_tilt = w.sin() * 12.5;
                pose.ear_l = -6.0;
                pose.ear_r = 6.0;
                pose.eye_open = 0.22;
                pose.tail_lift = 22.0;
                pose.tail_wag = (t * 8.0).sin() * 26.0;
                pose.pupil_scale = 1.25;
                pose.fur_puff = 0.32;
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

fn smoothstep(t: f32) -> f32 {
    let x = t.clamp(0.0, 1.0);
    x * x * (3.0 - 2.0 * x)
}

/// 四拍自然猫步：对角步态带柔和弧线抬爪，重心轻微起伏。
fn walk_cycle(pose: &mut Pose, phase: f32, amp: f32, lift: f32) {
    let a = phase.sin();
    let b = (phase + PI).sin();
    let a_lift = (phase.cos()).max(0.0);
    let b_lift = ((phase + PI).cos()).max(0.0);
    pose.leg_dx = [a * amp, b * amp, b * amp * 0.92, a * amp * 0.92];
    pose.leg_lift = [
        a_lift * lift,
        b_lift * lift,
        b_lift * lift * 0.85,
        a_lift * lift * 0.85,
    ];
    pose.body_dy = -(phase * 2.0).sin().abs() * 1.8;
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
