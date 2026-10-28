-- 冬日雪猫：雪白冰蓝配色包，顺带把早安、喝水与久坐提醒换成冬日语气。
-- 几个 mod 都改配色时，按目录名排在前面的说了算。

voocat.look {
    fur = "#eef4fb",      -- 主体：柔雪冰白
    stripe = "#9bb8d8",   -- 花纹：浅冰蓝灰
    far = "#d2e1f0",      -- 远侧的两条腿
    cream = "#ffffff",    -- 肚子与脸
    outline = "#2a3b54",  -- 描边：深靛蓝（浅/深背景均清晰）
    pink = "#f2a7b8",     -- 耳朵里面与肉垫
    eye = "#4f9ce8",      -- 眼睛：清透冰蓝
    blush = "#f49fb0",    -- 腮红：冬日微粉
}

voocat.on("speech", function(info)
    if info.reason == "morning" then
        return "早安～外面冷飕飕的，我先在键盘边替你暖着。"
    elseif info.reason == "water" then
        return "喝口温水吧，手脚暖和起来才好继续忙。"
    elseif info.reason == "work_streak" then
        return "坐太久容易发凉，起来伸个懒腰活动一下吧。"
    end
end)
