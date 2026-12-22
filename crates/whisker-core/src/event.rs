//! 内核输入事件。平台层、IO 线程、mod、大模型的一切输入都归一成 Event，内核只吃这一种。

use crate::{
    apps::Category,
    geom::Point,
    perceive::{Lifecycle, MouseKind, WindowInfo},
    stats::Action,
    terrain::TrackedWindow,
    time::{MonoMs, UnixMs},
};

#[derive(Debug, Clone, PartialEq)]
pub enum Event {
    /// 节拍。动画与点击穿透靠它推进；若同 `mono` 下 `Observe` 尚未步进，也会调用 `step_actions` 推进一次行为。
    /// 同一 `mono` 下 `Observe` 应先于 `Tick` 送达，数值演化仅由 `Observe` 驱动。
    Tick {
        now: MonoMs,
    },
    /// 光标位置。`on_body` 表示它压在窗口里不透明的像素上，由持有画面的一方算好传进来。
    Cursor {
        pos: Point,
        on_body: bool,
    },
    /// 用户在猫身上按下左键。
    DragStart {
        pos: Point,
    },
    /// 拖动中窗口该跟着走的增量。
    DragDelta {
        dx: i32,
        dy: i32,
    },
    DragEnd,
    /// 用户短按轻戳猫身：`annoyed = false` 为温和摸头，`true` 为短时间连续狂点。
    Poke {
        annoyed: bool,
        now: MonoMs,
    },
    /// 布局变了：窗口尺寸、可活动范围、头部中心在窗口内的位置。
    Layout {
        size: Point,
        /// 所有显示器工作区的并集，猫可以在这范围里被拖来拖去。
        work: crate::geom::Rect,
        /// 每块显示器的工作区。地面线与夹取按窗口所在的那块算：各屏高度不同时按并集算，
        /// 猫在矮屏上会走到屏幕下沿外面。空表当作只有 `work` 这一块。
        areas: Vec<crate::geom::Rect>,
        head_offset: Point,
        /// 物理像素比逻辑像素，行为层的速度按它换算。
        scale: f32,
    },
    /// 用户要求弹出菜单。
    MenuRequest,
    /// 用户在菜单里选了第几项。`now` 是选中的那一刻：菜单开着的时候不走节拍，
    /// 内核手里最近的时刻可能是好几秒前。
    Menu {
        item: usize,
        now: MonoMs,
    },
    /// 立即退出（`voocat stop`、设置面板停止、系统关机、二次退出确认或 `SIGTERM`）。内核会先把进行中的焦点段落定，随 `RecordUsage` 交出来。
    Quit {
        reason: String,
    },
    /// 用户从托盘、右键菜单或关闭窗口请求退出：先播放约 1.35s 小木门离场演出；若已在退场中或开箱中则立即跳过。
    RequestQuit {
        reason: String,
        now: MonoMs,
    },
    /// 全局鼠标活动。`now` 是事件到达的单调时刻，算光标速度用。
    Mouse {
        pos: Point,
        kind: MouseKind,
        now: MonoMs,
    },
    /// 一次按键。只报有，不带键码。
    Key,
    /// 前台窗口换了。`exe` 是给人看的程序名，`category` 由调用方分好。
    /// 锁屏、远程断开、离开期间内核不起段，这时发进来等于没发。
    Focus {
        exe: String,
        title: String,
        category: Category,
        pid: u32,
        rect: Option<crate::geom::Rect>,
        now: UnixMs,
    },
    /// 每拍一次的现状：墙钟、单调时刻与系统报告的无输入时长。
    /// 感知状态机、数值与行为层都按它推进，行为层要挪窗口时回 `MoveWindow`。
    Observe {
        now: UnixMs,
        mono: MonoMs,
        idle_ms: u64,
        /// 本地时区偏移，秒。心思按本地时间判断早饭午饭。
        offset_secs: i32,
    },
    /// 运行时按启动或整点变化注入的本地小时（`0..=23`），用于昼夜节律轻度调制。
    /// 未注入时默认白天中性，不影响 `MonoMs` 单调计时与既有单测兼容性。
    LocalHour {
        hour: u8,
    },
    /// 换掉手动设的定时提醒。
    Reminders(Vec<crate::mind::Reminder>),
    /// 实例上次关掉到现在过了多久。猫把这段时间当成睡了一觉。
    CatchUp {
        elapsed_ms: u64,
    },
    /// 锁屏、解锁、远程连接或断开、睡眠、唤醒、开机。
    Lifecycle {
        what: Lifecycle,
        now: UnixMs,
    },
    /// 可见顶层窗口的快照（按 Z 序自顶向下）。
    Windows(Vec<WindowInfo>),
    /// 快通道单窗瞬时查询结果（100ms 随窗跟踪与跳跃飞行目标复核用）。
    WindowTracked {
        id: u64,
        state: Option<TrackedWindow>,
        now: MonoMs,
    },
    /// 输入设备此刻能不能读到。锁屏或远程桌面断开时读不到。
    InputAvailable(bool),
    /// 前台焦点是否落在密码框里。Windows 由 UI Automation 查控件属性，读不到时为 false。
    PasswordFocus {
        focused: bool,
        now: MonoMs,
    },
    /// 有人对猫做了一件事：喂食、喝水、玩耍、摸头。
    Action(Action),
    /// 让猫立刻做一个短动作。大模型与 mod 调它。`now` 与 `Menu` 同理，由发起的那一方给。
    Perform {
        behavior: crate::behavior::Behavior,
        now: MonoMs,
    },
    /// 同一桌面上其他活着实例的快照。
    Peers(Vec<PeerCat>),
    /// 同伴猫刚发起的可传染动作（打哈欠/伸懒腰），独立于 `PeerCat` 结构体以保持跨 crate 兼容。
    PeerAction {
        id: String,
        action: PeerAction,
        now: MonoMs,
    },
    /// 启动或重播首次开箱流程。
    OnboardStart {
        act: crate::onboard::OnboardAct,
        replay: bool,
        name: String,
        now: MonoMs,
    },
    /// 开箱流程中的交互输入（铭牌敲字、呼叫、跳过、测试跳幕）。
    OnboardInput {
        input: crate::onboard::OnboardInput,
    },
    /// 用户点击常驻提醒气泡上的确认按钮，立即收起当前气泡。
    BubbleAck,
    /// 番茄钟控制命令（开始、暂停、恢复、跳过、停止）。
    Pomodoro(crate::pomodoro::PomodoroCommand),
    /// 开关激光红点逗猫模式（`true` 开启，`false` 优雅退出）。
    LaserMode(bool),
    /// 「钻纸箱躲猫猫」互动控制命令。
    PeekBox(PeekBoxCommand),
    /// 投喂交互零食（小鱼干 / 猫条）。
    FeedTreat(TreatKind),
    /// 可拨动桌面毛线球控制命令。
    YarnBall(YarnCommand),
    /// 桌面微天气氛围切换（纯本地零联网）。
    Weather(WeatherKind),
    /// 显式触发「窗台晒太阳打盹」环境互动。
    Sunbath,
    /// 显式触发「猫抓板解压」环境互动。
    ScratchBreak,
    /// 立即安全停止当前晒太阳或猫抓板环境互动。
    StopEnvAct,
    /// 显式触发「踩踩肉垫印」轻互动动画（2.4s）。
    Pawprints,
    /// 在工作区指定 X 坐标（`None` 时默认工作区右下安全位）摆放桌面猫窝小基地。
    PlaceNest(Option<i32>),
    /// 收回桌面猫窝小基地。
    RemoveNest,
    /// 引导猫咪前往已摆放的猫窝并进入暖窝蜷睡态。
    NapInNest,
    /// 触发多猫同屏轻量小剧场互动（同步慢眨眼、轮流拨毛线球或互相蹭颊）。
    PeerSkit(PeerSkitKind),
    /// 启动快捷喝水/歇眼倒计时（分钟数在内核钳位至 `1..=180`）。
    StartQuickTimer {
        minutes: u16,
        label: String,
    },
    /// 取消当前快捷喝水/歇眼倒计时。
    CancelQuickTimer,
    /// 触发「桌面小水碗 / 一起喝水打卡」（ID-68）。
    DrinkTogether,
    /// 外部通知「今日便签已全部勾选完成」，触发轻快庆贺与里程碑计数（ID-71）。
    TodoAllCleared,
    /// 开关「桌面专注呼吸引导」（ID-76）：`Some(true)` 开启、`Some(false)` 关闭、`None` 切换。
    ToggleBreathingGuide {
        enable: Option<bool>,
    },
    /// 开关「桌面小花盆 / 每日浇水小绿芽」（ID-79）：`Some(true)` 摆出、`Some(false)` 收起、`None` 切换。
    TogglePlant {
        enable: Option<bool>,
    },
    /// 给桌面小花盆浇一次水（若尚未摆出则自动摆出并累加浇水次数，ID-79）。
    WaterPlant,
    /// 离线预览或调试直触指定专注里程碑彩蛋（ID-78）。
    PreviewMilestoneEgg {
        tier: MilestoneEggTier,
    },
    /// 开启「午间小憩 / 晚安仪式」定时收尾陪伴模式（ID-81）。
    StartWindDown {
        kind: WindDownKind,
        duration_ms: Option<u64>,
    },
    /// 取消或提前结束当前收尾仪式（ID-81）。
    CancelWindDown,
}

