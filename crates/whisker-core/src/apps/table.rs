//! 进程名到软件名与类目的规则表。只认路径最后一段，不分大小写。

use super::Category;

pub(super) struct Rule {
    pub(super) exe: &'static str,
    pub(super) name: &'static str,
    pub(super) category: Category,
}

/// 进程名规则。匹配时不分大小写，只看路径最后一段。
pub(super) static RULES: &[Rule] = &[
    // 开发工具
    Rule {
        exe: "code.exe",
        name: "VS Code",
        category: Category::Work,
    },
    Rule {
        exe: "code - insiders.exe",
        name: "VS Code Insiders",
        category: Category::Work,
    },
    Rule {
        exe: "cursor.exe",
        name: "Cursor",
        category: Category::Work,
    },
    Rule {
        exe: "devenv.exe",
        name: "Visual Studio",
        category: Category::Work,
    },
    Rule {
        exe: "idea64.exe",
        name: "IntelliJ IDEA",
        category: Category::Work,
    },
    Rule {
        exe: "pycharm64.exe",
        name: "PyCharm",
        category: Category::Work,
    },
    Rule {
        exe: "rider64.exe",
        name: "Rider",
        category: Category::Work,
    },
    Rule {
        exe: "webstorm64.exe",
        name: "WebStorm",
        category: Category::Work,
    },
    Rule {
        exe: "goland64.exe",
        name: "GoLand",
        category: Category::Work,
    },
    Rule {
        exe: "clion64.exe",
        name: "CLion",
        category: Category::Work,
    },
    Rule {
        exe: "studio64.exe",
        name: "Android Studio",
        category: Category::Work,
    },
    Rule {
        exe: "xcode.exe",
        name: "Xcode",
        category: Category::Work,
    },
    Rule {
        exe: "unity.exe",
        name: "Unity",
        category: Category::Work,
    },
    Rule {
        exe: "unity hub.exe",
        name: "Unity Hub",
        category: Category::Work,
    },
    Rule {
        exe: "godot.exe",
        name: "Godot",
        category: Category::Work,
    },
    Rule {
        exe: "postman.exe",
        name: "Postman",
        category: Category::Work,
    },
    Rule {
        exe: "fidder.exe",
        name: "Fiddler",
        category: Category::Work,
    },
    Rule {
        exe: "fiddler.exe",
        name: "Fiddler",
        category: Category::Work,
    },
    Rule {
        exe: "charles.exe",
        name: "Charles",
        category: Category::Work,
    },
    // 终端
    Rule {
        exe: "windowsterminal.exe",
        name: "终端",
        category: Category::Work,
    },
    Rule {
        exe: "wt.exe",
        name: "终端",
        category: Category::Work,
    },
    Rule {
        exe: "powershell.exe",
        name: "PowerShell",
        category: Category::Work,
    },
    Rule {
        exe: "pwsh.exe",
        name: "PowerShell",
        category: Category::Work,
    },
    Rule {
        exe: "cmd.exe",
        name: "命令提示符",
        category: Category::Work,
    },
    Rule {
        exe: "conhost.exe",
        name: "控制台",
        category: Category::Work,
    },
    Rule {
        exe: "alacritty.exe",
        name: "Alacritty",
        category: Category::Work,
    },
    Rule {
        exe: "wezterm-gui.exe",
        name: "WezTerm",
        category: Category::Work,
    },
    // 办公
    Rule {
        exe: "winword.exe",
        name: "Word",
        category: Category::Work,
    },
    Rule {
        exe: "excel.exe",
        name: "Excel",
        category: Category::Work,
    },
    Rule {
        exe: "powerpnt.exe",
        name: "PowerPoint",
        category: Category::Work,
    },
    Rule {
        exe: "onenote.exe",
        name: "OneNote",
        category: Category::Work,
    },
    Rule {
        exe: "outlook.exe",
        name: "Outlook",
        category: Category::Comms,
    },
    Rule {
        exe: "wps.exe",
        name: "WPS",
        category: Category::Work,
    },
    Rule {
        exe: "et.exe",
        name: "WPS 表格",
        category: Category::Work,
    },
    Rule {
        exe: "wpp.exe",
        name: "WPS 演示",
        category: Category::Work,
    },
    Rule {
        exe: "acrobat.exe",
        name: "Acrobat",
        category: Category::Reading,
    },
    Rule {
        exe: "notion.exe",
        name: "Notion",
        category: Category::Work,
    },
    Rule {
        exe: "obsidian.exe",
        name: "Obsidian",
        category: Category::Work,
    },
    Rule {
        exe: "typora.exe",
        name: "Typora",
        category: Category::Work,
    },
    Rule {
        exe: "snipaste.exe",
        name: "Snipaste",
        category: Category::Other,
    },
    // 设计
    Rule {
        exe: "photoshop.exe",
        name: "Photoshop",
        category: Category::Work,
    },
    Rule {
        exe: "illustrator.exe",
        name: "Illustrator",
        category: Category::Work,
    },
    Rule {
        exe: "figma.exe",
        name: "Figma",
        category: Category::Work,
    },
    Rule {
        exe: "blender.exe",
        name: "Blender",
        category: Category::Work,
    },
    // 浏览器
    Rule {
        exe: "chrome.exe",
        name: "Chrome",
        category: Category::Browser,
    },
    Rule {
        exe: "msedge.exe",
        name: "Edge",
        category: Category::Browser,
    },
    Rule {
        exe: "firefox.exe",
        name: "Firefox",
        category: Category::Browser,
    },
    Rule {
        exe: "brave.exe",
        name: "Brave",
        category: Category::Browser,
    },
    Rule {
        exe: "arc.exe",
        name: "Arc",
        category: Category::Browser,
    },
    Rule {
        exe: "vivaldi.exe",
        name: "Vivaldi",
        category: Category::Browser,
    },
    Rule {
        exe: "opera.exe",
        name: "Opera",
        category: Category::Browser,
    },
    Rule {
        exe: "iexplore.exe",
        name: "IE",
        category: Category::Browser,
    },
    Rule {
        exe: "thorium.exe",
        name: "Thorium",
        category: Category::Browser,
    },
    // 聊天与会议
    Rule {
        exe: "wechat.exe",
        name: "微信",
        category: Category::Comms,
    },
    Rule {
        exe: "weixin.exe",
        name: "微信",
        category: Category::Comms,
    },
    Rule {
        exe: "wechatappex.exe",
        name: "微信小程序",
        category: Category::Comms,
    },
    Rule {
        exe: "qq.exe",
        name: "QQ",
        category: Category::Comms,
    },
    Rule {
        exe: "tim.exe",
        name: "TIM",
        category: Category::Comms,
    },
    Rule {
        exe: "dingtalk.exe",
        name: "钉钉",
        category: Category::Comms,
    },
    Rule {
        exe: "feishu.exe",
        name: "飞书",
        category: Category::Comms,
    },
    Rule {
        exe: "lark.exe",
        name: "Lark",
        category: Category::Comms,
    },
    Rule {
        exe: "wemeetapp.exe",
        name: "腾讯会议",
        category: Category::Comms,
    },
    Rule {
        exe: "teams.exe",
        name: "Teams",
        category: Category::Comms,
    },
    Rule {
        exe: "discord.exe",
        name: "Discord",
        category: Category::Comms,
    },
    Rule {
        exe: "slack.exe",
        name: "Slack",
        category: Category::Comms,
    },
    Rule {
        exe: "telegram.exe",
        name: "Telegram",
        category: Category::Comms,
    },
    Rule {
        exe: "skype.exe",
        name: "Skype",
        category: Category::Comms,
    },
    // 影音
    Rule {
        exe: "potplayermini64.exe",
        name: "PotPlayer",
        category: Category::Media,
    },
    Rule {
        exe: "potplayermini.exe",
        name: "PotPlayer",
        category: Category::Media,
    },
    Rule {
        exe: "mpv.exe",
        name: "mpv",
        category: Category::Media,
    },
    Rule {
        exe: "vlc.exe",
        name: "VLC",
        category: Category::Media,
    },
    Rule {
        exe: "cloudmusic.exe",
        name: "网易云音乐",
        category: Category::Media,
    },
    Rule {
        exe: "qqmusic.exe",
        name: "QQ 音乐",
        category: Category::Media,
    },
    Rule {
        exe: "spotify.exe",
        name: "Spotify",
        category: Category::Media,
    },
    Rule {
        exe: "foobar2000.exe",
        name: "foobar2000",
        category: Category::Media,
    },
    // 游戏平台
    Rule {
        exe: "steam.exe",
        name: "Steam",
        category: Category::Game,
    },
    Rule {
        exe: "epicgameslauncher.exe",
        name: "Epic",
        category: Category::Game,
    },
    Rule {
        exe: "wechatgames.exe",
        name: "微信游戏",
        category: Category::Game,
    },
    // 系统
    Rule {
        exe: "explorer.exe",
        name: "资源管理器",
        category: Category::System,
    },
    Rule {
        exe: "searchhost.exe",
        name: "搜索",
        category: Category::System,
    },
    Rule {
        exe: "startmenuexperiencehost.exe",
        name: "开始菜单",
        category: Category::System,
    },
    Rule {
        exe: "shellexperiencehost.exe",
        name: "系统界面",
        category: Category::System,
    },
    Rule {
        exe: "systemsettings.exe",
        name: "设置",
        category: Category::System,
    },
    Rule {
        exe: "taskmgr.exe",
        name: "任务管理器",
        category: Category::System,
    },
    Rule {
        exe: "lockapp.exe",
        name: "锁屏",
        category: Category::System,
    },
    Rule {
        exe: "logonui.exe",
        name: "登录界面",
        category: Category::System,
    },
    Rule {
        exe: "textinputhost.exe",
        name: "输入法",
        category: Category::System,
    },
    Rule {
        exe: "ctfmon.exe",
        name: "输入法",
        category: Category::System,
    },
    Rule {
        exe: "idle.exe",
        name: "屏保",
        category: Category::System,
    },
    Rule {
        exe: "mstsc.exe",
        name: "远程桌面",
        category: Category::System,
    },
];
