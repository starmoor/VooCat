//! World：内核状态机。收 Event 出 Effect，单线程，不碰 OS。
//! 管窗口不跑出工作区、透明处点击穿透、拖动、呼吸眨眼与看向光标；
//! R2 起还养着一个感知状态机，把传感器事件攒成“现在是什么情况”。

use crate::{
    anim::Anim,
    apps::AppInfo,
    behavior::{Behavior, BehaviorState, Context as BehaviorContext, clamp_point},
    effect::Effect,
    event::Event,
    geom::{Point, Rect},
    logging::LogLevel,
    perceive::{MouseKind, Perception, Signal},
    stats::{BodyState, Stats},
    time::{MonoMs, UnixMs},
};

/// 右键菜单的选项，顺序就是 `Event::Menu` 回传的下标。
pub const MENU_ITEMS: &[&str] = &["退出 VooCat"];

/// 呼吸动画的帧间隔，约 12 帧。静止时不必满帧。
const IDLE_FRAME_MS: u64 = 83;
/// 眨眼很快，期间提到约 30 帧。
const BLINK_FRAME_MS: u64 = 33;
/// 光标贴着猫时提高轮询频率，让它及时变得可点或者可穿透。
const NEAR_POLL_MS: u64 = 16;
/// 走动、追逐、敲键盘这些动作要密一些的帧才顺。
const ANIM_FRAME_MS: u64 = 33;
/// 光标远离时少查几次。
const FAR_POLL_MS: u64 = 80;
/// “靠近”的范围：窗口四周外扩这么多像素。
const NEAR_MARGIN: i32 = 96;

/// 右键菜单里“退出”的下标。
pub const MENU_QUIT: usize = 0;

#[derive(Debug, Clone)]
pub struct World {
    /// 窗口左上角在虚拟屏幕上的位置，物理像素。
    pub pos: Point,
    /// 窗口尺寸，物理像素。
    pub size: Point,
    /// 可活动范围，是所有显示器工作区的并集，猫可以跨屏被拖动。
    pub work: Rect,
    anim: Anim,
    head_offset: Point,
    cursor: Option<Point>,
    on_body: bool,
    click_through: bool,
    dragging: bool,
    quit: bool,
    /// 感知状态机。鼠标、焦点、在场、电源都在这里。
    perception: Perception,
    /// 这一拍里产生、还没被取走的信号。
    signals: Vec<Signal>,
    /// 最近一次现状事件带来的墙钟。内核自己不会看时间，退出封盘时要靠它。
    last_now: Option<UnixMs>,
    /// 行为层：现在做什么、往哪走、说什么。
    behavior: BehaviorState,
    /// 数值：饥饿、口渴、疲劳、肥胖、开心。
    stats: Stats,
    /// 上一次上报现状的单调时刻，数值按它推进。
    last_observe: Option<MonoMs>,
    /// 物理像素比逻辑像素。
    scale: f32,
}

impl World {
    /// `seed` 决定这个实例的动画节奏。
    pub fn new(pos: Point, size: Point, work: Rect, seed: u64) -> World {
        let size = Point::new(size.x.max(1), size.y.max(1));
        let mut world = World {
            pos,
            size,
            work,
            anim: Anim::new(seed),
            head_offset: Point::new(size.x / 2, size.y / 3),
            cursor: None,
            on_body: false,
            click_through: false,
            dragging: false,
            quit: false,
            perception: Perception::new(),
            signals: Vec::new(),
            last_now: None,
            behavior: BehaviorState::new(pos, seed ^ 0x9E37_79B9_7F4A_7C15),
            stats: Stats::default(),
            last_observe: None,
            scale: 1.0,
        };
        world.pos = world.clamped(pos);
        world
    }

    /// 感知状态，只读。行为层与认知层从这里拿“现在是什么情况”。
    pub fn perception(&self) -> &Perception {
        &self.perception
    }

    /// 取走积压的信号：在场变化、回来、连续工作满刻度、睡眠唤醒这些值得反应的事。
    pub fn take_signals(&mut self) -> Vec<Signal> {
        std::mem::take(&mut self.signals)
    }

    pub fn is_done(&self) -> bool {
        self.quit
    }

    /// 连续工作的累计毫秒。
    pub fn work_ms(&self) -> u64 {
        self.perception.work_ms()
    }

