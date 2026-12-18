//! 进程名到软件名与类目的规则表。只认路径最后一段，不分大小写。

use super::Category;

pub(super) struct Rule {
    pub(super) exe: &'static str,
    pub(super) name: &'static str,
    pub(super) category: Category,
}

const fn rule(exe: &'static str, name: &'static str, category: Category) -> Rule {
    Rule {
        exe,
        name,
        category,
    }
}

/// 进程名规则。匹配时不分大小写，只看路径最后一段。
pub(super) static RULES: &[Rule] = &[
    // 开发工具
    rule("code.exe", "VS Code", Category::Work),
    rule("code - insiders.exe", "VS Code Insiders", Category::Work),
    rule("cursor.exe", "Cursor", Category::Work),
    rule("devenv.exe", "Visual Studio", Category::Work),
    rule("idea64.exe", "IntelliJ IDEA", Category::Work),
    rule("pycharm64.exe", "PyCharm", Category::Work),
    rule("rider64.exe", "Rider", Category::Work),
    rule("webstorm64.exe", "WebStorm", Category::Work),
    rule("goland64.exe", "GoLand", Category::Work),
    rule("clion64.exe", "CLion", Category::Work),
    rule("studio64.exe", "Android Studio", Category::Work),
    rule("xcode.exe", "Xcode", Category::Work),
    rule("unity.exe", "Unity", Category::Work),
    rule("unity hub.exe", "Unity Hub", Category::Work),
    rule("godot.exe", "Godot", Category::Work),
    rule("postman.exe", "Postman", Category::Work),
    rule("fidder.exe", "Fiddler", Category::Work),
    rule("fiddler.exe", "Fiddler", Category::Work),
    rule("charles.exe", "Charles", Category::Work),
    // 终端
    rule("windowsterminal.exe", "终端", Category::Work),
    rule("wt.exe", "终端", Category::Work),
    rule("powershell.exe", "PowerShell", Category::Work),
    rule("pwsh.exe", "PowerShell", Category::Work),
    rule("cmd.exe", "命令提示符", Category::Work),
    rule("conhost.exe", "控制台", Category::Work),
    rule("alacritty.exe", "Alacritty", Category::Work),
    rule("wezterm-gui.exe", "WezTerm", Category::Work),
    // 办公
    rule("winword.exe", "Word", Category::Work),
    rule("excel.exe", "Excel", Category::Work),
    rule("powerpnt.exe", "PowerPoint", Category::Work),
    rule("onenote.exe", "OneNote", Category::Work),
    rule("outlook.exe", "Outlook", Category::Comms),
    rule("wps.exe", "WPS", Category::Work),
    rule("et.exe", "WPS 表格", Category::Work),
    rule("wpp.exe", "WPS 演示", Category::Work),
    rule("acrobat.exe", "Acrobat", Category::Reading),
    rule("notion.exe", "Notion", Category::Work),
    rule("obsidian.exe", "Obsidian", Category::Work),
    rule("typora.exe", "Typora", Category::Work),
    rule("snipaste.exe", "Snipaste", Category::Other),
    // 设计
    rule("photoshop.exe", "Photoshop", Category::Work),
    rule("illustrator.exe", "Illustrator", Category::Work),
    rule("figma.exe", "Figma", Category::Work),
    rule("blender.exe", "Blender", Category::Work),
    // 浏览器
    rule("chrome.exe", "Chrome", Category::Browser),
    rule("msedge.exe", "Edge", Category::Browser),
    rule("firefox.exe", "Firefox", Category::Browser),
    rule("brave.exe", "Brave", Category::Browser),
    rule("arc.exe", "Arc", Category::Browser),
    rule("vivaldi.exe", "Vivaldi", Category::Browser),
    rule("opera.exe", "Opera", Category::Browser),
    rule("iexplore.exe", "IE", Category::Browser),
    rule("thorium.exe", "Thorium", Category::Browser),
    // 聊天与会议
    rule("wechat.exe", "微信", Category::Comms),
    rule("weixin.exe", "微信", Category::Comms),
    rule("wechatappex.exe", "微信小程序", Category::Comms),
    rule("qq.exe", "QQ", Category::Comms),
    rule("tim.exe", "TIM", Category::Comms),
    rule("dingtalk.exe", "钉钉", Category::Comms),
    rule("feishu.exe", "飞书", Category::Comms),
    rule("lark.exe", "Lark", Category::Comms),
    rule("wemeetapp.exe", "腾讯会议", Category::Comms),
    rule("zoom.exe", "Zoom", Category::Comms),
    rule("teams.exe", "Teams", Category::Comms),
    rule("ms-teams.exe", "Teams", Category::Comms),
    rule("discord.exe", "Discord", Category::Comms),
    rule("slack.exe", "Slack", Category::Comms),
    rule("telegram.exe", "Telegram", Category::Comms),
    rule("skype.exe", "Skype", Category::Comms),
    // 影音
    rule("potplayermini64.exe", "PotPlayer", Category::Media),
    rule("potplayermini.exe", "PotPlayer", Category::Media),
    rule("mpv.exe", "mpv", Category::Media),
    rule("vlc.exe", "VLC", Category::Media),
    rule("cloudmusic.exe", "网易云音乐", Category::Media),
    rule("qqmusic.exe", "QQ 音乐", Category::Media),
    rule("spotify.exe", "Spotify", Category::Media),
    rule("foobar2000.exe", "foobar2000", Category::Media),
    // 游戏平台
    rule("steam.exe", "Steam", Category::Game),
    rule("epicgameslauncher.exe", "Epic", Category::Game),
    rule("wechatgames.exe", "微信游戏", Category::Game),
    // 系统
    rule("explorer.exe", "资源管理器", Category::System),
    rule("searchhost.exe", "搜索", Category::System),
    rule("startmenuexperiencehost.exe", "开始菜单", Category::System),
    rule("shellexperiencehost.exe", "系统界面", Category::System),
    rule("systemsettings.exe", "设置", Category::System),
    rule("taskmgr.exe", "任务管理器", Category::System),
    rule("lockapp.exe", "锁屏", Category::System),
    rule("logonui.exe", "登录界面", Category::System),
    rule("textinputhost.exe", "输入法", Category::System),
    rule("ctfmon.exe", "输入法", Category::System),
    rule("idle.exe", "屏保", Category::System),
    rule("mstsc.exe", "远程桌面", Category::System),
];
