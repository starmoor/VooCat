//! World：内核状态机。收 Event 出 Effect，单线程，不碰 OS。
//! R1 管四件事：窗口不跑出工作区、透明处点击穿透、拖动、呼吸眨眼与看向光标。

use crate::{
    anim::Anim,
    effect::Effect,
    event::Event,
    geom::{Point, Rect},
    logging::LogLevel,
    time::MonoMs,
};

/// 右键菜单的选项，顺序就是 `Event::Menu` 回传的下标。
pub const MENU_ITEMS: &[&str] = &["退出 VooCat"];

/// 呼吸动画的帧间隔，约 12 帧。静止时不必满帧。
const IDLE_FRAME_MS: u64 = 83;
/// 眨眼很快，期间提到约 30 帧。
const BLINK_FRAME_MS: u64 = 33;
/// 光标贴着猫时提高轮询频率，让它及时变得可点或者可穿透。
const NEAR_POLL_MS: u64 = 16;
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
    /// 可活动范围，通常是所在显示器的工作区。
    pub work: Rect,
    anim: Anim,
    head_offset: Point,
    cursor: Option<Point>,
    on_body: bool,
    click_through: bool,
    dragging: bool,
    quit: bool,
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
        };
        world.pos = world.clamped(pos);
        world
    }

    pub fn is_done(&self) -> bool {
        self.quit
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
        Point::new(
            self.pos.x + self.head_offset.x,
            self.pos.y + self.head_offset.y,
        )
    }

    /// 距离下一次需要醒来的毫秒数。动画帧与光标轮询取更早的那个。
    pub fn ms_until_wake(&self, last_tick: MonoMs, now: MonoMs) -> u64 {
        let frame = if self.anim.is_blinking() {
            BLINK_FRAME_MS
        } else {
            IDLE_FRAME_MS
        };
        let poll = if self.cursor_near() {
            NEAR_POLL_MS
        } else {
            FAR_POLL_MS
        };
        let next = MonoMs(last_tick.0 + frame.min(poll));
        next.0.saturating_sub(now.0).max(1)
    }

    pub fn pose(&self, now: MonoMs) -> crate::pose::Pose {
        self.anim.pose(now)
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
                vec![
                    Effect::CaptureMouse { on: true },
                    Effect::SetClickThrough { on: false },
                ]
            }
            Event::DragDelta { dx, dy } => {
                if !self.dragging {
                    return vec![];
                }
                self.pos = self.clamped(Point::new(self.pos.x + dx, self.pos.y + dy));
                vec![Effect::MoveWindow { pos: self.pos }]
            }
            Event::DragEnd => {
                // 不同步穿透：此刻手里的光标信息可能是拖动途中的旧值，
                // 下一次轮询带着新位置来时会重新同步，最多晚一个轮询间隔。
                self.dragging = false;
                vec![Effect::CaptureMouse { on: false }]
            }
            Event::Layout {
                size,
                work,
                head_offset,
            } => {
                self.size = Point::new(size.x.max(1), size.y.max(1));
                self.work = work;
                self.head_offset = head_offset;
                self.pos = self.clamped(self.pos);
                vec![Effect::MoveWindow { pos: self.pos }]
            }
            Event::MenuRequest => vec![Effect::ShowMenu],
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

    fn quit(&mut self, reason: &str) -> Vec<Effect> {
        self.quit = true;
        vec![
            Effect::Log {
                level: LogLevel::Info,
                target: "world".into(),
                message: format!("quit: {reason}"),
            },
            Effect::Quit { code: 0 },
        ]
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
        assert_eq!(w.ms_until_wake(MonoMs(0), MonoMs(20)), 1);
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
        });
        // 工作区比窗口小，贴左上角。
        assert_eq!(w.pos, Point::new(0, 0));
        assert_eq!(w.head_center(), Point::new(192, 96));
    }
}
