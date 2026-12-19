//! `sim-*` 与 `say` 控制命令：向运行中的实例注入光标、拖动、微动作、前台窗口、时间、会话与对话交互。
//! 子模块导航：窗口地形注入、跳跃与开箱交互命令见 `sim/world.rs`。

use std::io;

use serde_json::json;

use crate::cli::Opts;

use super::{call, finish};

mod world;
pub(super) use world::load_sim_windows_json;
#[cfg(test)]
pub(super) use world::read_bounded;
pub use world::{sim_call, sim_jump, sim_onboard, sim_text, sim_windows};

/// 测试用：把实例看到的光标位置替换成给定值。
pub fn sim_cursor(opts: &Opts, json: bool) -> io::Result<i32> {
    let x: i64 = opts
        .number("x")
        .map_err(crate::cli::usage)?
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "sim-cursor 需要 --x"))?;
    let y: i64 = opts
        .number("y")
        .map_err(crate::cli::usage)?
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "sim-cursor 需要 --y"))?;
    let secs: Option<u64> = opts.number("secs").map_err(crate::cli::usage)?;
    let mut request = json!({"cmd": "sim-cursor", "x": x, "y": y});
    if let Some(secs) = secs {
        request["secs"] = json!(secs);
    }
    finish(call(opts, request), json, |_| "已注入光标位置".to_string())
}

/// 测试用：模拟一次从当前光标处开始的左键拖动；传 `--hold-ms` 可保持悬空指定毫秒后再松手。
pub fn sim_drag(opts: &Opts, json: bool) -> io::Result<i32> {
    let dx: i64 = opts
        .number("dx")
        .map_err(crate::cli::usage)?
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "sim-drag 需要 --dx"))?;
    let dy: i64 = opts
        .number("dy")
        .map_err(crate::cli::usage)?
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "sim-drag 需要 --dy"))?;
    let hold_ms: Option<u64> = opts.number("hold-ms").map_err(crate::cli::usage)?;
    let mut req = json!({"cmd": "sim-drag", "dx": dx, "dy": dy});
    if let Some(ms) = hold_ms {
        if ms > 30_000 {
            return Err(crate::cli::usage("--hold-ms 不能超过 30000 毫秒".into()));
        }
        req["hold_ms"] = json!(ms);
    }
    finish(call(opts, req), json, |v| {
        if let Some(ms) = v["holding_ms"].as_u64() {
            format!(
                "拖动悬空中（{} ms 后松手），窗口在 {} {}",
                ms, v["x"], v["y"]
            )
        } else {
            format!("拖动完成，窗口现在在 {} {}", v["x"], v["y"])
        }
    })
}

/// 测试用：绕过冷却与概率强制触发单个微动作。
pub fn sim_micro(id: Option<&str>, opts: &Opts, json: bool) -> io::Result<i32> {
    let Some(raw) = id else {
        return Err(crate::cli::usage(
            "用法：voocat sim-micro <ear_twitch|scruff_struggle|held_curl|sneeze|stumble|tail_glance|dream_kick|keyboard_mash|groom_pause|ledge_dangle|head_tilt|slow_blink|paw_shake|ear_flatten|tail_wrap|nose_lick|back_ripple|loaf_tuck|whisker_splay|chirp_chatter|cheek_rub|tail_tip_flick|ear_swivel|paw_tuck_shift|chin_stretch|nose_twitch|shoulder_roll> [--variant N] [--id 实例]"
                .into(),
        ));
    };
    let Some(parsed) = whisker_core::behavior::MicroId::parse(raw) else {
        return Err(crate::cli::usage(format!("未知微动作 {raw}")));
    };
    let mut req = json!({"cmd": "sim-micro", "id": parsed.as_str()});
    if let Some(variant) = opts.number::<u8>("variant").map_err(crate::cli::usage)? {
        req["variant"] = json!(variant);
    }
    finish(call(opts, req), json, |v| {
        format!("已触发微动作 {}", v["micro"].as_str().unwrap_or("?"))
    })
}

/// 测试用：注入一次前台窗口切换。
pub fn sim_focus(opts: &Opts, json: bool) -> io::Result<i32> {
    let exe = opts
        .get("exe")
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "sim-focus 需要 --exe"))?;
    let mut request = json!({"cmd": "sim-focus", "exe": exe});
    if let Some(title) = opts.get("title") {
        request["title"] = json!(title);
    }
    // 时长写错了是用法错误，退出码该是 2，与 sim-cursor 一致。
    if let Some(secs) = opts.number::<u64>("secs").map_err(crate::cli::usage)? {
        request["secs"] = json!(secs);
    }
    finish(call(opts, request), json, |_| "已注入前台窗口".to_string())
}

