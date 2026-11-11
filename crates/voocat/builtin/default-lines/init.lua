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
        "午饭吃饱了吗？我闻着有点香呢。",
    },
    returned_dinner = {
        "晚上好呀，是去吃晚饭了吗？",
        "回来啦，晚饭吃了什么？",
        "吃过晚饭回来啦，晚上陪我待会儿吧。",
    },
    returned_long = {
        "可算回来了，我都睡了好几觉。",
        "好久不见！你出去了好久呢。",
        "你终于回来啦，我都在窗边等半天了。",
    },
    returned = {
        "你回来啦～",
        "咦，刚才去哪了？",
        "我守着电脑呢，你去哪了？",
    },
    morning = {
        "早上好！起床喝水了吗？",
        "早安～昨晚睡得好吗？",
        "早上好，先喝杯水吧。",
    },
    resumed = {
        "电脑醒啦，我也跟着醒了。",
        "刚跟着电脑睡了一觉，精神多了。",
        "唔……屏幕亮了，伸个懒腰继续营业。",
    },
    hungry = {
        "我肚子饿了，给我点吃的吧。",
        "喵……好饿，右键点我可以喂我。",
        "碗空啦，小肚子在咕噜咕噜叫呢。",
    },
    thirsty = {
        "我渴了，给我添点水吧。",
        "喵……嗓子有点干，想喝口水。",
        "水碗见底啦，帮我倒点新鲜水吧。",
    },
    held_calm = {
        "唔……命运的后颈皮。",
        "带我去哪呀？",
        "失重了喵……",
        "轻点拎，我重着呢。",
    },
    held_struggle = {
        "放开我！我自己会走！",
        "别拎脖子呀，挠你哦！",
        "哈——不许动手动脚！",
        "放我下来，要炸毛了！",
    },
    dropped = {
        "安全着陆。",
        "吓死猫了，脚终于沾地了。",
        "哼，下次不许这么拎。",
    },
    sneeze = {
        "阿嚏！谁在念叨我？",
        "哈啾——鼻子痒痒的。",
        "阿嚏！刚才好像飘过一根浮毛。",
    },
    stumble = {
        "哇差点滑倒！",
        "这地板是不是太滑了……",
        "咳、刚才那是故意滑步，不是踩空！",
    },
    tail_glance = {
        "咦，尾巴怎么自己动？",
        "抓到你了……啊是我的尾巴。",
        "别晃啦，尾巴你先冷静一下。",
    },
    type_mash = {
        "看我的无影爪！",
        "这段代码我来帮你敲！",
        "哒哒哒——我也来贡献两行灵感！",
    },
    groom_pause = {
        "……刚才是不是有虫子飞过去？",
        "等等，刚才想到件事……算了忘了。",
        "唔，舔到一半突然发呆了……",
    },
    groom = {
        "自己打理一下毛毛。",
        "刚吃完得擦擦脸。",
        "理顺毛毛，当一只体面的猫。",
    },
    yawn = {
        "哈啊——有点困了……",
        "眼皮打架了喵。",
        "哈啊——好想找个暖和角落眯一会儿。",
    },
    dizzy = {
        "哇……星星在转……",
        "别转啦，眼前全是小鱼干……",
        "唔，地板怎么歪了……",
    },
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
            "大半夜回来辛苦啦，早点躺下哦。",
        },
        work_streak = {
            "这么晚还一直盯着屏幕，快歇一会儿吧喵。",
            "夜深了，伸个懒腰早点睡哦～",
            "很晚啦，明天再接着忙吧，眼睛会累的。",
        },
    },
    dawn = {
        morning = {
            "天刚亮呢……早安，再眯一会儿吗？",
            "起得好早呀，我还迷糊着呢～",
            "清晨的空气好安静呀，早安喵。",
        },
    },
    morning = {
        returned = {
            "早安回来啦！今天精神满满喵～",
            "上午好呀，刚去忙什么啦？",
            "上午回来啦，顺手伸个懒腰吧～",
        },
    },
}

-- 主人对猫做的事各有各的反应，按 info.detail.action 挑。
local reactions = {
    pet = { "呼噜呼噜～", "再摸一会儿嘛。", "最喜欢主人了。" },
    eat = { "好吃！", "谢谢主人，我吃饱啦。", "喵呜，还想再吃一点。" },
    drink = { "咕嘟咕嘟……", "解渴！", "凉凉的，好舒服喵～" },
    play = { "再来一次！", "好好玩，下次还玩。", "抓到啦！这回合算我赢～" },
    snack = { "还有吗？", "零食最好吃了。", "咔嚓咔嚓，再来一小块嘛～" },
    misc = { "喵～", "嗯？叫我呀？", "我在呢喵～" },
}

-- 按池记录上一次抽中的下标，保证池项数 >= 2 时相邻两次不连续重复。
local last_picked = {}

local function pick_no_repeat(pool_key, pool)
    local n = #pool
    if n == 0 then
        return nil
    end
    if n == 1 then
        last_picked[pool_key] = 1
        return pool[1]
    end
    local prev = last_picked[pool_key]
    local idx
    if prev and prev >= 1 and prev <= n then
        idx = math.random(n - 1)
        if idx >= prev then
            idx = idx + 1
        end
    else
        idx = math.random(n)
    end
    last_picked[pool_key] = idx
    return pool[idx]
end

voocat.on("speech", function(info)
    local pool = lines[info.reason]
    local pool_key = "lines:" .. tostring(info.reason)
    if info.reason == "petted" then
        local action = info.detail and info.detail.action
        if action and reactions[action] then
            pool = reactions[action]
            pool_key = "reactions:" .. tostring(action)
        else
            pool = reactions.misc
            pool_key = "reactions:misc"
        end
    else
        local phase = info.detail and info.detail.day_phase
        local overrides = phase and phase_lines[phase]
        if overrides and overrides[info.reason] then
            pool = overrides[info.reason]
            pool_key = "phase:" .. tostring(phase) .. ":" .. tostring(info.reason)
        end
    end
    if pool then
        return pick_no_repeat(pool_key, pool)
    end
end)