/// 定时收尾陪伴模式种类（ID-81）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum WindDownKind {
    /// 午间小憩（轻柔放松、短时闭眼养神）。
    MiddayNap,
    /// 晚安仪式（温柔收尾、慢步回猫窝蜷睡）。
    Goodnight,
}

impl WindDownKind {
    /// 稳定协议字符串标签（`midday_nap|goodnight`）。
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::MiddayNap => "midday_nap",
            Self::Goodnight => "goodnight",
        }
    }

    /// 中文菜单与日志展示名。
    pub const fn label(self) -> &'static str {
        match self {
            Self::MiddayNap => "午间小憩",
            Self::Goodnight => "晚安仪式",
        }
    }

    /// 从 CLI 或控制协议字符串解析收尾仪式种类。
    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "midday" | "nap" | "midday_nap" => Some(Self::MiddayNap),
            "goodnight" | "night" | "sleep" => Some(Self::Goodnight),
            _ => None,
        }
    }

    /// 温柔开场引导台词（<= 48 字）。
    pub const fn start_line(self) -> &'static str {
        match self {
            Self::MiddayNap => "午间小憩开始啦，本喵先去猫窝边打个盹，慢慢收尾吧~",
            Self::Goodnight => "晚安倒数开始啦，把没做完的先放一放，本喵陪你收尾~",
        }
    }

    /// 倒数结束、安静蜷睡时的温柔收尾台词（<= 48 字）。
    pub const fn finish_line(self) -> &'static str {
        match self {
            Self::MiddayNap => "小憩时间到，闭上眼歇一会儿，本喵就在窝里呼呼啦~",
            Self::Goodnight => "收尾完成，晚安啦，本喵蜷好被角陪你安心睡~",
        }
    }
}

