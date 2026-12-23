//! 控制协议：命令行与实例之间的 JSON 行协议。请求与回复各一行，经 Platform 的控制通道走。
//! 请求形如 `{"cmd":"status"}`，回复一律带 `ok`，失败时带 `error`。
//! `sim-` 开头的命令是测试用的注入入口，往后的事件回放测试也从这里进。
//! 子模块导航：命令解析 `parse`、指令派发 `handle`、生理调试控制 `bio_debug`、截屏与抓帧 `capture`、地形快照导出 `terrain`、激光逗猫控制 `laser`、纸箱躲猫猫控制 `peek_box`、零食投喂控制 `treat`、毛线球互动控制 `yarn`、微天气控制 `weather`、环境互动控制 `env_act`、桌面猫窝与肉垫印控制 `nest_pawprints`、多猫小剧场控制 `peer_skit`、快捷倒计时与计步器控制 `timer_pedometer`、小水碗与便签全清控制 `water_bowl_todo`、番茄钟控制 `pomodoro`、测试注入与开箱模拟 `sim`。

use std::path::PathBuf;

use serde_json::{Value, json};
use whisker_core::{
    geom::Point,
    perceive::{Lifecycle, WindowInfo},
    stats::Action,
};
#[cfg(test)]
use whisker_core::{geom::Rect, time::MonoMs};

use super::App;

mod bio_debug;
mod capture;
mod env_act;
mod handle;
mod laser;
mod nest_pawprints;
mod parse;
mod peek_box;
mod peer_skit;
mod pomodoro;
mod sim;
mod terrain;
#[cfg(test)]
mod tests;
mod timer_pedometer;
mod treat;
mod water_bowl_todo;
mod weather;
mod yarn;
#[cfg(test)]
use capture::clip;
pub(super) use capture::rect_json;
use capture::{frame, shot};
use handle::feed_all;
pub(super) use handle::handle;
pub(super) use parse::parse;
use terrain::dump_terrain;

/// 主人一句话的上限。它会整句进提示词与聊天历史，太长会把后面每一轮都撑大。
pub(crate) const MAX_CHAT_CHARS: usize = 500;
/// 管道线程等不到主循环时替它回的话。未被认领的请求会经原子 CAS 作废跳过，只有已被主循环
/// 认领的请求才会跑完（见 `helpers::answer`）。命令行靠这句话区分超时与未收到。
pub(crate) const LOOP_NO_ANSWER: &str = "主循环超时未回应";

