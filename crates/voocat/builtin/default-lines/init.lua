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
    held_calm = { "唔……命运的后颈皮。", "带我去哪呀？", "失重了喵……", "轻点拎，我重着呢。" },
    held_struggle = { "放开我！我自己会走！", "别拎脖子呀，挠你哦！", "哈——不许动手动脚！", "放我下来，要炸毛了！" },
    dropped = { "安全着陆。", "吓死猫了，脚终于沾地了。", "哼，下次不许这么拎。" },
    sneeze = { "阿嚏！谁在念叨我？", "哈啾——鼻子痒痒的。" },
    stumble = { "哇差点滑倒！", "这地板是不是太滑了……" },
    tail_glance = { "咦，尾巴怎么自己动？", "抓到你了……啊是我的尾巴。" },
    type_mash = { "看我的无影爪！", "这段代码我来帮你敲！" },
    groom_pause = { "……刚才是不是有虫子飞过去？", "等等，刚才想到件事……算了忘了。" },
    groom = { "自己打理一下毛毛。", "刚吃完得擦擦脸。" },
    yawn = { "哈啊——有点困了……", "眼皮打架了喵。" },
    dizzy = { "哇……星星在转……", "别转啦，眼前全是小鱼干……", "唔，地板怎么歪了……" },
}

-- 按昼夜时段（info.detail.day_phase）微调部分问候与打哈欠语气；未注入时段（neutral）时走默认台词池。
local phase_lines = {
    late_night = {
        yawn = {
            "哈啊——都这么晚啦，眼皮快粘一块了……",
            "好困喵……主人还不睡吗？",
            "哈啊——夜深了，我也困得不行……",
        },
        returned = {
            "这么晚才回来呀，早点休息喵～",
            "夜深啦，回来就快歇会儿吧。",
        },
        work_streak = {
            "这么晚还一直盯着屏幕，快歇一会儿吧喵。",
            "夜深了，伸个懒腰早点睡哦～",
        },
    },
    dawn = {
        morning = {
            "天刚亮呢……早安，再眯一会儿吗？",
            "起得好早呀，我还迷糊着呢～",
        },
    },
    morning = {
        returned = {
            "早安回来啦！今天精神满满喵～",
            "上午好呀，刚去忙什么啦？",
        },
    },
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
    else
        local phase = info.detail and info.detail.day_phase
        local overrides = phase and phase_lines[phase]
        if overrides and overrides[info.reason] then
            pool = overrides[info.reason]
        end
    end
    if pool then
        return pool[math.random(#pool)]
    end
end)
