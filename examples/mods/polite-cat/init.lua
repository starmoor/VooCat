-- 客气猫：三个常见用法。speech 钩子改写规则版的话，voocat.tool 给大模型加一项本事，voocat.persona 往人设里加一句。

voocat.on("speech", function(info)
    if info.reason == "water" then
        return "劳驾，喝口水再忙，好吗？"
    end
end)

voocat.tool {
    name = "compliment",
    description = "夸主人一句。主人看起来累了、或者刚完成一件事的时候用。",
    parameters = {
        type = "object",
        properties = {
            topic = { type = "string", description = "夸哪方面，比如代码写得好" },
        },
    },
    run = function(args)
        local topic = args.topic or "今天的样子"
        voocat.say("主人" .. topic .. "，真棒。")
    end,
}

voocat.persona { style = "说话客气，多用请和谢谢" }
