# 写一个 mod

> mod 让猫多说几句、多做几件事，不用改 VooCat 的代码。一个 mod 是一个文件夹，里面一份清单 `mod.toml`，加上入口脚本 `init.lua` 或声明式台词池 `pools.toml`（v2 内容包可以零 Lua 脚本），想加什么素材就放什么。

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

如果只想叠加台词、不想写 Lua，可以直接用 Mod v2 声明式内容包（`mod.toml` + `pools.toml`，无需 `init.lua`），详见下文「声明式台词池 `pools.toml`」与仓库示例 `examples/mods/cozy-lines-v2/`。

也可以直接用脚手架生成模板：`voocat mod init <id> [--template lua|pools|sprites]`（默认 `lua`，创建带清单与入口脚本的 v1 目录；`pools` 与 `sprites` 为零 Lua 的 Mod v2 模板，其中 `sprites` 附带 `32×16` 两帧占位 `assets/idle.png`）；需要编辑器校验清单时可运行 `voocat mod schema [--out 路径]`（仓库同时附带 `docs/mod.schema.json`）。

先检查再装：`voocat mod check <文件夹> [--smoke]` 不起实例，把它装一遍，报出登记了什么，装不上就说出原因（只装这一个文件夹，旁边的 mod 不跑）。若包含 `sprites.toml`，会同步执行真实 PNG 序列帧解码校验，并在非空时额外输出 `序列帧 <key>（<frames> 帧 @ <fps> fps）`；加上 `--smoke` 会在临时隔离目录内用脱敏模拟快照运行离线冒烟（依次触发 speech、signal 与定时器回调）。只读检查期间 `voocat.kv` 仅走内存，不会向源目录或上级目录落盘 `.kv/`。