#[derive(Debug)]
pub(super) enum Control {
    Status,
    Stop {
        reason: String,
    },
    Shot {
        path: Option<PathBuf>,
        padding: i32,
    },
    /// 把窗口合成后的样子存成 PNG。截不到桌面时的替代验证手段。
    Frame {
        path: Option<PathBuf>,
    },
    /// 导出脱敏桌面地形快照（兼容 `sim-windows --file`）。
    DumpTerrain,
    /// 测试用：把轮询到的光标位置替换成给定值，持续 `secs` 秒。
    SimCursor {
        pos: Point,
        secs: u64,
    },
    /// 测试用：从当前光标处模拟一次左键拖动；`hold_ms > 0` 时保持悬空并在到期后补发 `DragEnd`。
    SimDrag {
        dx: i32,
        dy: i32,
        hold_ms: u64,
    },
    /// 测试用：撤销光标覆盖。
    SimRelease,
    /// 主人跟猫说一句话，由大模型回答。
    Chat {
        text: String,
    },
    /// 重新读提醒表。命令行改完提醒后调它。
    ReloadReminders,
    /// 稍后提醒当前活跃提醒。
    SnoozeReminder {
        minutes: u64,
    },
    /// 重新读设置与大模型配置。命令行改完设置后调它。
    ReloadSettings,
    /// 测试用：让猫说一句话（支持三档气泡）。
    SimSay {
        text: String,
        ms: u64,
        kind: whisker_core::behavior::SpeechKind,
    },
    /// 测试用：对猫做一件事，喂食、喝水、玩耍、摸头。
    SimAction {
        action: Action,
    },
    /// 测试用：注入前台窗口，`secs` 秒内真实前台不会把它冲掉。
    SimFocus {
        exe: String,
        title: String,
        secs: u64,
    },
    /// 测试用：把空闲时长替换成给定值，持续 `secs` 秒。
    SimIdle {
        ms: u64,
        secs: u64,
    },
    /// 测试用：替换时区偏移，把本地时间挪到别的时间段，`secs` 秒内有效。
    SimClock {
        offset_secs: i32,
        secs: u64,
    },
    /// 测试用：注入锁屏、解锁、远程连接或断开、睡眠、唤醒、开机。
    /// `ago_ms` 把事件的发生时刻往回拨，用来伪造离开了很久。
    SimSession {
        what: Lifecycle,
        ago_ms: u64,
    },
    /// 运行中的实例装了哪些 mod，没装上的附原因。
    ModList,
    /// 重新读 mods 目录。命令行改完 mod 后调它。
    ModReload,
    /// 测试用：调一个工具，走的是大模型调用工具的同一条路。猫自带的与 mod 登记的都能调。
    SimTool {
        name: String,
        args: Value,
    },
    /// 测试用：注入密码框焦点信号。
    SimPassword {
        on: bool,
    },
    /// 测试用：注入可见窗口列表（Z 序从前到后）；`None` 表示清除注入。
    SimWindows {
        windows: Option<Vec<WindowInfo>>,
    },
    /// 测试用：无视稳定门控发起 1 至 4 跳连续跳跃（`Some(0)` 跳向地面，`None` 自动挑选）。
    SimJump {
        target: Option<u64>,
    },
    /// 同伴猫通过控制管道发来的位置通知（也可用于本地测试与联调）。
    PeerPing {
        id: String,
        pos: Point,
        head: Point,
        facing_left: bool,
        secs: u64,
    },
    /// 测试用：启动或跳转到指定开箱幕次。
    SimOnboard {
        act: whisker_core::onboard::OnboardAct,
        replay: Option<bool>,
    },
    /// 测试用：向第三幕鱼形铭牌注入聚焦、打字、确认或跳过。
    SimText {
        text: Option<String>,
        confirm: bool,
        skip: bool,
        focus: bool,
    },
    /// 测试用：向第四幕呼叫喵星注入提交、先留着或跳过。
    SimCall {
        planet: Option<String>,
        key: String,
        base_url: String,
        model: String,
        keep: bool,
        skip: bool,
    },
    /// 测试用：强制触发单个微动作（绕过冷却与概率）。
    SimMicro {
        id: whisker_core::behavior::MicroId,
        variant: Option<u8>,
    },
    /// 番茄钟陪伴模式控制与查询。
    Pomodoro(pomodoro::PomodoroAction),
    /// 激光红点逗猫模式控制与状态查询。
    SimLaser(laser::LaserAction),
    /// 「钻纸箱躲猫猫」互动控制与状态查询。
    SimPeekBox(peek_box::PeekBoxAction),
    /// 小鱼干 / 猫条交互投喂控制与状态查询。
    SimTreat(treat::TreatAction),
    /// 可拨动桌面毛线球控制与状态查询。
    SimYarn(yarn::YarnAction),
    /// 桌面微天气氛围控制与状态查询。
    SimWeather(weather::WeatherAction),
    /// 窗台晒太阳与猫抓板解压环境互动控制与状态查询。
    SimEnv(env_act::EnvAction),
    /// 桌面猫窝小基地控制与状态查询。
    SimNest(nest_pawprints::NestAction),
    /// 触发「踩踩肉垫印」轻互动动画。
    SimPawprints,
    /// 多猫同屏互动小剧场控制与状态查询。
    SimSkit(peer_skit::SkitAction),
    /// 快捷喝水/歇眼倒计时控制与状态查询。
    SimTimer(timer_pedometer::TimerAction),
    /// 每日猫步计步器与窗顶跳跃里程碑查询。
    SimPedometer,
    /// 触发「桌面小水碗 / 一起喝水打卡」并返回状态快照。
    SimDrink,
    /// 触发「今日便签全清庆贺联动」并返回里程碑计数。
    SimTodoClear,
    /// 一键复位猫窝与小水碗桌面锚点到主工作区右下安全区。
    SimResetProps,
    /// 开关或切换桌面专注呼吸引导（`Some(true)` 开启、`Some(false)` 关闭、`None` 切换）。
    SimBreathe {
        enable: Option<bool>,
    },
    /// 控制桌面小花盆（摆出、收起、切换或浇水）。
    SimPlant(water_bowl_todo::PlantAction),
    /// 查询或离线预览专注里程碑彩蛋（`None` 只读查询，`Some(tier)` 触发预览）。
    SimMilestone {
        tier: Option<whisker_core::world::MilestoneEggTier>,
    },
    /// 只读查询「心情 × 性格」互动画像快照与原地演出位移锁状态。
    SimEngagement,
    /// Phase 2 T6 生理调试面板控制与四分区快照查询（仅内存生效，不落盘）。
    BioDebug(bio_debug::BioDebugControl),
}

pub(super) fn error(message: &str) -> Value {
    json!({ "ok": false, "error": message })
}