/// 「钻纸箱躲猫猫」互动控制命令。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PeekBoxCommand {
    /// 开始钻进纸箱躲藏。
    Start,
    /// 在躲藏态下触发一次箱口探爪拍人。
    Swat,
    /// 立即触发惊喜蹦出并退场。
    Pop,
    /// 立即安全停止并退场纸箱。
    Stop,
}

/// 可投喂的交互零食种类（小鱼干 / 猫条）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TreatKind {
    /// 金黄小鱼干（酥脆咀嚼）。
    Fish,
    /// 奶黄猫条（凑近舔舐）。
    Tube,
}

impl TreatKind {
    /// 稳定协议字符串标签（`fish|tube`）。
    pub const fn as_str(self) -> &'static str {
        match self {
            TreatKind::Fish => "fish",
            TreatKind::Tube => "tube",
        }
    }
}

/// 可拨动桌面毛线球控制命令。
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum YarnCommand {
    /// 在猫身侧地面生成并轻推一个毛线球。
    Spawn,
    /// 以指定水平初速度（逻辑像素/秒，正右负左）拨动毛线球。
    Flick { vx: f32 },
    /// 立即安全收起毛线球。
    Stop,
}

/// 桌面微天气氛围种类（纯本地手工切换，零联网）。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum WeatherKind {
    /// 晴朗无氛围叠加。
    #[default]
    Clear,
    /// 暖阳斜照光束。
    Sunbeam,
    /// 细雨窗景。
    Rain,
    /// 轻柔飘雪。
    Snow,
    /// 秋风落叶。
    Leaves,
}