然后把文件夹放进数据目录的 `mods` 里，Windows 便携默认是 `<exe_dir>\data\mods\`（数据根目录按 `VOOCAT_HOME` → `data-dir.txt` → `<exe_dir>\data` → 旧用户目录回退顺序解析，首次启动会自动迁移旧目录数据）。对运行中的实例执行 `voocat mod reload` 就装上，或者重启实例。

装上以后 `voocat mod list` 看实例里的样子，没装上的也在这里，带着原因。一个实例最多装 32 个 mod，多了的按目录名排序靠后不装，同样在这里带着原因。

仓库的 `examples/mods/` 里有 7 个完整的例子：`night-owl` 定时催主人去睡，`polite-cat` 改喝水提醒的话、给大模型加一项本事，`shadow-cat`、`winter-snow`、`summer-soda` 换一身配色，`cozy-lines-v2` 演示零 Lua 脚本的声明式 v2 台词扩展包，`pixel-cat-v2` 演示零 Lua 脚本的声明式 PNG 序列帧形象包。

## mod 能做什么

mod 碰不到猫的内部状态，也碰不到系统。它能做的是三件事：读一份脱敏现状（和自己的私有持久化 KV），在几个时机被叫到，交出一串受控意图让猫去做；也可以直接通过 `pools.toml` 以纯声明式方式扩展台词池。

| 想做的事 | 用什么 |
|---|---|
| 让猫定时做点什么 | `voocat.every(分钟, 函数)` |
| 猫要说话之前改它的话 | `voocat.on("speech", 函数)` |
| 零 Lua 叠加或替换场景台词 | `pools.toml`（Mod v2） |
| 猫察觉到一件事时做反应：主人回来、换了在用的软件、连续工作满一刻钟、睡眠唤醒 | `voocat.on("signal", 函数)` |
| 给大模型加一项本事，主人聊天时它会自己调 | `voocat.tool{...}` |
| 往猫的人设里加几句 | `voocat.persona{...}` |
| 换猫的配色 | `voocat.look{...}` |
| 持久化保存本 mod 自己的小状态 | `voocat.kv.{get,set,delete,keys}`（Mod v2） |

交出去的受控意图有五类：`voocat.say` 说话（支持普通/交互/常驻三档气泡），`voocat.act` 做大动作，`voocat.micro` 触发白名单微动作，`voocat.set_reminder` 加定时提醒，`voocat.remember` 记下关于主人的一件事。

猫一次只说一句话。mod 让它说话时它正在说别的，这句排在后面，等气泡空出来再说，最多排四句。大模型对某句话的换说法晚到了、气泡里已经是 mod 的话时，那句换说法就不说了。

## 清单 `mod.toml`

| 字段 | 必填 | 说明 |
|---|---|---|
| `id` | 是 | 小写字母、数字与连字符，2 到 32 个字符，开头是字母。要和文件夹同名 |
| `name` | 是 | 给人看的名字，最多 40 个字 |
| `version` | 是 | 形如 `1.0.0` |
| `description` | | 一句话说它做什么 |
| `author` | | 作者署名 |
| `permissions` | | 这个 mod 要用的权限，见「权限」一节 |
| `entry` | | 入口脚本，默认 `init.lua`，只能是本目录下的 `.lua` 文件名；若目录含 `pools.toml` 且未提供入口脚本，可零 Lua 加载 |
| `budget.instructions` | | 一次回调最多执行的指令数，默认 50 万，范围 1 万到 500 万 |
| `budget.memory_mb` | | Lua 堆的上限，默认 8，范围 1 到 32 |
| `api_version` | | 清单协议版本，支持 `1` 或 `2`，默认 `1`（v1 清单完全向后兼容） |
| `priority` | | 加载优先级，范围 `-1000..=1000`，默认 `0`，数值越大越靠前 |
| `load_after` | | 拓扑排序提示：声明本 mod 应在指定 id 列表之后加载；不能依赖自身或重复 |
| `conflicts` | | 冲突声明：声明与哪些 id 互斥；不能与自身冲突或重复 |
| `capabilities` | | 可选能力标签白名单，允许项：`speech`、`look`、`pools`、`sprites`、`tools`、`timers`、`persona`、`signal`、`assets` |

写错的字段名会直接报错，不会被悄悄忽略。省略 v2 字段的旧清单默认按 `api_version = 1`、`priority = 0`、`load_after = []`、`conflicts = []`、`capabilities = []` 解析，与 v1 行为保持完全一致。

### 多 mod 加载排序与冲突隔离（Mod v2）

同时装了多个 mod 时，宿主按以下确定性规则编排加载顺序（实现见 `crates/whisker-mod/src/host/order.rs`）：

1. **双向冲突隔离**：只要任一方在 `conflicts` 中声明了对方，冲突即生效；按排名靠前者胜出，后置项被隔离跳过，并在装载报告与 `voocat mod list` 中给出明确中文原因。
2. **拓扑 `load_after` 顺序**：遵守 `load_after` 声明的先后关系；若所列目标未安装或已被冲突跳过，则宽容忽略，不阻断加载。
3. **优先级与稳定决胜**：同一就绪层内按 `priority` 降序排列（越大越靠前）；同优先级下盘上 mod 优先于内置 mod；盘上 mod 按 `id` 字典序升序决胜（纯 v1 默认退化为字母序）。
4. **环路安全兜底**：若 `load_after` 构成依赖环路，宿主记录告警并按优先级与字母序安全兜底加载，绝不死循环。

## 声明式台词池 `pools.toml`（Mod v2）

只需要扩展或替换台词时，可以在 mod 根目录放一份 `pools.toml`，无需编写 `init.lua`（完整示例见 `examples/mods/cozy-lines-v2/`）。

```toml
[petted]
mode = "append"
lines = [
    "呼噜……手心暖烘烘的。",
    { text = "尾巴轻轻勾住你指尖。", weight = 3 },
]

