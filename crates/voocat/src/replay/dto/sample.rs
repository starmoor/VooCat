//! 脱敏 NDJSON 内置多场景示例生成器与示例文件写出函数。

use std::{
    fs::File,
    io::{self, BufWriter},
    path::Path,
};

use super::{
    FORMAT_VERSION, ReplayEvent, ReplayHeader, ReplaySnapshot, ReplayWindow, ReplayWriter,
};

/// 构造内置多场景（漫步/地形、拖拽、密码框隐私门控、番茄钟）脱敏示例录制内容。
pub fn sample_records() -> (ReplayHeader, Vec<ReplayEvent>) {
    let header = ReplayHeader {
        version: FORMAT_VERSION,
        seed: 20261218,
        pos: [800, 752],
        size: [192, 288],
        work: [0, 0, 1920, 1040],
        scale: 1.0,
        window_terrain: true,
        snapshot: Some(ReplaySnapshot {
            breed: Some("orange".into()),
            age_months: Some(12.0),
            hunger: Some(20.0),
            thirst: Some(20.0),
            fatigue: Some(15.0),
            happiness: Some(80.0),
        }),
    };
    let mut events = Vec::new();
    // 场景 1：桌面窗口地形 + 光标跟随 + 节拍推进
    events.push(ReplayEvent::Windows {
        windows: vec![
            ReplayWindow {
                id: 1001,
                pid: 4200,
                rect: [300, 420, 900, 520],
                minimized: false,
                cloaked: false,
                fullscreen: false,
            },
            ReplayWindow {
                id: 1002,
                pid: 4300,
                rect: [120, 120, 400, 300],
                minimized: false,
                cloaked: true,
                fullscreen: false,
            },
        ],
    });
    events.push(ReplayEvent::Tick { now_ms: 1_000 });
    events.push(ReplayEvent::Cursor {
        x: 860,
        y: 860,
        on_body: true,
    });
    for step in 1..=6u64 {
        events.push(ReplayEvent::Tick {
            now_ms: 1_000 + step * 100,
        });
    }

    // 场景 2：拖拽移动与松手落地
    events.push(ReplayEvent::DragStart { x: 860, y: 860 });
    events.push(ReplayEvent::DragMove { dx: -80, dy: -120 });
    events.push(ReplayEvent::Tick { now_ms: 1_700 });
    events.push(ReplayEvent::DragMove { dx: -40, dy: 40 });
    events.push(ReplayEvent::DragEnd);
    for step in 1..=6u64 {
        events.push(ReplayEvent::Tick {
            now_ms: 1_700 + step * 100,
        });
    }

    // 场景 3：密码框聚焦隐私捂眼门控
    events.push(ReplayEvent::PasswordFocus {
        active: true,
        now_ms: Some(2_400),
    });
    events.push(ReplayEvent::Tick { now_ms: 2_500 });
    events.push(ReplayEvent::Tick { now_ms: 2_800 });
    events.push(ReplayEvent::PasswordFocus {
        active: false,
        now_ms: Some(3_000),
    });
    events.push(ReplayEvent::Tick { now_ms: 3_200 });

    // 场景 4：番茄钟 1/1 专注静默 -> 休息伸懒腰 + 常驻提醒气泡 -> 确认收起 -> 停止
    events.push(ReplayEvent::Pomodoro {
        action: "start".into(),
        focus_mins: Some(1),
        break_mins: Some(1),
        now_ms: Some(3_300),
    });
    events.push(ReplayEvent::Tick { now_ms: 30_000 });
    events.push(ReplayEvent::Tick { now_ms: 63_300 });
    events.push(ReplayEvent::BubbleAck {
        now_ms: Some(64_000),
    });
    events.push(ReplayEvent::Pomodoro {
        action: "stop".into(),
        focus_mins: None,
        break_mins: None,
        now_ms: Some(65_000),
    });
    events.push(ReplayEvent::Tick { now_ms: 65_100 });
    (header, events)
}

/// 将内置脱敏多场景示例写入指定 NDJSON 文件，返回写入的事件条数。
pub fn write_sample_ndjson(path: &Path) -> io::Result<usize> {
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        std::fs::create_dir_all(parent)?;
    }
    let file = File::create(path)?;
    let mut writer = ReplayWriter::new(BufWriter::new(file));
    let (header, events) = sample_records();
    writer.write_header(&header)?;
    for event in &events {
        writer.write_event(event)?;
    }
    writer.flush()?;
    Ok(writer.event_count())
}
