//! 设置面板窗口样式、消息常量与全部子控件 ID 定义。

use windows::Win32::UI::WindowsAndMessaging::{
    WINDOW_EX_STYLE, WINDOW_STYLE, WM_APP, WS_CAPTION, WS_CLIPCHILDREN, WS_EX_TOPMOST,
    WS_OVERLAPPED, WS_SYSMENU,
};

pub(super) const DIALOG_CLASS: &str = "VooCatSettingsDialog";
pub(super) const WIN_STYLE: WINDOW_STYLE =
    WINDOW_STYLE(WS_OVERLAPPED.0 | WS_CAPTION.0 | WS_SYSMENU.0 | WS_CLIPCHILDREN.0);
pub(super) const WIN_EX_STYLE: WINDOW_EX_STYLE = WINDOW_EX_STYLE(WS_EX_TOPMOST.0);

pub(super) const BM_GETCHECK_MSG: u32 = 0x00F0;
pub(super) const CB_ADDSTRING_MSG: u32 = 0x0143;
pub(super) const CB_GETCURSEL_MSG: u32 = 0x0147;
pub(super) const CB_SETCURSEL_MSG: u32 = 0x014E;
pub(super) const LB_ADDSTRING_MSG: u32 = 0x0180;
pub(super) const LB_INSERTSTRING_MSG: u32 = 0x0181;
pub(super) const LB_DELETESTRING_MSG: u32 = 0x0182;
pub(super) const LB_SETCURSEL_MSG: u32 = 0x0186;
pub(super) const LB_GETCURSEL_MSG: u32 = 0x0188;
pub(super) const BST_CHECKED_VAL: usize = 1;
pub(super) const WM_MODELS_DONE: u32 = WM_APP + 10;
pub(super) const WM_MODS_DONE: u32 = WM_APP + 11;

pub(super) const ID_LLM_ENABLED: i32 = 101;
pub(super) const ID_LLM_PROVIDER: i32 = 102;
pub(super) const ID_LLM_MODEL: i32 = 103;
pub(super) const ID_LLM_BASE_URL: i32 = 104;
pub(super) const ID_LLM_KEY: i32 = 105;
pub(super) const ID_LLM_MODEL_PICK: i32 = 106;
pub(super) const ID_LLM_MODEL_FETCH: i32 = 107;
pub(super) const ID_LLM_MODEL_HINT: i32 = 108;
pub(super) const ID_VOLUME: i32 = 201;
pub(super) const ID_MUTED: i32 = 202;
pub(super) const ID_AUTOSTART: i32 = 203;
pub(super) const ID_WANDER: i32 = 204;
pub(super) const ID_DND: i32 = 205;
pub(super) const ID_CAT_NAME: i32 = 206;
pub(super) const ID_DATA_DIR: i32 = 207;
pub(super) const ID_DATA_DIR_OPEN: i32 = 208;
pub(super) const ID_DATA_DIR_CHANGE: i32 = 209;
pub(super) const ID_DATA_DIR_HINT: i32 = 210;
pub(super) const ID_SHADOW_STYLE: i32 = 211;
pub(super) const ID_POMO_FOCUS: i32 = 212;
pub(super) const ID_POMO_BREAK: i32 = 213;
pub(super) const ID_BUBBLE_SKIN: i32 = 214;
pub(super) const ID_MOONLIGHT_TINT: i32 = 215;
pub(super) const ID_ACCESSORY: i32 = 216;
pub(super) const ID_WEATHER_MODE: i32 = 217;
pub(super) const ID_WEATHER_MANUAL: i32 = 218;
pub(super) const ID_AMBIENT_SOUND: i32 = 219;
pub(super) const ID_AMBIENT_VOL: i32 = 220;
pub(super) const ID_AMBIENT_FOLLOW_POMO: i32 = 221;
pub(super) const ID_SHOW_DEBUG_MENU: i32 = 222;
pub(super) const ID_WEATHER_CITY: i32 = 223;
pub(super) const ID_REM_LIST: i32 = 301;
pub(super) const ID_REM_TEXT: i32 = 302;
pub(super) const ID_REM_EVERY: i32 = 303;
pub(super) const ID_REM_WINDOW: i32 = 304;
pub(super) const ID_REM_ADD: i32 = 305;
pub(super) const ID_REM_DEL: i32 = 306;
pub(super) const ID_REM_MODE: i32 = 307;
pub(super) const ID_REM_AT: i32 = 308;
pub(super) const ID_REM_HINT: i32 = 309;
pub(super) const ID_REM_TOGGLE: i32 = 310;
pub(super) const ID_REM_PRUNE: i32 = 311;
pub(super) const ID_REM_DAYS: i32 = 312;
pub(super) const ID_REM_P1: i32 = 313;
pub(super) const ID_REM_P2: i32 = 314;
pub(super) const ID_REM_P3: i32 = 315;
pub(super) const ID_REM_P4: i32 = 316;
pub(super) const ID_REM_S1: i32 = 317;
pub(super) const ID_REM_S2: i32 = 318;
pub(super) const ID_REM_S3: i32 = 319;
pub(super) const ID_INST_LIST: i32 = 401;
pub(super) const ID_INST_NEW: i32 = 402;
pub(super) const ID_INST_STOP: i32 = 403;
pub(super) const ID_INST_DEL: i32 = 404;
pub(super) const ID_INST_RENAME: i32 = 405;
/// 使用 Win32 标准 IDOK / IDCANCEL，配合 `DM_GETDEFID` 与 `IsDialogMessageW` 支持回车保存与 Esc 取消。
pub(super) const ID_SAVE: i32 = 1;
pub(super) const ID_CANCEL: i32 = 2;