/// 测试用：注入空闲时长。
pub fn sim_idle(opts: &Opts, json: bool) -> io::Result<i32> {
    // 值写错了是用法错误，退出码该是 2，与 sim-cursor 一致。
    let ms: u64 = opts
        .number("ms")
        .map_err(crate::cli::usage)?
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "sim-idle 需要 --ms"))?;
    let mut request = json!({"cmd": "sim-idle", "ms": ms});
    let secs: Option<u64> = opts.number("secs").map_err(crate::cli::usage)?;
    if let Some(secs) = secs {
        request["secs"] = json!(secs);
    }
    finish(call(opts, request), json, |_| "已注入空闲时长".to_string())
}

/// 测试用：把本地时间挪到别的时间段。
/// 数值写错了是用法错误，退出码该是 2，与 sim-cursor 一致。
pub fn sim_clock(opts: &Opts, json: bool) -> io::Result<i32> {
    let offset: i64 = opts
        .number("offset-secs")
        .map_err(crate::cli::usage)?
        .ok_or_else(|| {
            io::Error::new(io::ErrorKind::InvalidInput, "sim-clock 需要 --offset-secs")
        })?;
    let mut request = json!({"cmd": "sim-clock", "offset_secs": offset});
    if let Some(secs) = opts.number::<u64>("secs").map_err(crate::cli::usage)? {
        request["secs"] = json!(secs);
    }
    finish(call(opts, request), json, |_| "已挪动本地时间".to_string())
}

/// 测试用：注入锁屏等会话事件。
pub fn sim_session(opts: &Opts, json: bool) -> io::Result<i32> {
    let what = opts
        .get("what")
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "sim-session 需要 --what"))?;
    let mut request = json!({"cmd": "sim-session", "what": what});
    if let Some(ago) = opts.number::<u64>("ago-ms").map_err(crate::cli::usage)? {
        request["ago_ms"] = json!(ago);
    }
    finish(call(opts, request), json, |_| "已注入会话事件".to_string())
}

/// 测试用：让猫说一句话（支持 `--kind passive|interactive|ack`）。
pub fn sim_say(opts: &Opts, json: bool) -> io::Result<i32> {
    say(None, opts, json)
}

/// 控制面 `voocat say <text> [--kind passive|interactive|ack]`（亦支持 `--text`）。
pub fn say(positional_text: Option<&str>, opts: &Opts, json: bool) -> io::Result<i32> {
    let text = positional_text
        .or_else(|| opts.get("text"))
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "sim-say 需要 --text"))?;
    let mut request = json!({"cmd": "sim-say", "text": text});
    // 毫秒数写错了是用法错误，退出码该是 2，与 sim-cursor 一致。
    if let Some(ms) = opts.number::<u64>("ms").map_err(crate::cli::usage)? {
        request["ms"] = json!(ms);
    }
    if let Some(raw_kind) = opts.get("kind") {
        let Some(parsed) = whisker_core::behavior::SpeechKind::parse(raw_kind) else {
            return Err(crate::cli::usage(format!(
                "--kind 只能是 passive、interactive 或 ack：{raw_kind}"
            )));
        };
        let label = match parsed {
            whisker_core::behavior::SpeechKind::Passive => "passive",
            whisker_core::behavior::SpeechKind::Interactive => "interactive",
            whisker_core::behavior::SpeechKind::AckRequired => "ack",
        };
        request["kind"] = json!(label);
    }
    finish(call(opts, request), json, |_| "已让它说话".to_string())
}

/// 测试用：对猫做一件事。
pub fn sim_action(opts: &Opts, json: bool) -> io::Result<i32> {
    let what = opts
        .get("what")
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "sim-action 需要 --what"))?;
    finish(
        call(opts, json!({"cmd": "sim-action", "what": what})),
        json,
        |_| "已做这个动作".to_string(),
    )
}

/// 测试用：撤销光标注入。
pub fn sim_release(opts: &Opts, json: bool) -> io::Result<i32> {
    finish(call(opts, json!({"cmd": "sim-release"})), json, |_| {
        "已撤销光标注入".to_string()
    })
}

/// 测试用：注入密码框焦点信号。
pub fn sim_password(state: Option<&str>, opts: &Opts, json: bool) -> io::Result<i32> {
    let on = match state {
        Some("on") => true,
        Some("off") => false,
        _ => {
            return Err(crate::cli::usage(
                "用法：voocat sim-password on|off [--id 实例]".into(),
            ));
        }
    };
    finish(
        call(opts, json!({"cmd": "sim-password", "on": on})),
        json,
        |_| {
            if on {
                "已注入密码框聚焦".to_string()
            } else {
                "已取消密码框聚焦".to_string()
            }
        },
    )
}