    /// 窗口此刻是否让鼠标事件穿透。
    pub fn click_through(&self) -> bool {
        self.click_through
    }

    pub fn work(&self) -> Rect {
        self.work
    }

    pub fn rect(&self) -> Rect {
        Rect::new(self.pos.x, self.pos.y, self.size.x, self.size.y)
    }

    /// 头部中心在屏幕上的位置。
    pub fn head_center(&self) -> Point {
        // 朝左时整只猫左右镜像，头的横坐标也跟着翻，否则视线与转身都拿错基准。
        let head_x = if self.anim.facing_left() {
            self.size.x - self.head_offset.x
        } else {
            self.head_offset.x
        };
        Point::new(self.pos.x + head_x, self.pos.y + self.head_offset.y)
    }

    /// 动画帧的间隔，眨眼时更短。
    fn frame_interval(&self) -> u64 {
        if self.behavior.is_animated() {
            ANIM_FRAME_MS
        } else if self.anim.is_blinking() {
            BLINK_FRAME_MS
        } else {
            IDLE_FRAME_MS
        }
    }

    /// 光标轮询的间隔。光标贴着窗口时查得勤，让它及时变得可点或可穿透。
    fn poll_interval(&self) -> u64 {
        if self.cursor_near() {
            NEAR_POLL_MS
        } else {
            FAR_POLL_MS
        }
    }

    /// 距下一帧的毫秒数，到点是 0。
    pub fn ms_until_frame(&self, last_tick: MonoMs, now: MonoMs) -> u64 {
        MonoMs(last_tick.0.saturating_add(self.frame_interval()))
            .0
            .saturating_sub(now.0)
    }

    /// 距离下一次需要醒来的毫秒数：最晚睡到下一帧，中间每隔一个光标轮询间隔醒一次。
    /// 醒得比帧早是常态，那时只轮询光标；要不要推进节拍由 `tick_due` 说了算。
    pub fn ms_until_wake(&self, last_tick: MonoMs, now: MonoMs) -> u64 {
        self.ms_until_frame(last_tick, now)
            .min(self.poll_interval())
            .max(1)
    }

    /// 现在要不要推进节拍。帧间隔没走完就不推进：光标轮询和窗口消息都会把主循环提前叫醒，
    /// 它们只改状态，不该多画一帧。`last_tick` 为 None 表示还没节拍过。
    pub fn tick_due(&self, last_tick: Option<MonoMs>, now: MonoMs) -> bool {
        last_tick.is_none_or(|last_tick| self.ms_until_frame(last_tick, now) == 0)
    }

    /// 这一刻的姿态：呼吸、眨眼、视线来自动画层，动作来自行为层。
    pub fn pose(&self, now: MonoMs) -> crate::pose::Pose {
        self.behavior.pose(now, &self.anim.pose(now))
    }

    /// 猫此刻在做什么。
    pub fn behavior(&self) -> Behavior {
        self.behavior.current
    }

    /// 数值现状。
    pub fn needs(&self) -> crate::stats::Needs {
        self.stats.needs()
    }

    /// 情绪值，-1 到 1。负的蔫，正的欢。
    pub fn mood(&self) -> f32 {
        self.stats.mood()
    }

    /// 让猫说一句话，`ms` 毫秒后收起。
    pub fn say(&mut self, text: impl Into<String>, now: MonoMs, ms: u64) {
        self.behavior.say(text, now, ms);
    }

    /// 此刻该显示的话。
    pub fn speech(&self, now: MonoMs) -> Option<&str> {
        self.behavior
            .bubble
            .as_ref()
            .filter(|b| now <= b.until)
            .map(|b| b.text.as_str())
    }