[morning]
mode = "replace"
lines = ["早安，今天也慢慢来。"]
```

- **叠加策略 `mode`**：`append`（默认）向合并池追加条目；`replace` 清空此前先载入的该原因键条目并替换为当前 mod 的条目。
- **条目写法 `lines`**：支持纯字符串（默认 `weight = 1`）与 `{ text = "...", weight = N }` 混合写法，`weight` 范围为 `1..=100`，单条台词最多 200 字。
- **权重与防连续重复**：宿主按加载顺序合并各 mod 的 `pools.toml`；抽样时按权重确定性抽取，候选条目 `>= 2` 条时自动跳过上一条以避免连续重复。
- **与 Lua 钩子协同**：在 `speech` 触发时，Lua `speech` 钩子优先执行；若无钩子改写，再回落到合并后的声明式台词池。
- **资源边界**：`pools.toml` 上限 **128 KiB**（不跟符号链接）；单个 mod 最多 **64** 个原因键；每个原因键最多 **256** 条台词。

## 声明式序列帧形象包 `sprites.toml`（Mod v2）

想用自定义 PNG 横向序列帧替换特定行为的外观、又不想写 Lua 脚本时，可在 mod 根目录放一份 `sprites.toml` 并在 `mod.toml` 中声明 `capabilities = ["sprites"]`（完整零 Lua 示例见 `examples/mods/pixel-cat-v2/`）：

```toml
[idle]
file = "assets/idle.png"
frames = 2
fps = 4
anchor_x = 0
anchor_y = 0
```

- **字段说明**：按英文行为键分节（允许 `[a-z0-9_-]`，如 `idle`、`walk`、`sleep`）；`file` 为相对本 mod 目录的 `.png` 路径；`frames` 为横向帧数（`1..=64`，整图宽度须能被 `frames` 整除）；`fps` 为帧率（`1..=60`，默认 `8`）；`anchor_x` / `anchor_y` 为相对画布中心的像素偏移（默认 `0`）。
- **优雅回落**：未在 `sprites.toml` 中覆盖的行为自动回落至现有矢量骨架渲染；单条条带读取或解码失败仅记录非致命告警，不阻塞实例启动。
- **安全与资源闸**：`sprites.toml` 上限 **64 KiB**；单 mod 最多 **16** 条条带；严格校验相对路径（禁止 `..`、绝对路径、盘符、反斜杠与符号链接）；单张 PNG 体积上限 **512 KiB**；PNG 解码前先校验 8 字节文件头魔数 `\x89PNG\r\n\x1a\n` 与紧随其后的首块 `IHDR`（长度 13）宽高，并通过字节预算预检拦截宽高超 **4096** 或总 RGBA 像素内存超 **4 MiB** 的解压内存炸弹，再校验整图宽度能被 `frames` 整除。

## 权限

没声明的权限，对应的函数一调就报错，报错里会写缺哪个。

| 权限 | 解锁 |
|---|---|
| `speak` | `voocat.say`；speech 钩子交回一句新话也是说话 |
| `act` | `voocat.act`、`voocat.micro` |
| `reminders` | `voocat.set_reminder` |
| `memory` | `voocat.remember` |
| `state` | `voocat.state` |
| `assets` | `voocat.read` |
| `appearance` | `voocat.look` |

登记工具、钩子、定时器、人设、使用 `voocat.kv` 读写自身私有存储以及加载声明式 `pools.toml` 不需要额外权限。钩子与工具体里能对外做什么，由上面几项决定。

## 入口脚本 `init.lua`

入口脚本只在装 mod 的时候跑一次，用来登记。这时候不能做事：`voocat.say` 这些要在回调里调。

```lua
voocat.tool {
    name = "compliment",                         -- 小写字母、数字与下划线，开头是字母，最多 29 个字符
    description = "夸主人一句。主人看起来累了的时候用。",  -- 必填，最多 300 个字，大模型靠它决定调不调
    parameters = {                               -- JSON Schema，可以省略
        type = "object",
        properties = { topic = { type = "string", description = "夸哪方面" } },
    },
    run = function(args)                         -- 大模型调它的时候跑
        voocat.say("主人" .. (args.topic or "今天的样子") .. "，真棒。")
    end,
}
```

工具在大模型那边的名字带 mod 前缀：`polite-cat__compliment`。前缀与工具名之间是两个下划线，不用点，OpenAI 兼容接口的函数名不许带点。没给参数时 `args` 是一张空表。一个 mod 最多登记 16 个工具，`parameters` 写成 JSON 最多 8 KB。

想自己试一个工具：`voocat sim-tool --name polite-cat__compliment --args '{"topic":"代码"}'`，走的是大模型调它的同一条路。

`voocat.persona{...}` 的 `traits` 与 `style` 各最多 200 个字，至少给一个。一个 mod 最多调 4 次。

## 回调里能用的

```lua
voocat.say(话)                         -- 普通短暂气泡（最多 200 字，气泡里只放得下 48 个字）
voocat.say(话, "interactive" | "ack")  -- Mod v2：指定气泡交互档位（"passive" | "interactive" | "ack"）
voocat.act("stretch" | "pounce" | "drink" | "eat")
voocat.micro("ear_twitch")             -- Mod v2：触发白名单内的受控微动作（需 act 权限）
voocat.set_reminder { text = "看看远处", every_minutes = 45, from = "9:00", to = "18:00" }
voocat.remember("主人中午常吃外卖")     -- 最多 200 个字
voocat.state()                        -- 脱敏只读现状快照，见下
voocat.read("icon.png")               -- 读本 mod 目录里的文件，返回字节串，单个文件最大 4 MB
```

`from` 与 `to` 要么都给要么都不给。`every_minutes` 在 5 到 1440 之间，`text` 最多 80 个字。

一次回调里最多交出 8 个意图。

### 受控气泡档位与微动作白名单（Mod v2）

- **`voocat.say(text[, kind])`**：省略第二参数或传 `"passive"` 为普通短暂气泡；传 `"interactive"` 为交互气泡；传 `"ack"` 为需点击确认的常驻气泡（对应内核 `SpeechKind::AckRequired`）。所有档位均受引导期/离场期门控、隐私捂眼期延后与最多排 4 句的不覆盖队列保护，绝不顶掉正在显示的气泡。
- **`voocat.micro(id)`**：需要 `act` 权限，仅接受白名单内的微动作 id（支持下划线或连字符写法，如 `"ear_twitch"` 或 `"ear-twitch"`），不在白名单直接报错；在引导期、离场期或隐私捂眼期间自动静默跳过。白名单共 27 项：
  `ear_twitch`、`scruff_struggle`、`held_curl`、`sneeze`、`stumble`、`tail_glance`、`dream_kick`、`keyboard_mash`、`groom_pause`、`ledge_dangle`、`head_tilt`、`slow_blink`、`paw_shake`、`ear_flatten`、`tail_wrap`、`nose_lick`、`back_ripple`、`loaf_tuck`、`whisker_splay`、`chirp_chatter`、`cheek_rub`、`tail_tip_flick`、`ear_swivel`、`paw_tuck_shift`、`chin_stretch`、`nose_twitch`、`shoulder_roll`。

### 私有持久化存储 `voocat.kv`（Mod v2）

每个 mod 拥有完全隔离的私有键值存储，用于跨重启保存轻量状态（如自定义计数、上次触发标记），其他 mod 无法读写：

```lua
local count = tonumber(voocat.kv.get("greet.count") or "0") + 1
voocat.kv.set("greet.count", tostring(count))
local all_keys = voocat.kv.keys()      -- 返回有序键名数组
local removed = voocat.kv.delete("old.key") -- 存在并删除返回 true，否则 false
```

- **落盘路径**：盘上 mod 自动原子持久化至 `<mods_root>/.kv/<mod_id>.json`（先写临时文件再 `rename` 替换，防半写损坏）；内置 mod 或无磁盘目录时自动退化为内存存储。
- **资源闸**：
  - 单个 mod 最多 **64** 个键；
  - 键名长度 1 到 **64** 字节，仅允许 ASCII 字母、数字、`.`、`_`、`-`（`[a-zA-Z0-9._-]`）；
  - 单个值为 UTF-8 字符串，最长 **2048** 字节；
  - 单个 mod 序列化后的 JSON 总大小不超过 **64 KiB**。

### 只读现状快照 `voocat.state()`

`voocat.state()` 返回进回调前刷新的只读脱敏快照（回调里改不了）：

| 字段 | 说明 |
|---|---|
| `presence` | `active`、`idle`、`away`、`locked`、`disconnected` |
| `behavior` | 猫此刻在做什么的中文名，比如“发呆”、“追鼠标” |
| `behavior_key` | Mod v2：猫当前行为的稳定英文键（如 `idle`、`walk`、`sleep`、`chase`、`pounce`、`stretch`、`groom`、`yawn` 等） |
| `local_time` | 本地时间，形如 `13:05`。不叫 `local`，那是 Lua 的关键字 |
| `day_phase` | 当天时段键（如 `morning`、`afternoon`、`evening`、`night`） |
| `needs` | `hunger`、`thirst`、`fatigue`、`weight`、`happiness`，0 到 100 |
| `affect` | Mod v2：情绪三维只读值 `{ joy, fear, anger }` |
| `profile` | Mod v2：猫咪档案 `{ breed, age_months, effective_lively }` |
| `surface` | Mod v2：当前所处支撑面：`"ground"`、`"window_top"`、`"air"` |
| `do_not_disturb` | Mod v2：布尔值，当前是否开启免打扰 |
| `pomodoro` | Mod v2：番茄钟状态 `{ phase, paused, quiet_focus }`（`phase` 为 `"idle"` / `"focus"` / `"short_break"` / `"long_break"`） |
| `mood` | -1 到 1 |
| `focus` | 主人在用的软件名与类目 `{ app, category }`，没有就是 `nil`。**严禁包含原始窗口标题或可执行文件路径** |
| `work_minutes` | 主人连续工作了多少分钟 |

### speech 钩子：话不由内核定

内核只决定猫什么时候想说话、想说的是哪一类，话本身是内置 mod `default-lines` 的 speech 钩子给的。想改猫的说话风格，不用动内核：在 speech 钩子里交回一句新话、通过 `pools.toml` 叠加/替换，或者整个换掉默认台词。后者见下一节。

`voocat.on("speech", 函数)` 的函数收到 `{ reason, text, detail }`。`reason` 是想说的那一类，`text` 是内核自带的话，只有手动提醒才有内容，`detail` 是这一类附带的脱敏字段（所有类型均附带 `day_phase`）：

| reason | `detail` 里的字段 | 什么时候 |
|---|---|---|
| `returned_lunch`、`returned_dinner` | `minutes`、`day_phase` | 午饭、晚饭时段回来 |
| `returned_long`、`returned` | `minutes`、`day_phase` | 出去久了、一般出门回来 |
| `work_streak` | `minutes`、`day_phase` | 连续工作满刻度 |
| `resumed` | `minutes`、`day_phase` | 睡眠唤醒 |
| `water` | `day_phase` | 到点提醒喝水 |
| `morning` | `day_phase` | 一天的第一次照面 |
| `reminder` | `id`、`day_phase` | 手动设的定时提醒，`text` 是主人写的那句 |
| `hungry`、`thirsty` | `day_phase` | 猫自己饿了渴了 |
| `petted` | `action`（`pet`、`eat`、`drink`、`play`、`snack`）、`day_phase` | 主人摸了它、喂了它 |
| `held_calm`、`held_struggle`、`dropped`、`sneeze`、`stumble`、`tail_glance`、`type_mash`、`groom_pause`、`groom`、`yawn`、`dizzy` | `day_phase`、`focus_category`、`work_minutes`、`surface`、`pomodoro_phase` | 动作风味插曲（`Flavor`），偶发自言自语 |

返回一个字符串就把这句换掉，返回 `nil` 就让后面的 mod 接着挑，默认台词排在你后面。几个 mod 都返回了，装在前面的说了算。交回新话要 `speak` 权限。一个 mod 每种事件最多挂 8 个钩子。

`Flavor` 类插曲附带的脱敏微上下文仅包含 `focus_category`（前台软件类目标签或 `nil`）、`work_minutes`、`surface` 与 `pomodoro_phase`，**严禁透传原始窗口标题或可执行文件路径**；它不送大模型，不套用 5 秒改写最小时长，不覆盖已有气泡也不唤醒睡着的猫；回调里调用 `voocat.say`、`voocat.act`、`voocat.micro`、`voocat.remember`、`voocat.set_reminder` 产生的副作用意图会被全部丢弃。

### signal 钩子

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

### 定时器

`voocat.every(分钟, 函数)` 从装上的那一刻起算，范围 1 到 1440 分钟，一个 mod 最多登记 8 个。重载 mod 后从头计时。电脑睡醒后到点的定时器只跑一次，不会把睡着的这段时间补着跑完。

## 内置的 mod 与停用

猫的默认台词是编在程序里的内置 mod `default-lines`，`voocat mod list` 里标着“内置”。它和装在盘上的 mod 是一回事，只是盘上没有它的目录：

- 在 `mods` 里放一个 id 相同的目录，就用你那份，默认台词整个换成你写的。
- `voocat mod disable <id>` 停用它，`voocat mod enable <id>` 恢复。盘上的 mod 一样能停，停用不删文件，记号是 `mods` 目录里一个叫 `<id>.disabled` 的空文件。实例在跑的话，命令会顺手让它重载。停用 `default-lines`，猫就只剩动作。

## 改配色

```lua
voocat.look {
    fur = "#5b5f7a",      -- 主体
    stripe = "#474a63",   -- 花纹
    far = "#50536d",      -- 远侧的两条腿
    cream = "#c9cbdb",    -- 肚子与脸
    outline = "#1e2030",  -- 描边
    pink = "#c98a9a",     -- 耳朵里面
    eye = "#f4d35e",      -- 眼睛
    blush = "#a9738a",    -- 腮红
}
```

只能改这八个颜色，形状还是那只猫。颜色写成 `#RRGGBB` 或三位的 `#RGB`，至少给一个。不认识的名字、不是颜色的值，`voocat mod check` 会指名道姓地报出来；装进实例时写错的配色不用，猫还是橘的，实例日志的 `mod` 行里有一句警告。几个 mod 都改配色时，装在前面的说了算。要 `appearance` 权限，只能在 `init.lua` 里调。

