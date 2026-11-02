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
            "remember",
            "记下关于主人的一件事，以后每次思考都会记得。只记观察到的、有用的事实，一句话。",
            serde_json::json!({
                "type": "object",
                "properties": {
                    "note": {"type": "string", "description": "要记住的事，一句话，比如“主人中午常吃外卖”"}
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
            "给主人加一条定时提醒，到点你会替主人记着。主人让你提醒他什么时用。",
            serde_json::json!({
                "type": "object",
                "properties": {
                    "text": {"type": "string", "description": "到点要说的话"},
                    "every_minutes": {"type": "integer", "description": "每隔多少分钟提醒一次"},
                    "from": {"type": "string", "description": "只在某个时段提醒时的起点，形如 9:00；不限就不填"},
                    "to": {"type": "string", "description": "时段的终点，形如 18:00；要和 from 一起给"}
                },
                "required": ["text", "every_minutes"]
            }),
        ),
    ]
}
