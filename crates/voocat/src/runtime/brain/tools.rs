//! 猫自带的大模型内置工具清单定义。

use whisker_llm::ToolDef;

/// 猫自带的能力清单。描述写清楚什么时候用，大模型靠它决定调不调。
/// 名单要与运行时的 `BUILTIN_TOOLS` 一致，有测试盯着。mod 登记的工具由运行时另行同步进脑子。
pub fn tool_defs() -> Vec<ToolDef> {
    vec![
        ToolDef::function(
            "stretch",
            "伸一个懒腰。提醒主人起来活动时顺便做，自己舒服时也可以做。",
            serde_json::json!({"type": "object", "properties": {}}),
        ),
        ToolDef::function(
            "pounce",
            "朝鼠标方向扑一下。调皮、兴奋或者想逗主人的时候用。",
            serde_json::json!({"type": "object", "properties": {}}),
        ),
        ToolDef::function(
            "drink",
            "自己去喝一口水。提醒主人喝水时顺便自己也喝，口渴时也用。",
            serde_json::json!({"type": "object", "properties": {}}),
        ),
        ToolDef::function(
            "eat",
            "自己去吃一口。饿的时候用。",
            serde_json::json!({"type": "object", "properties": {}}),
        ),
        ToolDef::function(
            "knead",
            "在软垫上踩奶。开心、安心或者撒娇时用。",
            serde_json::json!({"type": "object", "properties": {}}),
        ),
        ToolDef::function(
            "groom",
            "舔毛理毛。放松、有点小尴尬或者装作不在意时用。",
            serde_json::json!({"type": "object", "properties": {}}),
        ),
        ToolDef::function(
            "yawn",
            "打个大哈欠。犯困、悠闲或者想提醒主人该休息时用。",
            serde_json::json!({"type": "object", "properties": {}}),
        ),
        ToolDef::function(
            "nap",
            "趴回窝里打个盹。困了、夜深了或者安静陪着主人时用。",
            serde_json::json!({"type": "object", "properties": {}}),
        ),
        ToolDef::function(
            "react_mood",
            "表达这次对话或互动引起的瞬时心情波动（每轮最多一次）。开心/被夸用 joy，受惊/担心用 fear，委屈/炸毛用 anger。",
            serde_json::json!({
                "type": "object",
                "properties": {
                    "mood": {
                        "type": "string",
                        "enum": ["joy", "fear", "anger"],
                        "description": "情绪通道：joy（开心/温暖）、fear（受惊/紧张）、anger（委屈/炸毛）"
                    },
                    "intensity": {
                        "type": "number",
                        "description": "可选：情绪波动强度，0.10 到 0.60 之间，默认 0.35"
                    }
                },
                "required": ["mood"]
            }),
        ),
        ToolDef::function(
            "remember",
            "记下关于主人的一件事，以后每次思考都会记得。只记观察到的、有用的事实，一句话。",
            serde_json::json!({
                "type": "object",
                "properties": {
                    "note": {"type": "string", "description": "要记住的事，一句话，比如“主人中午常吃外卖”"},
                    "core": {"type": "boolean", "description": "可选：设为 true 时显式标记为压缩时不会丢弃的高权重核心事实（如称呼、过敏、重要偏好）"}
                },
                "required": ["note"]
            }),
        ),
        ToolDef::function(
            "forget",
            "忘掉所有含某个词组的记忆。主人让你忘掉什么时用。",
            serde_json::json!({
                "type": "object",
                "properties": {
                    "needle": {"type": "string", "description": "词组，记忆里含它的都会被忘掉"}
                },
                "required": ["needle"]
            }),
        ),
        ToolDef::function(
            "set_reminder",
            "给主人加一条定时提醒，到点你会替主人记着。主人让你提醒他什么时用。in_minutes（单次延迟）、at（单次绝对时间点）、daily_at（每天定点）、every_minutes（周期）四选一。",
            serde_json::json!({
                "type": "object",
                "properties": {
                    "text": {"type": "string", "description": "到点要说的话"},
                    "in_minutes": {"type": "integer", "description": "多少分钟后单次提醒（1..=1440），如“一分钟后提醒我”传 1；与 at、daily_at、every_minutes 四选一"},
                    "at": {"type": "string", "description": "单次绝对时间点（按本地时区），支持 YYYY-MM-DD HH:MM 或当天 HH:MM（今日已过则顺延明日）；与 in_minutes、daily_at、every_minutes 四选一"},
                    "daily_at": {"type": "string", "description": "每天定点提醒时间，形如 09:30；与 in_minutes、at、every_minutes 四选一"},
                    "weekdays": {"type": "string", "description": "仅 daily_at 可用：重复星期，支持 weekdays、weekend、daily、工作日、1,3,5、mon-fri 等；不填默认每天"},
                    "every_minutes": {"type": "integer", "description": "每隔多少分钟周期提醒一次（1..=1440）；与 in_minutes、at、daily_at 四选一"},
                    "from": {"type": "string", "description": "仅周期提醒可用：只在某个时段提醒时的起点，形如 9:00；不限就不填"},
                    "to": {"type": "string", "description": "仅周期提醒可用：时段的终点，形如 18:00；要和 from 一起给"}
                },
                "required": ["text"]
            }),
        ),
        ToolDef::function(
            "list_reminders",
            "查看主人当前的定时提醒列表（含编号、内容、动态时间标签、重复日与启停状态），默认不含已完成的单次提醒。",
            serde_json::json!({
                "type": "object",
                "properties": {
                    "include_done": {"type": "boolean", "description": "可选：设为 true 时一并包含已完成的单次提醒，默认 false"}
                }
            }),
        ),
        ToolDef::function(
            "cancel_reminder",
            "按提醒编号取消一条定时提醒。必须提供准确编号（如 r1），避免凭模糊描述误删多条。",
            serde_json::json!({
                "type": "object",
                "properties": {
                    "id": {"type": "string", "description": "要取消的提醒编号，形如 r1"}
                },
                "required": ["id"]
            }),
        ),
    ]
}