## 给宿主的表

`voocat.tool` 的 `parameters`、`voocat.persona`、`voocat.set_reminder` 的参数都要转成 JSON 交给宿主。表里的键只能是字符串，或者从 1 连着排的整数；数组与具名项不能混在一张表里。空表当成空对象，表不能引用自己。

## 沙箱

mod 跑在自己的 Lua 5.4 里，一个 mod 一个 Lua VM，全局表互相看不见。标准库只有 `table`、`string`、`utf8`、`math`，加上 `pairs`、`pcall`、`getmetatable`、`setmetatable` 这些基础函数。没有 `io`、`os`、`require`、`dofile`、`load`、`coroutine`，没有网络。要读文件只能用 `voocat.read` 读自己目录里的，符号链接不读。

跑飞了有这几道闸。任何一道拦下来都是这次回调作废，它已经交出的意图全部丢掉，不会做一半：

- 指令预算用完，报错“指令预算用完”。
- 一次回调跑超过 100 毫秒。排一张大表、复制一条长串这类活在 C 里做，只算几条指令，光数指令拦不住。
- 内存超过上限，Lua 自己报内存不够。
- 模式匹配的步数用完，报错“模式匹配走的步数太多”。`string.find`、`match`、`gmatch`、`gsub` 走模式的匹配不在 C 里跑，病态模式配长文本走不了几步就被截住。被查的字符串超过 8 KB 不给走模式；字面查找不受限，`string.find` 的模式里没有特殊字符，或者第四个参数给了 `true`，就是字面查找。

