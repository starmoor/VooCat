//! 软件分类：可执行文件名与窗口标题到类目的规则表。只认进程名和标题关键词，不做猜测。
//! 浏览器类先按进程名认出来，再看标题细分到视频、阅读、通讯，分不出来就留在浏览器。
//! 子模块导航：进程名分类规则表 `table`、会议进行中窗口判定 `meeting`。

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Category {
    /// 写代码、写文档、开会以外的正经工作。
    Work,
    /// 没细分出来的浏览器页面。
    Browser,
    /// 聊天与邮件。
    Comms,
    /// 视频与音乐。
    Media,
    Game,
    /// 查资料、读文档、逛社区。
    Reading,
    /// 资源管理器、设置、输入法这类系统自带的东西。
    System,
    Other,
}

impl Category {
    /// 中文名，给气泡与日志用。
    pub fn label(self) -> &'static str {
        match self {
            Category::Work => "工作",
            Category::Browser => "浏览网页",
            Category::Comms => "聊天",
            Category::Media => "看视频听歌",
            Category::Game => "玩游戏",
            Category::Reading => "查资料",
            Category::System => "系统",
            Category::Other => "其他",
        }
    }

    /// 从标签还原类目，给使用记录读回时用。
    pub fn from_label(label: &str) -> Option<Category> {
        [
            Category::Work,
            Category::Browser,
            Category::Comms,
            Category::Media,
            Category::Game,
            Category::Reading,
            Category::System,
            Category::Other,
        ]
        .into_iter()
        .find(|c| c.label() == label)
    }

    /// 算不算在工作。工作会话的识别只看它。
    pub fn is_work(self) -> bool {
        matches!(self, Category::Work | Category::Reading | Category::Comms)
    }
}

/// 一次分类的结果。
mod meeting;
mod table;

pub use meeting::is_meeting_window;
use table::RULES;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppInfo {
    /// 给人看的名字。规则表没有的就是去掉扩展名的进程名。
    pub name: String,
    pub category: Category,
}

/// 按进程路径与窗口标题分类。路径只取最后一段，不分大小写。
pub fn classify(process_path: &str, title: &str) -> AppInfo {
    let exe = process_path
        .rsplit(['\\', '/'])
        .next()
        .unwrap_or(process_path)
        .to_ascii_lowercase();
    let known = RULES.iter().find(|r| r.exe == exe);
    let (name, category) = match known {
        Some(rule) => (rule.name.to_string(), rule.category),
        None => {
            let stem = exe.strip_suffix(".exe").unwrap_or(&exe);
            let name = if stem.is_empty() {
                "未知程序".to_string()
            } else {
                stem.to_string()
            };
            (name, Category::Other)
        }
    };
    // 浏览器与未知程序都看一眼标题，标题往往比进程名更能说明在干什么。
    let category = if matches!(category, Category::Browser | Category::Other) {
        refine_by_title(title).unwrap_or(category)
    } else {
        category
    };
    AppInfo { name, category }
}

/// 标题里出现这些关键词就归到对应类目。先匹配到的先算。
/// 站点名是强信号，排在泛泛的词前面：视频站上的游戏解说归看视频，不归玩游戏。
fn refine_by_title(title: &str) -> Option<Category> {
    let lower = title.to_lowercase();
    const VIDEO: &[&str] = &[
        "bilibili",
        "哔哩哔哩",
        "youtube",
        "yout-ube",
        "优酷",
        "youku",
        "爱奇艺",
        "iqiyi",
        "腾讯视频",
        "v.qq.com",
        "netflix",
        "抖音",
        "douyin",
        "kuaishou",
        "快手",
        "mango.tv",
        "twitch",
        "acfun",
    ];
    const COMMS: &[&str] = &[
        "mail.qq.com",
        "邮箱",
        "gmail",
        "outlook",
        "web whatsapp",
        "web.telegram",
        "discord",
        "slack",
        "飞书",
        "钉钉",
        "腾讯会议",
        "meeting",
    ];
    const READING: &[&str] = &[
        "github",
        "gitlab",
        "stackoverflow",
        "stack overflow",
        "csdn",
        "掘金",
        "知乎",
        "zhihu",
        "developer",
        "documentation",
        "docs",
        "文档",
        "mdn",
        "wikipedia",
        "维基百科",
        "rss",
        "reader",
        "阅读",
        "pdf",
    ];
    const WORK: &[&str] = &[
        "figma",
        "notion",
        "飞书文档",
        "语雀",
        "yuque",
        "jira",
        "confluence",
        "linear",
        "trello",
        "codex",
        "chatgpt",
        "claude",
        "gemini",
        "chat.openai",
        "cursor",
        "codesandbox",
        "codepen",
        "leetcode",
        "力扣",
    ];
    const GAME: &[&str] = &["游戏", "game", "4399", "7k7k", "小游戏"];
    if VIDEO.iter().any(|k| lower.contains(k)) {
        return Some(Category::Media);
    }
    if GAME.iter().any(|k| lower.contains(k)) {
        return Some(Category::Game);
    }
    if COMMS.iter().any(|k| lower.contains(k)) {
        return Some(Category::Comms);
    }
    if READING.iter().any(|k| lower.contains(k)) {
        return Some(Category::Reading);
    }
    WORK.iter()
        .any(|k| lower.contains(k))
        .then_some(Category::Work)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn known_exe_any_case() {
        assert_eq!(
            classify(
                r"C:\Users\nate\AppData\Local\Programs\Microsoft VS Code\Code.EXE",
                "main.rs - voocat"
            ),
            AppInfo {
                name: "VS Code".into(),
                category: Category::Work
            }
        );
        assert_eq!(classify("WeChat.exe", "微信").category, Category::Comms);
        // Outlook 是邮件客户端，与标题规则里的 outlook 同归聊天，网页版桌面版才一致。
        assert_eq!(classify("outlook.exe", "收件箱").category, Category::Comms);
    }

    #[test]
    fn browser_refined_by_title() {
        assert_eq!(
            classify("chrome.exe", "猫咪视频 - 哔哩哔哩").category,
            Category::Media
        );
        assert_eq!(
            classify("msedge.exe", "rust - How to... - Stack Overflow").category,
            Category::Reading
        );
        assert_eq!(
            classify("chrome.exe", "GitHub - voocat").category,
            Category::Reading
        );
        assert_eq!(
            classify("firefox.exe", "Inbox - Gmail").category,
            Category::Comms
        );
        assert_eq!(
            classify("chrome.exe", "某个普通网页").category,
            Category::Browser
        );
        // 视频站上的游戏解说是看视频；关键词按小写标题匹配，写成 Linear 永远匹配不上。
        assert_eq!(
            classify("chrome.exe", "GTA 6 gameplay - YouTube").category,
            Category::Media
        );
        assert_eq!(
            classify("chrome.exe", "Linear - Issues").category,
            Category::Work
        );
    }

    #[test]
    fn unknown_exe_falls_back_to_stem() {
        let info = classify(r"C:\Tools\Snipaste\snipaste.exe", "");
        assert_eq!(info.name, "Snipaste");
        assert_eq!(info.category, Category::Other);
        assert_eq!(classify("", "").name, "未知程序");
    }

    #[test]
    fn work_categories() {
        assert!(Category::Work.is_work());
        assert!(Category::Reading.is_work());
        assert!(Category::Comms.is_work());
        assert!(!Category::Media.is_work());
    }
}
