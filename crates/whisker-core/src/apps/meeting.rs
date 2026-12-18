//! 会议进行中窗口判定：基于进程名与窗口标题的纯内存规则，不区分大小写、零外部依赖。

/// 仅显示通用大厅、登录或设置页时的窗口标题（小写），不视为会议进行中。
const NON_MEETING_TITLES: &[&str] = &[
    "设置",
    "settings",
    "登录",
    "login",
    "sign in",
    "zoom workplace",
];

/// 显式会议标题关键词（小写），覆盖浏览器会议页与 IM 内嵌会议窗口。
const EXPLICIT_MEETING_KEYWORDS: &[&str] = &[
    "meet.google.com",
    "google meet",
    "zoom meeting",
    "zoom webinar",
    "腾讯会议",
    "飞书会议",
    "feishu meeting",
    "lark meeting",
    "钉钉会议",
    "teams meeting",
    "teams 会议",
    "webex meeting",
    "视频会议",
    "语音通话",
    "会议中",
];

/// 专属会议客户端进程名或显示名（小写）。
const DEDICATED_MEETING_APPS: &[&str] = &["wemeetapp.exe", "腾讯会议", "zoom.exe", "zoom"];

/// 专属会议客户端需在标题中命中至少一个关键词，才判定为会议进行中。
const DEDICATED_TITLE_HINTS: &[&str] = &["wemeet", "meeting", "webinar", "会议", "call", "通话"];

/// Microsoft Teams 进程名或显示名（小写）。
const TEAMS_APPS: &[&str] = &["teams.exe", "ms-teams.exe", "teams"];

/// Microsoft Teams 需在标题中命中至少一个关键词，避免普通文字聊天误判。
const TEAMS_TITLE_HINTS: &[&str] = &["meeting", "call", "会议", "通话"];

/// 根据应用路径/显示名与窗口标题判断该窗口是否处于明确的会议或通话进行中。
pub fn is_meeting_window(app: &str, title: &str) -> bool {
    let title = title.trim().to_lowercase();
    if title.is_empty() || NON_MEETING_TITLES.contains(&title.as_str()) {
        return false;
    }
    if EXPLICIT_MEETING_KEYWORDS.iter().any(|k| title.contains(k)) {
        return true;
    }
    let app_trimmed = app.trim();
    let app_name = app_trimmed
        .rsplit(['\\', '/'])
        .next()
        .unwrap_or(app_trimmed)
        .trim()
        .to_lowercase();
    if DEDICATED_MEETING_APPS.contains(&app_name.as_str()) {
        return DEDICATED_TITLE_HINTS.iter().any(|k| title.contains(k));
    }
    if TEAMS_APPS.contains(&app_name.as_str()) || title.contains("microsoft teams") {
        return TEAMS_TITLE_HINTS.iter().any(|k| title.contains(k));
    }
    false
}