闸抛出的错 `pcall` 接不住，会一路抛到回调外面，所以 `while true do pcall(f) end` 这种写法在预算用完之后也停得下来。`pcall` 接得住的其他错是一句话的字符串。

`__gc` 不能用。Lua 跑析构函数的时候这些闸都不管用，析构函数里一个死循环就能把整只猫卡住。要清理用 `<close>`。

回调出错只作废那一次。连续错五次，这个 mod 停用到下次 `voocat mod reload`，它登记的工具同时从大模型的工具表里撤走。钩子与定时器出过的错记在实例日志的 `mod` 行里，工具的错记在 `tool` 行里。`voocat mod list` 标出已停用的 mod 与原因。

## 分发

`voocat mod export <id> --out 夜猫子.zip` 把装着的一个 mod 打成 zip。不给 `--out` 就是当前目录下的 `<id>.zip`。目标已经有了就不盖，要盖加 `--force`。

`voocat mod import 夜猫子.zip` 把包装进 `mods` 目录。包里可以是 mod 文件夹本身，也可以像从 GitHub 下载下来那样外面套一层文件夹，旁边跟着 `__MACOSX`、说明文件都不碍事，认的是带 `mod.toml` 的那一层。装进去的目录名按清单里的 `id` 起，不按文件夹的名字。