impl WeatherKind {
    /// 稳定协议字符串标签（`clear|sunbeam|rain|snow|leaves`）。
    pub const fn as_str(self) -> &'static str {
        match self {
            WeatherKind::Clear => "clear",
            WeatherKind::Sunbeam => "sunbeam",
            WeatherKind::Rain => "rain",
            WeatherKind::Snow => "snow",
            WeatherKind::Leaves => "leaves",
        }
    }

    /// 从命令行或控制协议字符串解析微天气种类。
    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "clear" => Some(WeatherKind::Clear),
            "sunbeam" => Some(WeatherKind::Sunbeam),
            "rain" => Some(WeatherKind::Rain),
            "snow" => Some(WeatherKind::Snow),
            "leaves" => Some(WeatherKind::Leaves),
            _ => None,
        }
    }
}

/// 可在同屏同伴猫之间传染或近距离触发的轻社交互动标记。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PeerAction {
    Yawn,
    Stretch,
    /// 近距离凑近轻嗅打招呼。
    Sniff,
    /// 近距离轻快追逐嬉戏。
    PlayChase,
    /// 近距离贴贴伴睡打盹。
    CuddleNap,
}

impl PeerAction {
    /// 若本机行为属于可传染或近距离社交动作，则返回对应枚举。
    pub fn from_behavior(behavior: crate::behavior::Behavior) -> Option<Self> {
        match behavior {
            crate::behavior::Behavior::Yawn => Some(Self::Yawn),
            crate::behavior::Behavior::Stretch => Some(Self::Stretch),
            crate::behavior::Behavior::Nuzzle => Some(Self::Sniff),
            crate::behavior::Behavior::ChasePeer => Some(Self::PlayChase),
            crate::behavior::Behavior::Sleep => Some(Self::CuddleNap),
            _ => None,
        }
    }

    /// 是否属于近距离多猫社交互动（适用更紧凑距离门控与独立社交冷却）。
    pub const fn is_close_social(self) -> bool {
        matches!(self, Self::Sniff | Self::PlayChase | Self::CuddleNap)
    }

    pub fn behavior(self) -> crate::behavior::Behavior {
        match self {
            Self::Yawn => crate::behavior::Behavior::Yawn,
            Self::Stretch => crate::behavior::Behavior::Stretch,
            Self::Sniff => crate::behavior::Behavior::Nuzzle,
            Self::PlayChase => crate::behavior::Behavior::ChasePeer,
            Self::CuddleNap => crate::behavior::Behavior::Sleep,
        }
    }
}

/// 同一桌面上的另一只猫，由运行时在场广播或管道通知送进内核。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PeerCat {
    pub id: String,
    /// 窗口左上角，物理像素。
    pub pos: Point,
    /// 头部中心在屏幕上的位置，物理像素。
    pub head: Point,
    pub facing_left: bool,
    /// 同伴猫当前是否正在睡觉（用于伴睡不打扰）。
    pub sleeping: bool,
}

/// 多猫同屏轻量小剧场种类（ID-61）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PeerSkitKind {
    /// 同步慢眨眼示好：近距对望轻眨眼 + 微幅开心值提升。
    SyncSlowBlink,
    /// 轮流拨同一颗毛线球：朝向同伴轻拍玩耍 + 轻快气泡。
    ShareYarn,
    /// 互相蹭颊贴贴：触发 `CheekRub` 微动作 + 亲密呼噜反馈。
    CheekNuzzle,
}

impl PeerSkitKind {
    /// 稳定协议字符串标签（`blink|yarn|nuzzle`）。
    pub const fn as_str(self) -> &'static str {
        match self {
            PeerSkitKind::SyncSlowBlink => "blink",
            PeerSkitKind::ShareYarn => "yarn",
            PeerSkitKind::CheekNuzzle => "nuzzle",
        }
    }

    /// 从命令行或控制协议字符串解析小剧场种类。
    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "blink" | "sync_slow_blink" => Some(PeerSkitKind::SyncSlowBlink),
            "yarn" | "share_yarn" => Some(PeerSkitKind::ShareYarn),
            "nuzzle" | "cheek_nuzzle" => Some(PeerSkitKind::CheekNuzzle),
            _ => None,
        }
    }
}