/// 测试用：开关或查询激光红点逗猫模式。
pub fn sim_laser(action: Option<&str>, opts: &Opts, json: bool) -> io::Result<i32> {
    let verb = match action {
        Some("on") => "on",
        Some("off") => "off",
        Some("status") => "status",
        _ => {
            return Err(crate::cli::usage(
                "用法：voocat sim-laser on|off|status [--id 实例]".into(),
            ));
        }
    };
    finish(
        call(opts, json!({"cmd": "sim-laser", "action": verb})),
        json,
        |v| {
            let laser = &v["laser"];
            let active = laser["active"].as_bool().unwrap_or(false);
            let phase = laser["phase"].as_str().unwrap_or("inactive");
            let pounces = laser["pounce_count"].as_u64().unwrap_or(0);
            let hits = laser["hit_count"].as_u64().unwrap_or(0);
            let misses = laser["miss_count"].as_u64().unwrap_or(0);
            format!(
                "激光逗猫 {}（阶段 {}，扑击 {} 次：命中 {} / 扑空 {}）",
                if active { "开启" } else { "关闭" },
                phase,
                pounces,
                hits,
                misses
            )
        },
    )
}

/// 测试用：控制或查询「钻纸箱躲猫猫」互动状态机。
pub fn sim_peek_box(action: Option<&str>, opts: &Opts, json: bool) -> io::Result<i32> {
    let verb = match action {
        Some("start") => "start",
        Some("swat") => "swat",
        Some("pop") => "pop",
        Some("stop") => "stop",
        Some("status") => "status",
        _ => {
            return Err(crate::cli::usage(
                "用法：voocat sim-peek-box start|swat|pop|stop|status [--id 实例]".into(),
            ));
        }
    };
    finish(
        call(opts, json!({"cmd": "sim-peek-box", "action": verb})),
        json,
        |v| {
            let pb = &v["peek_box"];
            let active = pb["active"].as_bool().unwrap_or(false);
            let stage = pb["stage"].as_str().unwrap_or("inactive");
            let swats = pb["swat_count"].as_u64().unwrap_or(0);
            let rem = pb["remaining_ms"].as_u64().unwrap_or(0);
            format!(
                "纸箱躲猫猫 {}（阶段 {}，探爪 {} 次，剩余 {}ms）",
                if active { "进行中" } else { "未激活" },
                stage,
                swats,
                rem
            )
        },
    )
}

/// 测试用：投喂小鱼干/猫条或查询投喂状态。
pub fn sim_treat(action: Option<&str>, opts: &Opts, json: bool) -> io::Result<i32> {
    let verb = match action {
        Some("fish") => "fish",
        Some("tube") => "tube",
        Some("status") => "status",
        _ => {
            return Err(crate::cli::usage(
                "用法：voocat sim-treat fish|tube|status [--id 实例]".into(),
            ));
        }
    };
    finish(
        call(opts, json!({"cmd": "sim-treat", "action": verb})),
        json,
        |v| {
            let t = &v["treat"];
            let active = t["active"].as_bool().unwrap_or(false);
            let kind = t["kind"].as_str().unwrap_or("none");
            let rem = t["remaining_ms"].as_u64().unwrap_or(0);
            let fed = t["fed_count"].as_u64().unwrap_or(0);
            format!(
                "零食投喂 {}（种类 {}，剩余 {}ms，累计 {} 次）",
                if active { "进行中" } else { "空闲" },
                kind,
                rem,
                fed
            )
        },
    )
}

/// 测试用：控制或查询桌面可拨动毛线球状态机。
pub fn sim_yarn(action: Option<&str>, opts: &Opts, json: bool) -> io::Result<i32> {
    let verb = match action {
        Some("spawn") => "spawn",
        Some("flick") => "flick",
        Some("stop") => "stop",
        Some("status") => "status",
        _ => {
            return Err(crate::cli::usage(
                "用法：voocat sim-yarn spawn|flick|stop|status [--vx 速度] [--id 实例]".into(),
            ));
        }
    };
    let mut req = json!({"cmd": "sim-yarn", "action": verb});
    if verb == "flick"
        && let Some(raw_vx) = opts.get("vx")
    {
        let vx: f64 = raw_vx
            .parse()
            .map_err(|_| crate::cli::usage(format!("--vx 应为数字：{raw_vx}")))?;
        if !vx.is_finite() {
            return Err(crate::cli::usage(format!("--vx 应为有限数字：{raw_vx}")));
        }
        req["vx"] = json!(vx);
    }
    finish(call(opts, req), json, |v| {
        let y = &v["yarn"];
        let active = y["active"].as_bool().unwrap_or(false);
        let x = y["x"].as_f64().unwrap_or(0.0);
        let vx = y["vx"].as_f64().unwrap_or(0.0);
        let bats = y["bat_count"].as_u64().unwrap_or(0);
        let bounces = y["bounce_count"].as_u64().unwrap_or(0);
        format!(
            "桌面毛线球 {}（x={x:.0}，vx={vx:.0}，拍击 {bats} 次，反弹 {bounces} 次）",
            if active { "滚动中" } else { "未激活" }
        )
    })
}