- 同一个 id 已经装着时不盖，加 `--force` 才换。
- 装完当场验一遍。装不上的会撤回：新装到哪就删到哪，换掉的那个旧版原样放回。
- 上次装到一半进程没了，旧版留在 `.replaced-` 开头的目录里。下次装同一个 id 时它先被放回去。
- 包最多 64 MB，里面最多 200 个文件，单个解开最大 4 MB，全部加起来最大 16 MB。压缩包里往外爬的路径、绝对路径、符号链接、Windows 的设备名，一律拒收，盘上不留东西。路径里的反斜杠当成目录分隔符，Windows PowerShell 5.1 的 `Compress-Archive` 打出来的包就是这么写的。
- `.zip` 导入在中央目录文件名不是合法 UTF-8 时，支持回退解析 Info-ZIP `0x7075` Unicode Path Extra Field（校验 `version == 1` 与原始字节 CRC-32），解码后的路径仍须完整通过上述路径安全门禁，零绕过。
- 实例在跑的话，装完顺手重载。实例用 `--id` 选，不给是 `cat-1`，`disable`、`enable` 一样。

也可以手动把文件夹打成 zip 发给别人，对方解压进 `mods` 目录。`voocat mod list` 能看到就是装上了。

装别人的 mod 之前看一眼 `mod.toml` 的 `permissions`：要 `memory` 的能改猫对主人的记忆，要 `reminders` 的能加提醒。没有声明的权限它用不了。