    pub fn handle(&mut self, event: Event) -> Vec<Effect> {
        match event {
            Event::Tick { now } => self.tick(now),
            Event::Cursor { pos, on_body } => {
                self.cursor = Some(pos);
                self.on_body = on_body;
                self.anim.watch(pos, self.head_center());
                self.sync_click_through()
            }
            Event::DragStart { .. } => {
                self.dragging = true;
                // 状态与发出去的效果一起改，之后的光标事件与节拍才不会重复发同一条效果。
                self.click_through = false;
                vec![
                    Effect::CaptureMouse { on: true },
                    Effect::SetClickThrough { on: false },
                ]
            }
            Event::DragDelta { dx, dy } => {
                if !self.dragging {
                    return vec![];
                }
                // 先饱和再加，越界的增量交给 clamped 夹，不在加法上溢出。
                self.pos = self.clamped(Point::new(
                    self.pos.x.saturating_add(dx),
                    self.pos.y.saturating_add(dy),
                ));
                vec![Effect::MoveWindow { pos: self.pos }]
            }
            Event::DragEnd => {
                // 没在拖动就什么都不发，与 DragDelta 一致。运行时逢左键松开必发 DragEnd，
                // 不保证之前有 DragStart。
                if !self.dragging {
                    return vec![];
                }
                // 不同步穿透：此刻手里的光标信息可能是拖动途中的旧值，
                // 下一次轮询带着新位置来时会重新同步，最多晚一个轮询间隔。
                self.dragging = false;
                vec![Effect::CaptureMouse { on: false }]
            }
            Event::Layout {
                size,
                work,
                head_offset,
                scale,
            } => {
                self.scale = if scale.is_finite() && scale > 0.0 {
                    scale
                } else {
                    1.0
                };
                self.size = Point::new(size.x.max(1), size.y.max(1));
                self.work = work;
                self.head_offset = head_offset;
                self.pos = self.clamped(self.pos);
                vec![Effect::MoveWindow { pos: self.pos }]
            }
            Event::MenuRequest => vec![Effect::ShowMenu],
            Event::Mouse { pos, kind, now } => {
                match kind {
                    MouseKind::Move => {
                        self.perception.cursor_moved(pos, now);
                        self.perception.input_pulse(0.012);
                    }
                    MouseKind::Click => self.perception.input_pulse(0.3),
                    MouseKind::Wheel => self.perception.input_pulse(0.05),
                }
                vec![]
            }
            Event::Key => {
                self.perception.input_pulse(0.08);
                vec![]
            }
            Event::Focus {
                exe,
                title,
                category,
                now,
                ..
            } => {
                self.perception.focus_changed(
                    &AppInfo {
                        name: exe,
                        category,
                    },
                    &title,
                    now,
                    &mut self.signals,
                );
                vec![]
            }
            Event::Observe { now, mono, idle_ms } => {
                self.last_now = Some(now);
                let dt = self
                    .last_observe
                    .map(|last| mono.0.saturating_sub(last.0))
                    .unwrap_or(0)
                    .min(5000);
                self.last_observe = Some(mono);
                self.perception.tick(mono, now, idle_ms, &mut self.signals);
                // 睡觉时按睡觉的速率演化数值。
                let body = if self.behavior.current == Behavior::Sleep {
                    BodyState::Sleeping
                } else {
                    BodyState::Awake
                };
                self.stats.advance(body, dt);
                let mut effects = self.usage_effects();
                let rect = self.rect();
                let ctx = BehaviorContext {
                    perception: &self.perception,
                    needs: self.stats.needs(),
                    window: rect,
                    work: self.work,
                    scale: self.scale,
                };
                if let Some(pos) = self.behavior.tick(mono, dt, &ctx) {
                    let pos = clamp_point(pos, &self.work, &rect);
                    if pos != self.pos {
                        self.pos = pos;
                        effects.push(Effect::MoveWindow { pos });
                    }
                }
                effects
            }
            Event::Lifecycle { what, now } => {
                self.perception.lifecycle(what, now, &mut self.signals);
                self.usage_effects()
            }
            Event::Windows(list) => {
                self.perception.snapshot_windows(list);
                vec![]
            }
            Event::Action(action) => {
                self.stats.apply(action);
                vec![]
            }
            Event::InputAvailable(available) => {
                self.perception.input_available = available;
                vec![]
            }
            Event::Menu { item } => {
                if item == MENU_QUIT {
                    self.quit("menu")
                } else {
                    vec![]
                }
            }
            Event::Quit { reason } => self.quit(&reason),
        }
    }

    /// 定稿的焦点时段变成持久化效果。写不写盘由运行时决定。
    fn usage_effects(&mut self) -> Vec<Effect> {
        self.perception
            .take_closed_spans()
            .into_iter()
            .map(Effect::RecordUsage)
            .collect()
    }