/// 右侧内容区顶部当前分页大标题（位于卡片外窗口底板）。
pub(super) const ID_PAGE_TITLE: i32 = 500;
/// 卡片内子标题（位于卡片表面）。
pub(super) const ID_SEC_REM: i32 = 503;
pub(super) const ID_SEC_INST: i32 = 504;
pub(super) const ID_SEC_MODS: i32 = 505;
pub(super) const ID_SEC_TOKEN: i32 = 506;
pub(super) const ID_SEC_REM_NEW: i32 = 507;
pub(super) const ID_MOD_LIST: i32 = 601;
pub(super) const ID_MOD_HINT: i32 = 602;
pub(super) const ID_MOD_TOGGLE: i32 = 603;
pub(super) const ID_MOD_RELOAD: i32 = 604;
pub(super) const ID_MOD_IMPORT: i32 = 605;
pub(super) const ID_MOD_UNINSTALL: i32 = 606;
pub(super) const ID_TOKEN_NOTE: i32 = 701;
pub(super) const ID_TOKEN_REFRESH: i32 = 702;
pub(super) const ID_TOKEN_TEXT: i32 = 703;
pub(super) const ID_UNIT_EVERY: i32 = 510;
pub(super) const ID_UNIT_MIN: i32 = 511;
pub(super) const ID_UNIT_POMO_FOCUS: i32 = 512;
pub(super) const ID_UNIT_POMO_BREAK: i32 = 513;
pub(super) const ID_POMO_HINT: i32 = 514;
pub(super) const ID_LBL_PROVIDER: i32 = 520;
pub(super) const ID_LBL_MODEL: i32 = 521;
pub(super) const ID_LBL_BASE_URL: i32 = 522;
pub(super) const ID_LBL_KEY: i32 = 523;
pub(super) const ID_LBL_VOLUME: i32 = 524;
pub(super) const ID_LBL_WANDER: i32 = 525;
pub(super) const ID_LBL_DATA_DIR: i32 = 526;
pub(super) const ID_LBL_CAT_NAME: i32 = 527;
pub(super) const ID_LBL_SHADOW_STYLE: i32 = 528;
pub(super) const ID_LBL_POMO_FOCUS: i32 = 529;
pub(super) const ID_LBL_POMO_BREAK: i32 = 530;
pub(super) const ID_LBL_BUBBLE_SKIN: i32 = 531;
pub(super) const ID_LBL_ACCESSORY: i32 = 532;
pub(super) const ID_LBL_WEATHER_MODE: i32 = 533;
pub(super) const ID_LBL_WEATHER_MANUAL: i32 = 534;
pub(super) const ID_LBL_AMBIENT_SOUND: i32 = 535;
pub(super) const ID_LBL_AMBIENT_VOL: i32 = 536;
pub(super) const ID_LBL_WEATHER_CITY: i32 = 537;
pub(super) const ID_LBL_REM_TEXT: i32 = 538;
pub(super) const ID_LBL_REM_MODE: i32 = 539;
pub(super) const ID_LBL_REM_AT: i32 = 540;
pub(super) const ID_LBL_REM_SUB: i32 = 541;