/// 五档陪伴高光里程碑彩蛋（ID-78）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MilestoneEggTier {
    /// 专注达人（番茄钟完成轮次达标）。
    FocusChampion,
    /// 补水小能手（一起喝水打卡达标）。
    HydrationHero,
    /// 便签清扫王（今日便签全清达标）。
    TodoSweeper,
    /// 桌面漫步王（今日猫步计步达标）。
    PedometerWalker,
    /// 绿植小园丁（桌面小花盆浇水达标）。
    GreenThumb,
}

impl MilestoneEggTier {
    /// 全部五档固定遍历顺序。
    pub const ALL: [Self; 5] = [
        Self::FocusChampion,
        Self::HydrationHero,
        Self::TodoSweeper,
        Self::PedometerWalker,
        Self::GreenThumb,
    ];

    /// 对应位掩码位。
    pub const fn bit(self) -> u8 {
        match self {
            Self::FocusChampion => 1 << 0,
            Self::HydrationHero => 1 << 1,
            Self::TodoSweeper => 1 << 2,
            Self::PedometerWalker => 1 << 3,
            Self::GreenThumb => 1 << 4,
        }
    }

    /// 稳定协议字符串标签（`focus|hydration|todo|pedometer|plant`）。
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::FocusChampion => "focus",
            Self::HydrationHero => "hydration",
            Self::TodoSweeper => "todo",
            Self::PedometerWalker => "pedometer",
            Self::GreenThumb => "plant",
        }
    }

    /// 从 CLI 或控制协议字符串解析彩蛋档位。
    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "focus" => Some(Self::FocusChampion),
            "hydration" => Some(Self::HydrationHero),
            "todo" => Some(Self::TodoSweeper),
            "pedometer" => Some(Self::PedometerWalker),
            "plant" => Some(Self::GreenThumb),
            _ => None,
        }
    }

    /// 中文称号。
    pub const fn title(self) -> &'static str {
        match self {
            Self::FocusChampion => "专注达人",
            Self::HydrationHero => "补水小能手",
            Self::TodoSweeper => "便签清扫王",
            Self::PedometerWalker => "桌面漫步王",
            Self::GreenThumb => "绿植小园丁",
        }
    }

    /// 猫咪专属解锁小口头禅（克制短句，<= 48 字）。
    pub const fn catchphrase(self) -> &'static str {
        match self {
            Self::FocusChampion => "专注达人认证！本喵偷偷给你竖大拇指，歇会儿揉揉眼~",
            Self::HydrationHero => "补水小能手上线！咕嘟咕嘟喝够三杯，尾巴都翘起来啦~",
            Self::TodoSweeper => "便签清扫王！清单空空如也，本喵批准你原地伸大懒腰~",
            Self::PedometerWalker => "桌面漫步王达成！本喵今天巡逻屏幕一整圈，脚垫都热乎啦~",
            Self::GreenThumb => "绿植小园丁！小绿芽喝饱水摇摇晃晃，比猫草还精神~",
        }
    }

    /// 对应轻庆祝微动作提示。
    pub const fn micro_action(self) -> MilestoneMicroAction {
        match self {
            Self::FocusChampion => MilestoneMicroAction::SlowBlink,
            Self::HydrationHero => MilestoneMicroAction::TailSwish,
            Self::TodoSweeper => MilestoneMicroAction::Stretch,
            Self::PedometerWalker => MilestoneMicroAction::Hop,
            Self::GreenThumb => MilestoneMicroAction::EarWiggle,
        }
    }
}

/// 里程碑彩蛋解锁时的轻庆祝微动作种类（ID-78）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MilestoneMicroAction {
    /// 温柔慢眨眼致意。
    SlowBlink,
    /// 开心轻摇尾巴。
    TailSwish,
    /// 原地舒展伸懒腰。
    Stretch,
    /// 轻快原地小跳。
    Hop,
    /// 竖起耳朵轻晃示好。
    EarWiggle,
}

impl MilestoneMicroAction {
    /// 稳定协议字符串标签（`slow_blink|tail_swish|stretch|hop|ear_wiggle`）。
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::SlowBlink => "slow_blink",
            Self::TailSwish => "tail_swish",
            Self::Stretch => "stretch",
            Self::Hop => "hop",
            Self::EarWiggle => "ear_wiggle",
        }
    }
}
