//! 脱敏 NDJSON 事件录制格式 DTO、受限写出器与内置多场景示例生成器。

use std::{
    fs::File,
    io::{self, BufWriter, Write},
    path::Path,
};

use serde::{Deserialize, Serialize};

/// 当前录制格式版本号。
pub const FORMAT_VERSION: u32 = 1;
/// 单行最大字节数（64 KiB），防止畸形大行 OOM。
pub const MAX_LINE_BYTES: usize = 64 * 1024;
/// 单文件最大事件条数上限，防止异常大文件 OOM。
pub const MAX_EVENTS: usize = 100_000;

fn default_scale() -> f32 {
    1.0
}

fn default_true() -> bool {
    true
}

fn default_pid() -> u32 {
    1
}

/// 可选的初始存档摘要（不含任何敏感信息）。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ReplaySnapshot {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub breed: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub age_months: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hunger: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thirst: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fatigue: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub happiness: Option<f32>,
}

/// NDJSON 首行头信息。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ReplayHeader {
    pub version: u32,
    pub seed: u64,
    pub pos: [i32; 2],
    pub size: [i32; 2],
    pub work: [i32; 4],
    #[serde(default = "default_scale")]
    pub scale: f32,
    #[serde(default = "default_true")]
    pub window_terrain: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub snapshot: Option<ReplaySnapshot>,
}

/// 脱敏可见窗口几何条目：严禁携带原始窗口标题或可执行文件路径。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct ReplayWindow {
    pub id: u64,
    #[serde(default = "default_pid")]
    pub pid: u32,
    pub rect: [i32; 4],
    #[serde(default)]
    pub minimized: bool,
    #[serde(default)]
    pub cloaked: bool,
    #[serde(default)]
    pub fullscreen: bool,
}

/// 单条脱敏回放事件。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ReplayEvent {
    Tick {
        now_ms: u64,
    },
    Cursor {
        x: i32,
        y: i32,
        on_body: bool,
    },
    DragStart {
        x: i32,
        y: i32,
    },
    DragMove {
        dx: i32,
        dy: i32,
    },
    DragEnd,
    PasswordFocus {
        active: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        now_ms: Option<u64>,
    },
    Layout {
        work: [i32; 4],
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        areas: Vec<[i32; 4]>,
        #[serde(default = "default_scale")]
        scale: f32,
    },
    Windows {
        windows: Vec<ReplayWindow>,
    },
    Menu {
        index: usize,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        now_ms: Option<u64>,
    },
    BubbleAck {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        now_ms: Option<u64>,
    },
    Pomodoro {
        action: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        focus_mins: Option<u16>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        break_mins: Option<u16>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        now_ms: Option<u64>,
    },
}

/// NDJSON 顶层记录（首行为 `header`，后续每行为 `event`）。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ReplayRecord {
    Header(ReplayHeader),
    Event(ReplayEvent),
}

/// 受单行字节上限与总事件数上限保护的 NDJSON 录制写出器。
pub struct ReplayWriter<W: Write> {
    writer: W,
    header_written: bool,
    events: usize,
}

impl<W: Write> ReplayWriter<W> {
    pub fn new(writer: W) -> Self {
        Self {
            writer,
            header_written: false,
            events: 0,
        }
    }

    pub fn write_header(&mut self, header: &ReplayHeader) -> io::Result<()> {
        if self.header_written {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "NDJSON header 只能写入一次",
            ));
        }
        self.write_line(&ReplayRecord::Header(header.clone()))?;
        self.header_written = true;
        Ok(())
    }

    pub fn write_event(&mut self, event: &ReplayEvent) -> io::Result<()> {
        if !self.header_written {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "写入事件前必须先写入 header",
            ));
        }
        if self.events >= MAX_EVENTS {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                format!("事件总数超过上限 {MAX_EVENTS}"),
            ));
        }
        self.write_line(&ReplayRecord::Event(event.clone()))?;
        self.events += 1;
        Ok(())
    }

    pub fn flush(&mut self) -> io::Result<()> {
        self.writer.flush()
    }

    pub fn event_count(&self) -> usize {
        self.events
    }

    fn write_line(&mut self, record: &ReplayRecord) -> io::Result<()> {
        let line = serde_json::to_string(record).map_err(io::Error::other)?;
        if line.len() + 1 > MAX_LINE_BYTES {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                format!("单行 JSON 超过 {MAX_LINE_BYTES} 字节上限"),
            ));
        }
        self.writer.write_all(line.as_bytes())?;
        self.writer.write_all(b"\n")
    }
}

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
