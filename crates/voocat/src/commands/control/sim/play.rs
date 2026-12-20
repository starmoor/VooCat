//! 桌面氛围、环境互动、猫窝、小剧场、快捷倒计时与猫步计步器 `sim-*` 控制命令。

use std::io;

use serde_json::json;

use crate::cli::Opts;

use super::super::{call, finish};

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

/// 测试用：触发「桌面小水碗 / 一起喝水打卡」并回显水碗状态与今日次数。
pub fn sim_drink(opts: &Opts, json: bool) -> io::Result<i32> {
    finish(call(opts, json!({"cmd": "sim-drink"})), json, |v| {
        let w = &v["water_bowl"];
        let active = w["active"].as_bool().unwrap_or(false);
        let phase = w["phase"].as_str().unwrap_or("hidden");
        let today = w["drinks_today"].as_u64().unwrap_or(0);
        let total = w["drink_checkins"].as_u64().unwrap_or(0);
        format!(
            "小水碗 {}（阶段 {phase}，今日 {today} 次，累计打卡 {total} 次）",
            if active { "打卡中" } else { "待命/静默" }
        )
    })
}

/// 测试用：触发「今日便签全清庆贺联动」并回显里程碑计数。
pub fn sim_todo_clear(opts: &Opts, json: bool) -> io::Result<i32> {
    finish(call(opts, json!({"cmd": "sim-todo-clear"})), json, |v| {
        let m = &v["milestones"];
        let clears = m["todo_clears"].as_u64().unwrap_or(0);
        let drinks = m["drink_checkins"].as_u64().unwrap_or(0);
        format!("便签全清庆贺已触发（累计全清 {clears} 次，喝水打卡 {drinks} 次）")
    })
}

/// 测试用：一键复位猫窝与小水碗桌面锚点到当前主工作区右下安全区。
pub fn sim_reset_props(opts: &Opts, json: bool) -> io::Result<i32> {
    finish(call(opts, json!({"cmd": "sim-reset-props"})), json, |v| {
        let a = &v["anchors"];
        let nx = a["nest_anchor_x"].as_i64().unwrap_or(0);
        let bx = a["water_bowl_x"].as_i64().unwrap_or(0);
        let by = a["water_bowl_y"].as_i64().unwrap_or(0);
        format!("已复位道具锚点（猫窝 x={nx}，小水碗 ({bx}, {by})）")
    })
}

/// 测试用：开关或切换「桌面专注呼吸引导」（4-4-4-4 方块呼吸），支持 `--on` / `--off` 与 `--json`。
pub fn sim_breathe(opts: &Opts, json: bool) -> io::Result<i32> {
    let on = opts.has("on");
    let off = opts.has("off");
    if on && off {
        return Err(crate::cli::usage("--on 与 --off 不能同时指定".into()));
    }
    let mut req = json!({"cmd": "sim-breathe"});
    if on {
        req["enable"] = json!(true);
    } else if off {
        req["enable"] = json!(false);
    }
    finish(call(opts, req), json, |v| {
        let b = &v["breathing"];
        let active = b["active"].as_bool().unwrap_or(false);
        let phase = b["phase"].as_str().unwrap_or("inhale");
        let rem = b["remaining_secs"].as_u64().unwrap_or(0);
        let cycle = b["cycle"].as_u64().unwrap_or(0);
        let total = b["total_cycles"].as_u64().unwrap_or(0);
        if active {
            format!("呼吸引导进行中（阶段 {phase}，第 {cycle}/{total} 轮，剩余 {rem}s）")
        } else {
            "呼吸引导已关闭".to_string()
        }
    })
}

/// 测试用：控制桌面小花盆（摆出/收起/切换/浇水），支持 `--on` / `--off` / `--water` 与 `--json`。
pub fn sim_plant(opts: &Opts, json: bool) -> io::Result<i32> {
    let on = opts.has("on");
    let off = opts.has("off");
    let water = opts.has("water");
    if on && off {
        return Err(crate::cli::usage("--on 与 --off 不能同时指定".into()));
    }
    if off && water {
        return Err(crate::cli::usage("--off 与 --water 不能同时指定".into()));
    }
    let mut req = json!({"cmd": "sim-plant"});
    if water {
        req["action"] = json!("water");
    } else if on {
        req["action"] = json!("on");
    } else if off {
        req["action"] = json!("off");
    }
    finish(call(opts, req), json, |v| {
        let p = &v["plant"];
        let active = p["active"].as_bool().unwrap_or(false);
        let stage = p["stage"].as_str().unwrap_or("seedling");
        let waterings = p["waterings"].as_u64().unwrap_or(0);
        format!(
            "桌面小花盆 {}（阶段 {stage}，累计浇水 {waterings} 次）",
            if active { "展示中" } else { "已收起" }
        )
    })
}

/// 测试用：查询或离线预览专注里程碑彩蛋，支持 `--tier <focus|hydration|todo|pedometer|plant>` 与 `--json`。
pub fn sim_milestone(opts: &Opts, json: bool) -> io::Result<i32> {
    let mut req = json!({"cmd": "sim-milestone"});
    if let Some(raw_tier) = opts.get("tier") {
        let tier = whisker_core::world::MilestoneEggTier::parse(raw_tier).ok_or_else(|| {
            crate::cli::usage(format!(
                "不认识的 --tier：{raw_tier}（可选 focus|hydration|todo|pedometer|plant）"
            ))
        })?;
        req["tier"] = json!(tier.as_str());
    }
    finish(call(opts, req), json, |v| {
        let m = &v["milestone_egg"];
        let count = m["unlocked_count"].as_u64().unwrap_or(0);
        let total = m["total_tiers"].as_u64().unwrap_or(5);
        let last = m["last_title"].as_str().unwrap_or("无");
        let phrase = m["last_catchphrase"].as_str().unwrap_or("");
        if phrase.is_empty() {
            format!("专注里程碑彩蛋（已解锁 {count}/{total}，最近：{last}）")
        } else {
            format!("专注里程碑彩蛋（已解锁 {count}/{total}，最近：{last}：「{phrase}」）")
        }
    })
}

/// 测试用：只读查询「心情 × 性格」互动画像快照与原地演出位移锁状态。
pub fn sim_engagement(opts: &Opts, json: bool) -> io::Result<i32> {
    finish(call(opts, json!({"cmd": "sim-engagement"})), json, |v| {
        let e = &v["engagement"];
        let will = e["engagement_willingness"].as_f64().unwrap_or(0.0);
        let play = e["playfulness"].as_f64().unwrap_or(0.0);
        let mood = e["mood_score"].as_f64().unwrap_or(0.0);
        let hand = e["hand_play_reaction"].as_str().unwrap_or("none");
        let locked = v["has_stationary_activity_lock"].as_bool().unwrap_or(false);
        format!(
            "互动画像：意愿 {will:.2} / 顽皮 {play:.2} / 心情 {mood:.2}，逗猫 {hand}，原地锁 {}",
            if locked { "开" } else { "关" }
        )
    })
}
