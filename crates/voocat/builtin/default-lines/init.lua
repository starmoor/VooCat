-- 默认台词。内核只说“现在想说什么类的话”，名字在 info.reason 里，话从这里挑。
-- 停掉这个 mod，猫就只剩动作。想换一只猫的说话风格：写一个同 id 的 mod 盖掉它，或者改了这里重新打包。

local lines = {
    water = {
        "主人，喝口水吧～",
        "该喝水啦，我去把碗也添上。",
        "喝口水，顺便让眼睛休息一下。",
    },
    work_streak = {
        "起来走走吧，我陪你伸个懒腰。",
        "坐太久啦，去活动活动～",
        "该站起来走走喽，肩颈也要放松。",
    },
    returned_lunch = {
        "刚刚是吃饭去了吗？中午吃了什么呀？",
        "回来啦！午饭吃了什么好吃的？",
    },
    returned_dinner = { "晚上好呀，是去吃晚饭了吗？", "回来啦，晚饭吃了什么？" },
    returned_long = { "可算回来了，我都睡了好几觉。", "好久不见！你出去了好久呢。" },
    returned = { "你回来啦～", "咦，刚才去哪了？", "我守着电脑呢，你去哪了？" },
    morning = {
        "早上好！起床喝水了吗？",
        "早安～昨晚睡得好吗？",
        "早上好，先喝杯水吧。",
    },
    resumed = { "电脑醒啦，我也跟着醒了。", "刚跟着电脑睡了一觉，精神多了。" },
    hungry = { "我肚子饿了，给我点吃的吧。", "喵……好饿，右键点我可以喂我。" },
    thirsty = { "我渴了，给我添点水吧。" },
}

-- 主人对猫做的事各有各的反应，按 info.detail.action 挑。
local reactions = {
    pet = { "呼噜呼噜～", "再摸一会儿嘛。", "最喜欢主人了。" },
    eat = { "好吃！", "谢谢主人，我吃饱啦。", "喵呜，还想再吃一点。" },
    drink = { "咕嘟咕嘟……", "解渴！" },
    play = { "再来一次！", "好好玩，下次还玩。" },
    snack = { "还有吗？", "零食最好吃了。" },
    misc = { "喵～" },
}

voocat.on("speech", function(info)
    local pool = lines[info.reason]
    if info.reason == "petted" then
        local action = info.detail and info.detail.action
        pool = reactions[action] or reactions.misc
    end
    if pool then
        return pool[math.random(#pool)]
    end
end)
