-- 夜猫子：过了 23 点，每半小时催一次主人去睡。
-- 状态里的 local_time 是 "HH:MM"，取小时数判断。

local function hour_now()
    local state = voocat.state()
    return tonumber(string.sub(state.local_time, 1, 2))
end

voocat.every(30, function()
    local hour = hour_now()
    if hour >= 23 or hour < 5 then
        voocat.say("主人，都 " .. hour .. " 点多了，去睡吧，我替你看着电脑。")
        voocat.act("stretch")
    end
end)
