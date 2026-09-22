# 写一个 mod

> mod 让猫多说几句、多做几件事，不用改 VooCat 的代码。一个 mod 是一个文件夹，里面一份清单、一个入口脚本，想加什么素材就放什么。

## 五分钟上手

新建一个文件夹，比如 `night-owl`，里面放两个文件。

`mod.toml`：

```toml
id = "night-owl"
name = "夜猫子"
version = "0.1.0"
description = "深夜每半小时催主人去睡"
permissions = ["speak", "act", "state"]
```

`init.lua`：

```lua
voocat.every(30, function()
    local hour = tonumber(string.sub(voocat.state().local_time, 1, 2))
    if hour >= 23 or hour < 5 then
        voocat.say("主人，都 " .. hour .. " 点多了，去睡吧。")
        voocat.act("stretch")
    end
end)
```

把这个文件夹放进数据目录的 `mods` 里，Windows 上是 `%APPDATA%\VooCat\mods\`。运行中的实例执行 `voocat mod reload` 就装上，或者重启实例。

先检查再装：`voocat mod check <文件夹>` 不起实例，把它装一遍，报出登记了什么，装不上就说出原因。装上以后 `voocat mod list` 看实例里的样子，没装上的也在这里，带着原因。

仓库的 `examples/mods/` 里有两个完整的例子，`night-owl` 与 `polite-cat`。

## mod 能做什么

mod 碰不到猫的内部状态，也碰不到系统。它能做的是三件事：读一份现状，在几个时机被叫到，交出一串意图让猫去做。

| 想做的事 | 用什么 |
|---|---|
| 让猫定时做点什么 | `voocat.every(分钟, 函数)` |
| 猫要说话之前改它的话 | `voocat.on("speech", 函数)` |
| 猫察觉到一件事时做反应：主人回来、换了在用的软件、连续工作满一刻钟、睡眠唤醒 | `voocat.on("signal", 函数)` |
| 给大模型加一项本事，主人聊天时它会自己调 | `voocat.tool{...}` |
| 往猫的人设里加几句 | `voocat.persona{...}` |

交出去的意图有四种：`voocat.say` 说话，`voocat.act` 做动作，`voocat.set_reminder` 加定时提醒，`voocat.remember` 记下关于主人的一件事。

猫一次只说一句话。mod 让它说话时它正在说别的，这句排在后面，等气泡空出来再说，最多排四句。大模型对某句话的换说法晚到了、气泡里已经是 mod 的话时，那句换说法就不说了。

## 清单 `mod.toml`

| 字段 | 必填 | 说明 |
|---|---|---|
| `id` | 是 | 小写字母、数字与连字符，2 到 32 个字符，开头是字母。要和文件夹同名 |
| `name` | 是 | 给人看的名字，最多 40 个字 |
| `version` | 是 | 形如 `1.0.0` |
| `description` | | 一句话说它做什么 |
| `author` | | |
| `permissions` | | 这个 mod 要用的权限，见下表 |
| `entry` | | 入口脚本，默认 `init.lua`，只能是本目录下的文件名 |
| `budget.instructions` | | 一次回调最多执行的指令数，默认 50 万，范围 1 万到 500 万 |
| `budget.memory_mb` | | Lua 堆的上限，默认 8，范围 1 到 32 |

写错的字段名会直接报错，不会被悄悄忽略。

## 权限

没声明的权限，对应的函数一调就报错，报错里会写缺哪个。

| 权限 | 解锁 |
|---|---|
| `speak` | `voocat.say` |
| `act` | `voocat.act` |
| `reminders` | `voocat.set_reminder` |
| `memory` | `voocat.remember` |
| `state` | `voocat.state` |
| `assets` | `voocat.read` |
| `appearance` | `voocat.look`，形象包还没开放 |

登记工具、钩子、定时器不需要权限。工具体里能做什么，由这几项决定。

## 入口脚本 `init.lua`

入口脚本只在装 mod 的时候跑一次，用来登记。这时候不能做事：`voocat.say` 这些要在登记的函数里调。

```lua
voocat.tool {
    name = "compliment",                         -- 小写字母、数字与下划线，最多 29 个字符
    description = "夸主人一句。主人看起来累了的时候用。",  -- 大模型靠它决定调不调
    parameters = {                               -- JSON Schema，可以省略
        type = "object",
        properties = { topic = { type = "string", description = "夸哪方面" } },
    },
    run = function(args)                         -- 大模型调它的时候跑
        voocat.say("主人" .. (args.topic or "今天的样子") .. "，真棒。")
    end,
}
```

工具在大模型那边的名字带 mod 前缀：`polite-cat__compliment`。前缀与工具名之间是两个下划线，不用点，OpenAI 兼容接口的函数名不许带点。没给参数时 `args` 是一张空表。

想自己试一个工具：`voocat sim-tool --name polite-cat__compliment --args '{"topic":"代码"}'`，走的是大模型调它的同一条路。

## 回调里能用的

```lua
voocat.say(话)                         -- 最多 200 个字，气泡里只放得下 48 个字
voocat.act("stretch" | "pounce" | "drink" | "eat")
voocat.set_reminder { text = "...", every_minutes = 45, from = "9:00", to = "18:00" }
voocat.remember("主人中午常吃外卖")     -- 最多 200 个字
voocat.state()                        -- 现状，见下
voocat.read("icon.png")               -- 读本 mod 目录里的文件，返回字节串
```

`from` 与 `to` 要么都给要么都不给。`every_minutes` 在 5 到 1440 之间。

`voocat.state()` 返回：

| 字段 | 说明 |
|---|---|
| `presence` | `active`、`idle`、`away`、`locked`、`disconnected` |
| `behavior` | 猫此刻在做什么的中文名，比如“发呆”、“追着鼠标跑” |
| `local_time` | 本地时间，形如 `13:05`。不叫 `local`，那是 Lua 的关键字 |
| `needs` | `hunger`、`thirst`、`fatigue`、`weight`、`happiness`，0 到 100 |
| `mood` | -1 到 1 |
| `focus` | 主人在用的软件与类目，没有就是 `nil`。只有软件名，没有窗口标题 |
| `work_minutes` | 主人连续工作了多少分钟 |

现状是进回调之前刷的一份快照。回调里读到的是那一刻，改不了。

`voocat.on("speech", 函数)` 的函数收到 `{ reason = "water", text = "该喝水啦" }`。返回一个字符串就把这句换掉，返回 `nil` 就不动。几个 mod 都返回了，装在前面的说了算。`reason` 有：`returned`、`work_streak`、`resumed`、`water`、`morning`、`reminder`、`hungry`、`thirsty`、`petted`。

`voocat.on("signal", 函数)` 的函数收到 `{ name = "returned", detail = { minutes = 95 } }`。`name` 有：

| name | `detail` 里的字段 |
|---|---|
| `presence` | `from`、`to` |
| `returned` | `minutes`，离开了多久 |
| `focus` | `from`、`to`，软件类目 |
| `work_streak` | `minutes` |
| `resumed` | `minutes`，睡了多久 |
| `booted` | |
| `session` | `event`：`lock`、`unlock`、`connect`、`disconnect`、`suspend`、`resume`、`boot` |

`voocat.every(分钟, 函数)` 从装上的那一刻起算，范围 1 到 1440 分钟。重载 mod 后从头计时。电脑睡醒后到点的定时器只跑一次，不会把睡着的这段时间补着跑完。

## 沙箱

mod 跑在自己的 Lua 5.4 里，一个 mod 一个实例，全局表互相看不见。标准库只有 `table`、`string`、`utf8`、`math`。没有 `io`、`os`、`require`、`dofile`、`load`、`coroutine`，没有网络。要读文件只能用 `voocat.read` 读自己目录里的。

跑飞了有四道闸：

- 指令预算用完，这次回调作废，报错“指令预算用完”。
- 内存超过上限，Lua 自己报内存不够。
- `string.find` 这类模式匹配，被查的字符串超过 8 KB 直接拒掉。模式匹配跑在 C 里，病态模式配长文本能把猫卡住。
- 一次回调出错只作废这一次。连续错五次，这个 mod 停到下次 `voocat mod reload`。

一次回调里最多交出 8 个意图。回调中途出错，它已经交出的意图全部丢掉，不会做一半。

出错的回调与停用的 mod 都记在实例日志的 `mod` 行里，`voocat mod list` 也标出已停用的与原因。

## 分发

把整个文件夹打成 zip 发给别人，对方解压进 `mods` 目录。`voocat mod list` 能看到就是装上了。

装别人的 mod 之前看一眼 `mod.toml` 的 `permissions`：要 `memory` 的能改猫对主人的记忆，要 `reminders` 的能加提醒。没有声明的权限它用不了。