/// 测试用：切换或查询桌面微天气氛围状态机。
pub fn sim_weather(action: Option<&str>, opts: &Opts, json: bool) -> io::Result<i32> {
    let verb = match action {
        Some("clear") => "clear",
        Some("sunbeam") => "sunbeam",
        Some("rain") => "rain",
        Some("snow") => "snow",
        Some("leaves") => "leaves",
        Some("status") => "status",
        _ => {
            return Err(crate::cli::usage(
                "用法：voocat sim-weather clear|sunbeam|rain|snow|leaves|status [--id 实例]".into(),
            ));
        }
    };
    finish(
        call(opts, json!({"cmd": "sim-weather", "action": verb})),
        json,
        |v| {
            let w = &v["weather"];
            let kind = w["kind"].as_str().unwrap_or("clear");
            let active = w["active"].as_bool().unwrap_or(false);
            let intensity = w["intensity"].as_f64().unwrap_or(0.0);
            let suppressed = w["suppressed"].as_bool().unwrap_or(false);
            format!(
                "桌面微天气 {kind}（{}，强度 {intensity:.2}{}）",
                if active { "显示中" } else { "静默" },
                if suppressed { "，门控压制" } else { "" }
            )
        },
    )
}

/// 测试用：控制或查询窗台晒太阳与猫抓板解压环境互动。
pub fn sim_env(action: Option<&str>, opts: &Opts, json: bool) -> io::Result<i32> {
    let verb = match action {
        Some("sunbath") => "sunbath",
        Some("scratch") => "scratch",
        Some("stop") => "stop",
        Some("status") => "status",
        _ => {
            return Err(crate::cli::usage(
                "用法：voocat sim-env sunbath|scratch|stop|status [--id 实例]".into(),
            ));
        }
    };
    finish(
        call(opts, json!({"cmd": "sim-env", "action": verb})),
        json,
        |v| {
            let e = &v["env"];
            let kind = e["kind"].as_str().unwrap_or("none");
            let rem = e["remaining_ms"].as_u64().unwrap_or(0);
            let sun = e["sunbath_sessions"].as_u64().unwrap_or(0);
            let scr = e["scratch_sessions"].as_u64().unwrap_or(0);
            format!("环境互动 {kind}（剩余 {rem}ms，累计晒太阳 {sun} 次 / 猫抓板 {scr} 次）")
        },
    )
}

/// 测试用：控制或查询桌面猫窝小基地状态机。
pub fn sim_nest(action: Option<&str>, opts: &Opts, json: bool) -> io::Result<i32> {
    let verb = match action {
        Some("place") => "place",
        Some("remove") => "remove",
        Some("nap") => "nap",
        Some("status") => "status",
        _ => {
            return Err(crate::cli::usage(
                "用法：voocat sim-nest place|remove|nap|status [--x N] [--id 实例]".into(),
            ));
        }
    };
    let mut req = json!({"cmd": "sim-nest", "action": verb});
    if verb == "place"
        && let Some(x) = opts.number::<i64>("x").map_err(crate::cli::usage)?
    {
        req["x"] = json!(x);
    }
    finish(call(opts, req), json, |v| {
        let n = &v["nest"];
        let placed = n["placed"].as_bool().unwrap_or(false);
        let x = n["anchor_x"].as_i64().unwrap_or(0);
        let occupied = n["occupied"].as_bool().unwrap_or(false);
        let cozy = n["cozy_progress"].as_f64().unwrap_or(0.0);
        format!(
            "桌面猫窝 {}（锚点 x={x}，{}，舒适度 {cozy:.2}）",
            if placed { "已摆放" } else { "未摆放" },
            if occupied {
                "在窝蜷睡中"
            } else {
                "空闲"
            }
        )
    })
}