    fn quit(&mut self, reason: &str) -> Vec<Effect> {
        self.quit = true;
        // 还在进行的那一段也落定，否则最后一次切换窗口之后的时间整段丢失。
        let mut effects = Vec::new();
        if let Some(now) = self.last_now {
            self.perception.interrupt(now);
            effects.extend(self.usage_effects());
        }
        effects.extend([
            Effect::Log {
                level: LogLevel::Info,
                target: "world".into(),
                message: format!("quit: {reason}"),
            },
            Effect::Quit { code: 0 },
        ]);
        effects
    }

    fn tick(&mut self, now: MonoMs) -> Vec<Effect> {
        self.anim.advance(now);
        let mut effects = self.sync_click_through();
        effects.push(Effect::Present);
        effects
    }

    /// 点击穿透只在“已知光标压在透明处且没在拖动”时打开。光标位置未知时保持可点，
    /// 免得启动瞬间猫点不动。状态没变就不发效果。
    fn sync_click_through(&mut self) -> Vec<Effect> {
        let want = self.cursor.is_some() && !self.dragging && !self.on_body;
        if want == self.click_through {
            vec![]
        } else {
            self.click_through = want;
            vec![Effect::SetClickThrough { on: want }]
        }
    }

    fn cursor_near(&self) -> bool {
        self.cursor
            .is_some_and(|c| self.rect().inflated(NEAR_MARGIN).contains(c))
    }

