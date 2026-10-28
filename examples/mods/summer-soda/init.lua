-- 夏日橘汽水：鲜橘与苏打蓝绿眼配色包，顺带把早安、喝水与久坐提醒换成夏日语气。
-- 几个 mod 都改配色时，按目录名排在前面的说了算。

voocat.look {
    fur = "#ffad3b",      -- 主体：鲜榨橘汽水橙
    stripe = "#e06d1b",   -- 花纹：焦糖蜜橘
    far = "#ea8d24",      -- 远侧的两条腿
    cream = "#fff7dc",    -- 肚子与脸：气泡奶油白
    outline = "#4f2612",  -- 描边：深焦糖棕（浅/深背景均清晰）
    pink = "#ff8f85",     -- 耳朵里面与肉垫：西柚粉
    eye = "#22b8cf",      -- 眼睛：冰爽苏打蓝绿
    blush = "#ff7b72",    -- 腮红：元气蜜桃
}

voocat.on("speech", function(info)
    if info.reason == "morning" then
        return "早安！阳光亮晶晶的，今天也像橘子汽水一样清爽。"
    elseif info.reason == "water" then
        return "咕嘟咕嘟～快补充点水分，别热晕啦。"
    elseif info.reason == "work_streak" then
        return "忙好一会儿啦，站起来吹吹风、眯会儿眼吧。"
    end
end)