/// 测试用：显式触发一次「踩踩肉垫印」轻互动动画。
pub fn sim_pawprints(opts: &Opts, json: bool) -> io::Result<i32> {
    finish(call(opts, json!({"cmd": "sim-pawprints"})), json, |v| {
        let p = &v["pawprints"];
        let active = p["active"].as_bool().unwrap_or(false);
        let progress = p["progress"].as_f64().unwrap_or(0.0);
        let count = p["trigger_count"].as_u64().unwrap_or(0);
        format!(
            "踩踩肉垫印 {}（进度 {progress:.2}，累计 {count} 次）",
            if active { "播放中" } else { "已静默" }
        )
    })
}

/// 测试用：触发或查询多猫同屏互动小剧场状态机。
pub fn sim_skit(action: Option<&str>, opts: &Opts, json: bool) -> io::Result<i32> {
    let verb = match action {
        Some("blink") => "blink",
        Some("yarn") => "yarn",
        Some("nuzzle") => "nuzzle",
        Some("status") => "status",
        _ => {
            return Err(crate::cli::usage(
                "用法：voocat sim-skit blink|yarn|nuzzle|status [--id 实例]".into(),
            ));
        }
    };
    finish(
        call(opts, json!({"cmd": "sim-skit", "action": verb})),
        json,
        |v| {
            let s = &v["skit"];
            let active = s["active"].as_bool().unwrap_or(false);
            let kind = s["kind"].as_str().unwrap_or("none");
            let partner = s["peer_id"].as_str().unwrap_or("-");
            let rem = s["remaining_ms"].as_u64().unwrap_or(0);
            let done = s["completed_count"].as_u64().unwrap_or(0);
            format!(
                "多猫小剧场 {}（剧本 {kind}，同伴 {partner}，剩余 {rem}ms，累计 {done} 次）",
                if active { "演出中" } else { "空闲" }
            )
        },
    )
}

/// 测试用：控制或查询快捷喝水/歇眼倒计时状态机。
pub fn sim_timer(
    action: Option<&str>,
    minutes_arg: Option<&str>,
    opts: &Opts,
    json: bool,
) -> io::Result<i32> {
    let req = match action {
        Some("start") => {
            let raw_mins = minutes_arg.ok_or_else(|| {
                crate::cli::usage(
                    "用法：voocat sim-timer start <分钟 1..=180> [--label 文案] [--id 实例]".into(),
                )
            })?;
            let mins: u16 = raw_mins
                .parse()
                .map_err(|_| crate::cli::usage(format!("分钟数应为 1..=180 整数：{raw_mins}")))?;
            if !(whisker_core::world::QUICK_TIMER_MIN_MINUTES
                ..=whisker_core::world::QUICK_TIMER_MAX_MINUTES)
                .contains(&mins)
            {
                return Err(crate::cli::usage(format!(
                    "分钟数必须在 1..=180 之间：{mins}"
                )));
            }
            let mut r = json!({"cmd": "sim-timer", "action": "start", "minutes": mins});
            if let Some(label) = opts.get("label") {
                r["label"] = json!(label);
            }
            r
        }
        Some("cancel") => json!({"cmd": "sim-timer", "action": "cancel"}),
        Some("status") => json!({"cmd": "sim-timer", "action": "status"}),
        _ => {
            return Err(crate::cli::usage(
                "用法：voocat sim-timer start <分钟> [--label 文案] | cancel | status [--id 实例]"
                    .into(),
            ));
        }
    };
    finish(call(opts, req), json, |v| {
        let t = &v["timer"];
        let active = t["active"].as_bool().unwrap_or(false);
        let rem = t["remaining_ms"].as_u64().unwrap_or(0);
        let label = t["label"].as_str().unwrap_or("");
        let done = t["completed_count"].as_u64().unwrap_or(0);
        format!(
            "快捷倒计时 {}（剩余 {}s，文案 {label:?}，累计完成 {done} 次）",
            if active { "计时中" } else { "空闲" },
            rem / 1000
        )
    })
}

/// 测试用：查询每日猫步计步器与窗顶跳跃里程碑快照。
pub fn sim_pedometer(opts: &Opts, json: bool) -> io::Result<i32> {
    finish(call(opts, json!({"cmd": "sim-pedometer"})), json, |v| {
        let p = &v["pedometer"];
        let steps = p["steps_today"].as_u64().unwrap_or(0);
        let jumps = p["window_jumps_today"].as_u64().unwrap_or(0);
        let dist = p["distance_px_today"].as_u64().unwrap_or(0);
        format!("今日猫步 {steps} 步（里程 {dist}px，跳上窗顶 {jumps} 次）")
    })
}