    /// 窗口整个留在工作区里。工作区比窗口还小时贴左上角。
    fn clamped(&self, pos: Point) -> Point {
        let max_x = self.work.right().saturating_sub(self.size.x);
        let max_y = self.work.bottom().saturating_sub(self.size.y);
        Point::new(
            pos.x.clamp(self.work.x, max_x.max(self.work.x)),
            pos.y.clamp(self.work.y, max_y.max(self.work.y)),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn world() -> World {
        World::new(
            Point::new(100, 100),
            Point::new(192, 192),
            Rect::new(0, 0, 1920, 1040),
            1,
        )
    }

    #[test]
    fn unknown_cursor_keeps_window_clickable() {
        // 还不知道光标在哪，先保持可点，避免猫点不动。
        let mut w = world();
        let fx = w.handle(Event::Tick { now: MonoMs(0) });
        assert_eq!(fx, vec![Effect::Present]);
        assert!(!w.click_through);
    }

    #[test]
    fn click_through_follows_cursor() {
        let mut w = world();
        // 光标在透明处，穿透打开。
        let fx = w.handle(Event::Cursor {
            pos: Point::new(110, 110),
            on_body: false,
        });
        assert_eq!(fx, vec![Effect::SetClickThrough { on: true }]);
        // 光标压在身上，穿透关闭。
        let fx = w.handle(Event::Cursor {
            pos: Point::new(200, 160),
            on_body: true,
        });
        assert_eq!(fx, vec![Effect::SetClickThrough { on: false }]);
        // 状态没变就不重复发。
        let fx = w.handle(Event::Cursor {
            pos: Point::new(201, 160),
            on_body: true,
        });
        assert!(fx.is_empty());
    }

    #[test]
    fn drag_moves_window_and_clamps_to_work() {
        let mut w = world();
        w.handle(Event::Cursor {
            pos: Point::new(200, 160),
            on_body: true,
        });
        let fx = w.handle(Event::DragStart {
            pos: Point::new(200, 160),
        });
        assert_eq!(fx[0], Effect::CaptureMouse { on: true });
        // 拖动期间就算光标报在透明处也保持可点。
        let fx = w.handle(Event::Cursor {
            pos: Point::new(90, 90),
            on_body: false,
        });
        assert!(fx.is_empty());
        w.handle(Event::DragDelta { dx: 100, dy: -500 });
        assert_eq!(w.pos, Point::new(200, 0));
        w.handle(Event::DragDelta { dx: 5000, dy: 5000 });
        assert_eq!(w.pos, Point::new(1920 - 192, 1040 - 192));
        let fx = w.handle(Event::DragEnd);
        assert_eq!(fx, vec![Effect::CaptureMouse { on: false }]);
        // 松手后带着新位置轮询，光标在透明处，穿透恢复。
        let fx = w.handle(Event::Cursor {
            pos: Point::new(5, 5),
            on_body: false,
        });
        assert_eq!(fx, vec![Effect::SetClickThrough { on: true }]);
    }

    #[test]
    fn unheld_drag_delta_is_ignored() {
        let mut w = world();
        assert!(w.handle(Event::DragDelta { dx: 50, dy: 50 }).is_empty());
        assert_eq!(w.pos, Point::new(100, 100));
        assert!(w.handle(Event::DragEnd).is_empty());
    }

    #[test]
    fn drag_start_keeps_click_through_state_in_step() {
        let mut w = world();
        w.handle(Event::Cursor {
            pos: Point::new(5, 5),
            on_body: false,
        });
        assert!(w.click_through());
        w.handle(Event::DragStart {
            pos: Point::new(5, 5),
        });
        // 拖动中光标报在透明处，不该再发一次穿透效果。
        assert!(
            w.handle(Event::Cursor {
                pos: Point::new(5, 5),
                on_body: false
            })
            .is_empty()
        );
        assert_eq!(
            w.handle(Event::Tick { now: MonoMs(1) }),
            vec![Effect::Present]
        );
        assert!(!w.click_through());
    }

    #[test]
    fn drag_delta_does_not_overflow() {
        let mut w = world();
        w.handle(Event::DragStart {
            pos: Point::new(200, 160),
        });
        w.handle(Event::DragDelta {
            dx: i32::MAX,
            dy: i32::MIN,
        });
        assert_eq!(w.pos, Point::new(1920 - 192, 0));
    }

    #[test]
    fn tick_waits_for_the_frame_interval() {
        let mut w = world();
        assert!(w.tick_due(None, MonoMs(0)));
        assert!(!w.tick_due(Some(MonoMs(10)), MonoMs(92)));
        assert!(w.tick_due(Some(MonoMs(10)), MonoMs(93)));
        // 眨眼期间帧间隔缩到 33。
        let mut now = 0;
        while !w.anim.is_blinking() {
            w.handle(Event::Tick { now: MonoMs(now) });
            now += 100;
        }
        assert!(!w.tick_due(Some(MonoMs(now)), MonoMs(now + 32)));
        assert!(w.tick_due(Some(MonoMs(now)), MonoMs(now + 33)));
    }

    #[test]
    fn head_center_follows_facing() {
        let mut w = world();
        w.handle(Event::Layout {
            size: Point::new(192, 192),
            work: Rect::new(0, 0, 1920, 1040),
            head_offset: Point::new(129, 69),
            scale: 1.0,
        });
        assert_eq!(w.head_center(), Point::new(229, 169));
        // 光标远在左边，猫转身朝左，头镜像到窗口的另一侧。
        w.handle(Event::Cursor {
            pos: Point::new(-500, 132),
            on_body: false,
        });
        assert_eq!(w.head_center(), Point::new(163, 169));
        // 光标落在画出来的头右边 60 像素：以画出来的头为基准，该转回朝右。
        w.handle(Event::Cursor {
            pos: Point::new(163 + 60, 169),
            on_body: false,
        });
        assert_eq!(w.head_center(), Point::new(229, 169));
    }

    #[test]
    fn tick_presents_and_wake_is_bounded() {
        let mut w = world();
        let fx = w.handle(Event::Tick { now: MonoMs(0) });
        assert_eq!(fx, vec![Effect::Present]);
        // 光标不在附近时，帧间隔 83 与轮询 80 取更早的 80。
        assert_eq!(w.ms_until_wake(MonoMs(0), MonoMs(0)), 80);
        w.handle(Event::Cursor {
            pos: Point::new(150, 150),
            on_body: false,
        });
        assert_eq!(w.ms_until_wake(MonoMs(0), MonoMs(0)), 16);
        // 快到帧点了就只睡到帧点，过了帧点立刻醒，不会退化成每毫秒醒一次。
        assert_eq!(w.ms_until_wake(MonoMs(0), MonoMs(70)), 13);
        assert_eq!(w.ms_until_wake(MonoMs(0), MonoMs(83)), 1);
        assert_eq!(w.ms_until_wake(MonoMs(0), MonoMs(90)), 1);
    }

    #[test]
    fn menu_quit_and_layout() {
        let mut w = world();
        let fx = w.handle(Event::Menu { item: MENU_QUIT });
        assert!(matches!(fx[1], Effect::Quit { code: 0 }));
        assert!(w.is_done());
        let mut w = world();
        w.handle(Event::Layout {
            size: Point::new(384, 384),
            work: Rect::new(0, 0, 300, 300),
            head_offset: Point::new(192, 96),
            scale: 1.0,
        });
        // 工作区比窗口小，贴左上角。
        assert_eq!(w.pos, Point::new(0, 0));
        assert_eq!(w.head_center(), Point::new(192, 96));
    }
}

#[cfg(test)]
mod perceive_tests {
    use super::*;
    use crate::{apps::Category, perceive::Lifecycle, time::UnixMs};

    struct Fixture;

    impl Fixture {
        fn world() -> World {
            World::new(
                Point::new(100, 100),
                Point::new(192, 192),
                Rect::new(0, 0, 1920, 1040),
                1,
            )
        }

        fn focus(w: &mut World, exe: &str, category: Category, ms: u64) -> Vec<Effect> {
            w.handle(Event::Focus {
                exe: exe.into(),
                title: String::new(),
                category,
                pid: 1,
                now: UnixMs(ms),
            })
        }

        fn observe(w: &mut World, ms: u64, idle_ms: u64) -> Vec<Effect> {
            w.handle(Event::Observe {
                now: UnixMs(ms),
                mono: MonoMs(ms),
                idle_ms,
            })
        }
    }

    #[test]
    fn focus_spans_become_usage_effects() {
        let mut w = Fixture::world();
        Fixture::focus(&mut w, "VS Code", Category::Work, 0);
        Fixture::observe(&mut w, 603_000, 0);
        assert!(w.take_usage_nothing());
        Fixture::focus(&mut w, "Chrome", Category::Media, 600_000);
        let effects = Fixture::observe(&mut w, 606_000, 0);
        let spans: Vec<_> = effects
            .iter()
            .filter_map(|e| match e {
                Effect::RecordUsage(span) => Some(span.clone()),
                _ => None,
            })
            .collect();
        assert_eq!(spans.len(), 1);
        assert_eq!(spans[0].app, "VS Code");
        assert_eq!(spans[0].duration_ms(), 600_000);
        assert_eq!(w.perception().focus.as_ref().unwrap().app, "Chrome");
    }

    #[test]
    fn lock_and_unlock_produce_signals() {
        let mut w = Fixture::world();
        w.handle(Event::Lifecycle {
            what: Lifecycle::Lock,
            now: UnixMs(1_000),
        });
        assert_eq!(w.perception().presence, crate::perceive::Presence::Locked);
        let signals = w.take_signals();
        assert!(
            signals
                .iter()
                .any(|s| matches!(s, Signal::Session(Lifecycle::Lock)))
        );
        assert!(w.take_signals().is_empty(), "信号取走就不重复");
    }

    #[test]
    fn input_pulse_fades_over_time() {
        let mut w = Fixture::world();
        w.handle(Event::Key);
        assert!(w.perception().activity > 0.0);
        // 真实节拍约 83 毫秒一次，走满三分钟后活跃度基本忘光。
        for i in 1..=2200u64 {
            Fixture::observe(&mut w, i * 83, 0);
        }
        assert!(
            w.perception().activity < 1e-6,
            "{:?}",
            w.perception().activity
        );
    }

    #[test]
    fn mouse_move_updates_cursor_speed() {
        let mut w = Fixture::world();
        w.handle(Event::Mouse {
            pos: Point::new(0, 0),
            kind: MouseKind::Move,
            now: MonoMs(0),
        });
        w.handle(Event::Mouse {
            pos: Point::new(100, 0),
            kind: MouseKind::Move,
            now: MonoMs(100),
        });
        assert!(w.perception().cursor_speed > 100.0);
        assert_eq!(w.perception().cursor, Some(Point::new(100, 0)));
    }

    #[test]
    fn quit_flushes_the_span_in_progress() {
        let mut w = Fixture::world();
        Fixture::focus(&mut w, "VS Code", Category::Work, 0);
        Fixture::observe(&mut w, 600_000, 0);
        let effects = w.handle(Event::Quit {
            reason: "test".into(),
        });
        assert!(
            effects.iter().any(|e| matches!(e,
                Effect::RecordUsage(span) if span.app == "VS Code" && span.duration_ms() == 600_000
            )),
            "{effects:?}"
        );
        assert!(matches!(effects.last(), Some(Effect::Quit { code: 0 })));
    }

    impl World {
        fn take_usage_nothing(&self) -> bool {
            self.perception().closed_is_empty()
        }
    }
}
