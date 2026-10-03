# 架构

> 给 AI 和新读者的地图：先用 `AGENTS.md` 任务路由定位，再按需跳读下方章节。索引由 `cargo run -p xtask -- index` 生成，别手改表格。
>
> **章节速查**：§1 分层与所有权 · §2 时间与帧率 · §3 控制协议 · §4 感知 · §5 行为/骨骼/数值 · §6 心思与档案 · §7 大模型 · §8 mod · §9 构建部署 · §10 硬红线与暗坑 · §11 文件索引

## 1. 分层与数据边界

内核是单线程确定性状态机，数据单向流动：

```
窗口消息 / 节拍 / 控制通道 ──Event──▶ whisker-core 的 World ──Effect──▶ 运行时执行
                                              ▲     │
                                    mod 与大模型也走同一对 Event / Effect
```

| 层 | crate | 能依赖 | 不能做 |
|---|---|---|---|
| 内核 | whisker-core | 无（零外部依赖） | 碰文件、网络、窗口。`Pose` 与 `RigPose` 放这里，是内核算出来的状态 |
| 渲染 | whisker-render | core | 碰 OS，决定什么时候画 |
| 契约 | whisker-platform | core、render | 出现任何 OS 类型。`Surface` 与 `ControlListener` 是运行时认得的全部平台能力 |
| 平台层 | whisker-platform-win | platform、render、core、windows crate | 写业务判断，只翻译事实与执行效果 |
| 产品 | voocat | 以上全部 | 把业务写进命令文件。主循环在 `runtime` |
| 大模型 | whisker-llm | 无内部 crate（`ureq`、`serde`、`serde_json`） | 碰 OS、碰内核。唯一调用方是 `voocat/src/runtime/brain.rs`，见第 7 节 |
| mod | whisker-mod | 无内部 crate（`mlua`、`serde`、`serde_json`、`toml`、`flate2`） | 碰 OS、碰内核。mod 只能交意图，唯一调用方是 `voocat/src/runtime/mods.rs`，见第 8 节 |

运行时主循环在 `voocat/src/runtime`，每一轮做三件事：

1. `surface.pump` 等窗口消息，超时值取自内核的 `ms_until_wake`。
2. 把控制请求、窗口事件、节拍依次翻成 Event 喂给 `World`。
3. 逐个执行 Effect：挪窗、切穿透、抓鼠标、渲染上屏、弹菜单、把说话意图先问 mod 再转给大模型、退出。

一拍喂完之后把心思看过的信号取出来转给订阅了的 mod，再看 mod 的定时器到没到点，最后把排队的 mod 的话放出来，见第 8 节。

每轮处理完控制请求先 `poll_brain` 取回大模型已经到了的回复，再收窗口事件、喂节拍。主循环从不为网络等待，回复怎么回来见第 7 节。

数据所有权：

- 位置、穿透状态、动画状态归 `World`，只有主线程能改。
- 最近一帧的像素归运行时，命中测试用它。
- 控制通道的线程只做转发。回复由主循环生成，管道线程最多等 5 秒。
- 会等锁或耗时的事交后台线程做（`runtime/worker.rs`），目前包含加提醒与开箱第四幕大模型探活。结果经 channel 回主循环收尾，主循环上没有会等上一秒以上的调用。
- 跨实例的数据归共享目录，传感器中枢是唯一写者。
- 大模型 key 只存全局配置，实例档案里不存。
- mod 的 Lua 状态归 `ModHost`，只有主线程进得去。mod 读到的现状是进回调之前刷的一份快照，回调里拿不到内核，只能交意图。

## 2. 时间与帧率

- `MonoMs`：进程内单调毫秒，只用于间隔与超时。
- `UnixMs`：墙钟毫秒，用于落盘与时间语义。内核的墙钟由启动时刻加单调流逝推算，系统时间被回拨也不会倒流。
- 本地日与本地时刻由 `local_parts(unix, offset)` 算，偏移由平台层按时刻给出，内核不算时区。
- 帧率不固定。`World::ms_until_wake` 给出下一次醒来的时间：动作、拖拽、坠落、落地特效、骨架回弹、开箱与眨眼约 60 帧（16 ms），醒着待机约 30 帧（33 ms），深睡约 12 帧（83 ms）；光标距窗口 96 像素内每 16 毫秒轮询一次，远离时每 80 毫秒。

## 3. 控制协议

- 命名管道 `\\.\pipe\voocat-<id>`，一行 JSON 请求换一行 JSON 回复。第一个建出管道的实例独占这个 id，所以同 id 只能起一个实例。
- 正式命令有 status、stop、shot、frame、chat、reload-reminders、reload-settings、mod-list、mod-reload、peer-ping。命令行还有 reminder list|add|remove、settings show|set、instance list|start|stop、llm ping、mod check|import|export|disable|enable、render、bench 与 selftest。管道上的命令定义在 `runtime/control.rs`，独立命令在 `commands/` 下。
- 测试命令都以 `sim-` 开头，往运行时注入事件：sim-cursor、sim-drag、sim-release、sim-focus、sim-idle、sim-session、sim-clock、sim-password、sim-say、sim-action、sim-onboard、sim-text、sim-call。sim-tool 调一个工具，走大模型调工具的同一条路。命令行帮助里有每个的参数。事件回放测试也从这里进。
- 猫说了什么、换了什么行为、调了什么工具都记进实例日志，target 依次是 `say`、`behavior`、`tool`；大模型没回话的原因 target 是 `llm`。气泡只停几秒，轮询状态看不到，复盘要看日志。
- 从 SSH 的 session 0 可以直接连交互会话里实例的管道。

## 4. 感知

感知分两半：平台层采集事实，内核的 `Perception` 攒成现状。

| 事实 | 来源 | 进内核的事件 |
|---|---|---|
| 鼠标移动、点击、滚轮 | 低级鼠标钩子，移动只留最新一处 | `Mouse` |
| 按键，不带键码 | 低级键盘钩子 | `Key` |
| 前台窗口 | WinEvent 钩子报变化，主循环再查进程、标题与外框矩形 | `Focus` |
| 密码框焦点 | 后台 MTA 线程用 UI Automation 只读 `IsPassword` 属性，不读内容 | `PasswordFocus` |
| 空闲时长 | 每拍问一次系统 | `Observe` |
| 锁屏、解锁、远程连接与断开、睡眠与唤醒 | 窗口消息 | `Lifecycle` |
| 可见窗口快照 | 每 3 秒枚举一次 | `Windows` |

- 光标速度拿相隔 8 毫秒到 1 秒的两次采样算。高轮询率的鼠标两拍总在 8 毫秒以内，挨得近的采样先攒着凑够再量，不然速度恒为零，猫永远不盯不追。
- `Perception` 给出在场状态、活跃度、光标速度、当前焦点、连续工作分钟数。在场状态有活跃、发呆、离开、锁屏、远程断开五种，5 分钟没输入算发呆，15 分钟算离开，锁屏与远程断开优先于空闲时长。
- 值得反应的事以 `Signal` 攒在内核里：在场变化、离开后回来、前台类目变化、连续工作满 25 分钟。心思在节拍里先读，`World::take_signals` 只取走心思已经看过的那一段，免得越攒越多。
- 焦点时段短于 2 秒的来回切换并进前一段，不单独成段。定稿的时段变成 `Effect::RecordUsage`。
- 主人离开、锁屏或远程断开后焦点时段结束，这段时间不记到任何窗口上，也不计连续工作。所以断开的会话里要先 `sim-idle --ms 0` 再 `sim-focus`。
- 使用记录由抢到命名锁 `Local\VooCat-UsageWriter` 的实例写进 `shared/usage/usage-日期.jsonl`，保留 90 天。窗口标题会落盘，只留在本机。
- 软件分类是规则表，在 `whisker-core/src/apps.rs`。进程名定大类，浏览器再看标题细分到视频、阅读、聊天。

## 5. 行为与数值

行为层在内核里，`whisker-core/src/behavior.rs`。输入是感知现状、数值与时间，输出是行为、窗口该挪到哪、这一帧的姿态和要说的话。

- 行为有睡（`Sleep`）、发呆（`Idle`）、走动（`Walk`）、盯着鼠标（`Watch`）、追（`Chase`）、扑（`Pounce`）、敲键盘（`Type`）、伸懒腰（`Stretch`）、打招呼（`Greet`）、蹭蹭（`Nuzzle`），共 10 种。累了或醒够随机预算就回窝，猫没耐心。一觉最多睡 6 到 12 分钟。话还挂在头上的时候不起回窝的念头，累坏的猫被叫醒后不会第二拍又睡着。
- 地面线与夹取按窗口所在的那块屏算，`World::area` 给出它；所有屏工作区的并集只是拖动时的活动范围。各屏高度不同时按并集算，猫在矮屏上游走会走到屏幕下沿外面。窗口换了屏，窝搬到新屏的右下角。
- 菜单与外部动作带着发生的时刻进内核。菜单开着的时候不走节拍，拿上一拍的时刻当现在，气泡的截止时刻会落在菜单打开之前。
- 光标离头不到 300 逻辑像素且每秒超过 140 像素，兴趣开始涨；过四分之一先盯着看，涨满就追，追到了扑一下。追 7 秒没追上就算了。
- 追超时或扑过一下之后兴趣清零，一次捕猎到此为止。
- 主人连续活跃 6 秒以上，猫掏出小键盘跟着敲 14 秒，然后歇 90 秒。
- 发呆 9 到 16 秒后起身到附近走一趟。
- 只有发呆与盯着看时猫跟着光标转身。其余行为保持进入时的朝向，内核让动画层与行为层的朝向一致。
- 视线与输密码捂眼在 `whisker-core/src/gaze.rs`：分段注视按活跃与发呆控制占空比，按权重在光标、活动窗口与周围之间切换，光标快动时立刻捕捉，同时提供 `World::look_at` 给开箱铭牌与多猫互动；密码框聚焦时停活动、捂眼、安静、暂停注视与敲键盘，失焦后先从爪缝偷瞄再放爪，不叫醒睡着的猫。
- 数值在 `stats.rs`：饥饿、口渴、疲劳、肥胖、开心、健康、肌肉量七个变量按小时速率积分，变量之间线性牵制，睡觉用另一组速率。积分内部切成不超过 5 分钟的小步，补算几小时与逐帧推进结果一致。基因系数让每只猫节奏不同。
- 姿态在 `pose.rs`：站、坐、趴三种形态，腿、尾、耳、视线、前爪、道具、情绪、项圈与特效强度都是参数。动画层给呼吸、眨眼、视线，行为层改动作部分。
- 骨骼在 `rig.rs`：`RigPose` 与 `RigBlender` 把 `Pose` 映射为 2D 主动布娃娃骨骼（2-Bone 解析 IK 四肢、四节点尾巴与弹簧惯性混合），渲染管线按 `Pose -> RigPose -> cat::draw_rig_at` 绘制。
- 拖拽松手后（`world.rs`）不直接掉到屏幕底边，而是在松手位置下方坠落一小段（`DROP_OFFSET_Y = 44.0` 逻辑像素，乘缩放并夹在 `floor_y` 以内），到达后触发压扁缓冲、临时地面与扬尘渐隐；`behavior.rs` 后续触发自主移动时目标纵坐标仍取 `floor_y`。
- 说话用 `World::say`，`ms` 毫秒后自己收起，超过 48 字截掉加省略号。睡着时先坐起来再说；大模型隔几秒才接话，那时猫可能已经回窝。
- 渲染时窗口上方 96 逻辑像素放气泡，下方 192 是猫。气泡过高会缩字号，最矮字号还放不下就顶着窗口上沿，宁可盖住猫。

## 6. 心思、提醒与档案

规则版的心思在内核 `whisker-core/src/mind.rs`：按规则决定什么时候想说话、想说的是哪一类，把说话意图交出去。话不在内核里，由 mod 的 speech 钩子给，默认台词是内置 mod，见第 8 节。配了大模型时由它接着发挥，见第 7 节。

- 看的是信号、本地时间与数值。最多一拍说一句，两句没人问的话之间至少隔 45 秒。猫自己饿了渴了找人不受这个间隔限制，但自己每 10 分钟才喊一次。
- 喝水每 55 分钟一次，说话时猫自己也喝一口。存档里的喝水时刻落在未来就当没记过，从现在起算，两次启动之间系统时间被回拨过时不至于哑掉。连续工作满 50 分钟提醒起来走走，猫同时伸懒腰。手动提醒按各自的间隔与时间窗。
- 只有主人在时才按时间提醒。提醒到了会把睡着的猫叫醒。
- 解锁与远程连接等于回来。走的时刻是最后一次输入、锁屏或远程断开里最早的那个边界：人已经不在时又锁屏或断开，沿用更早的时刻，中间人没有回来过。离开不到一分钟不打招呼。午饭与晚饭时段回来问吃了什么，出去三小时以上说好久不见。
- 早上好一天一次，只在 5 点到 11 点说，排在喝水提醒前面。电脑重启与睡眠唤醒都有信号，睡眠唤醒超过半小时才提一句。
- 右键菜单有摸头、喂食、喂水、玩一会儿、给零食、调试面板、再看一次开箱、设置、退出（共 9 项，定义在 `world.rs` 的 `MENU_ACTIONS` 与 `MENU_*` 常量）。前五项改数值并让猫说一句开心话。
- 实例档案在 `<数据根>/instances/<id>/profile.json`，存数值、位置、窝、心思进度与关于主人的记忆。每 30 秒与退出时写，先写临时文件再改名。启动时读回，离线时间猫当成睡了一觉补算，最多八小时；电脑重启过就补一个开机信号。运行中睡眠唤醒也补算，一拍的 dt 最多算五秒，不补的话睡一夜数值不动。坏档案改名成 `.broken` 后照常启动。
- 手动提醒在 `<数据根>/config/reminders.json`，命令行改完会通知运行中的实例重读。

## 7. 大模型

接入点在运行时，内核不知道有没有大模型。`whisker-llm` 是 OpenAI 兼容的流式对话与工具调用，预设 DeepSeek 与 GLM。

- 内核只产出说话意图 `Effect::Speak { text, ms, reason }`：`reason` 说明想说的是哪一类；`text` 只有手动提醒才有内容，是主人写的那句，而且内核已经说了。运行时先问 mod 的 speech 钩子要话，再决定要不要让大模型接着说。
- 配了大模型：`runtime/brain.rs` 把身份、此刻的现状、对主人的了解、刚发生的事与能力清单发出去。大模型回了不同的话就换掉气泡，回了和钩子给的一样的话不重复说；回了空就只当它做过事。请求失败时按 `llm_fail.rs` 里与开箱第四幕共用的结果表说话：配置类错误每次启动说一次，临时类错误每小时最多说一次，其余只记日志，聊天失败一律按同表回答；说过失败后第一次成功补一句接通了。
- 没配：`brain` 根本不创建，`Effect::Speak` 只问 mod 的 speech 钩子，不转给谁。
- speech 钩子给的话就是大模型被告知的那句。大模型的换说法晚到时，气泡里正说着别的就不换，宁可不说；气泡里还是钩子给的那句，或者已经收了，才换。被拦下的那句主人看不到，只记进实例日志的 `llm` 行，不另找机会补说。
- 大模型的话经 `clean_speech` 整理成一句：去掉成对包住整句的引号，换行并成空格，再交给 `World::say` 截到 48 字。
- 请求在工作线程里发，结果经 channel 回主循环，工作线程不碰内核。反应与聊天各只许一件在等：大模型慢的时候连来几件事，排成一串会让几分钟前的话这时候才冒出来。
- 能力清单就是工具表 `brain::tool_defs`：伸懒腰、扑、喝、吃、记事、忘事、加提醒。描述里写清楚什么时候用，大模型靠它决定调不调。工具经 `run_tool` 执行，动作走内核的 `Event::Perform` 与 `Event::Action`，不绕过内核。伸懒腰、扑、喝、吃一轮回复里同一种只做一次，一轮回复最多做 16 个工具调用，模型看不到工具结果，拦下的只记日志。猫自带的工具名单在 `driver::BUILTIN_TOOLS`，mod 登记的工具由运行时同步进脑子，见第 8 节。
- 配置在 `<数据根>/config/llm.toml`：`provider`、`model`、`api_key`、`base_url`、`enabled`，写错字段名直接报错。没有配置文件时看环境变量 `ZHIPU_API_KEY`、`DEEPSEEK_API_KEY`，GLM 优先。`enabled = false` 压过环境变量。key 不进日志：`Provider` 的 Debug 是手写的，错误消息里的 key 也换成占位符。
- 人设在 `<数据根>/config/persona.toml`：`name`、`traits`。不写用默认的“团子”。
- 关于主人的记忆是实例档案里的 `memory`，最多 60 条、单条 200 字，读回时也按这个收，每次思考都整份带进提示词。`status` 里叫 `llm.notes`，同一份 JSON 顶上的 `memory` 是进程的内存占用。没配大模型时记忆也存在，配上就能用。聊天历史只留在内存里，最近 12 条，每条最多 500 字，退出即忘。
- 发出去的只有软件名与类目，窗口标题不进提示词。主人说的话最多 500 字，超了管道上就报错。
- `voocat llm ping` 探活，读配置、发一句最短的话、报耗时，没启用时分清是配置里关了还是没配。`voocat chat --text 话` 把话转给运行中的实例，回答出现在气泡与日志的 `say` 行；没配大模型时报错。
- 测试里的脑子用 `Brain::fake`，应答函数由测试给，不开网络。`Brain::start` 会真的发请求，测试里不要碰。

## 8. mod

mod 站在内核之外，与大模型一样从外面接进来，边界见 `docs/DECISIONS.md` 的 ADR-010，写法见 `docs/MODS.md`，样例在 `examples/mods/`。

- 一个 mod 是 `<数据根>/mods/<id>/` 下的一个目录，`mod.toml` 加 `init.lua`。装不上的只在报告里，不拦实例：报告进实例日志的 `mod` 行，`voocat mod list` 也一直看得到。一个实例最多装 32 个。
- `whisker-mod` 的 `ModHost` 管 Lua 沙箱与登记结果，不认识内核与 OS。运行时这一侧的接线全在 `runtime/mods.rs`：进回调前把现状刷成一份 JSON 快照递进去，回调交出的 `Intent` 由 `apply_mod_intents` 翻成 Event。这是 mod 影响猫的唯一通道。
- 四个入口：speech 钩子挂在 `Effect::Speak` 上，signal 钩子吃 `World::take_signals` 取出的信号，定时器每秒看一次，工具挂在 `run_tool` 上、与大模型调工具同一条路。
- 内核不带话。心思只交出说话意图 `Effect::Speak`，见第 7 节；`Reason::key` 是给钩子挑话用的名字。话由 speech 钩子给，默认台词是编进程序的内置 mod `default-lines`，源文件在 `crates/voocat/builtin/`。停用 `default-lines`，猫就只剩动作。
- 内置 mod 与盘上的 mod 走同一条装载路、同一个沙箱。盘上有同 id 的目录就用盘上的。装载顺序是盘上的在前、内置的在后：speech 钩子装在前面的说了算，用户放的 mod 该压过随程序发的那份。个数上限里先给内置的留位子。
- 停用是 mods 目录里一个 `<id>.disabled` 空文件，`voocat mod disable|enable` 放或拿走它。做成文件不做配置表，就不用管两个进程同时改一张表。
- speech 钩子交回一句新话要 `speak` 权限，与 `voocat.say` 一个门槛；没声明的按越权作废。钩子还收到 `detail`，比如离开了多久、主人做了什么动作。
- 猫一次只说一句。猫正在说话时 mod 让它说的话排进队列，气泡空出来按先后说，最多四句，多了的丢掉并记日志。
- 定时器按单调时钟算间隔。`Clock::aged` 只把起点往回拨，墙钟不动，按墙钟算的定时器在测试里永远到不了点。
- 工具与人设补充在装完、重载后经 `Brain::set_mod_context` 整份换掉；有 mod 出错太多被停用、活跃数一变也重同步。没配大模型时这步什么都不做。
- 配色包：`voocat.look` 交一张表，`whisker-render` 的 `Look::with_overrides` 合进猫的配色，只认八个颜色名与 `#RRGGBB`。装完与重载后 `apply_mod_look` 换上去，写错的只记日志。键名只有渲染这份，mod 那边不校验，`voocat mod check` 借它验。
- 钩子与定时器回调出过的错由宿主攒着，运行时每进完一次 mod 取走记进日志。工具调用的错直接交给调用方。
- 分发：`whisker-mod` 的 `pack.rs` 用 flate2 压缩与算校验和，zip 容器自己读写，只认不加密、不分卷、不用 zip64 的包。解包时每条路径都过检查，先全部解开核对校验和再落盘。`voocat mod import|export` 在 `commands/pack.rs`，装完当场验一遍，验不过撤回并放回旧版。
- `voocat mod check <目录>` 只装目标那一个目录。`voocat mod list` 与 `voocat mod reload` 经控制通道；`import`、`disable`、`enable` 做完也经它让实例重载。实例一律用 `--id` 选。`voocat sim-tool` 调一个工具，猫自带的与 mod 登记的都行，进实例日志的 `sim-tool` 行。

## 9. 构建与部署

全部走 `scripts/dev.sh`，命令清单见 `AGENTS.md`。

## 10. 硬红线与暗坑

### 远程操作

- SSH 落在 session 0，建窗口、查光标、整屏 BitBlt 一律被拒绝，带窗口的实例只能经 `scripts/dev.sh launch` 投到交互会话。被拒绝的调用与计划任务的写法见 `~/MyProjects/WINDOWS.md` 的「连接」。
- 交互会话若是断开连接的 RDP 会话，同样没有输入桌面：光标查询报拒绝访问，整屏截取报句柄无效。实例会降级成不跟随鼠标。验证上屏用 `voocat frame`，验证交互用 `sim-*`。真实鼠标消息这条路径要在会话连着时验。
- 正在运行的 exe 不能被覆盖。`scripts/dev.sh push` 会先优雅停掉远端所有运行中的 `voocat` 实例，再强杀残留进程与 `VooCat-*` 计划任务，并等待 `voocat.exe` 独占句柄释放后再覆盖；`scripts/dev.sh deploy [--debug] [--launch [id]]` 串联 `build`、`push` 与可选 `launch`。
- `scripts/dev.sh run` 在远端命令末尾加 `exit $LASTEXITCODE`，pwsh 自己的退出码不跟原生命令走，不加的话 2、3、4 都到不了 Mac。

### 窗口、输入与 windows crate

- 点击穿透靠切 `WS_EX_TRANSPARENT`。`WM_NCHITTEST` 返回 `HTTRANSPARENT` 依据 Win32 文档只对同线程窗口生效，未实测。
- 窗口带 `WS_EX_NOACTIVATE`，永远是后台窗口，抓不到窗口外的松开事件。拖动期间轮询左键状态，发现松手就补 `DragEnd`。真实拖动未实测，交互会话是断开状态。
- 菜单会把窗口提到前台，关掉后要把前台还给之前的窗口，否则键盘落到猫身上。
- windows crate 0.101：`PrintWindow` 与 `PRINT_WINDOW_FLAGS` 在 `Win32::Storage::Xps`，`BOOL`、`HRESULT`、`PCWSTR` 在 `windows::core`，`CreateNamedPipeW` 直接返回句柄不返回 Result。
- 钩子回调跑在主线程上，必须立刻返回，否则拖住整个系统的输入。回调里只记一个标记，查询留给主循环。
- 主线程停顿超过系统的超时，低级钩子会被悄悄摘掉，不报错。所以主循环上一轮用了 250 毫秒以上就重装一遍钩子，`Surface::rearm_sensors`；菜单开着的时间不算，模态循环里消息照常派发。系统超时的默认值是 300 毫秒，这条来自文档，未实测。
- 前台进程的路径按 pid 缓存 60 秒。pid 会被新进程复用，一直记着会把新进程的窗口记在旧程序名下。只过了交叉编译的 clippy，Windows 上未实测。
- 断开的 RDP 会话里感知器照样装得上，`GetLastInputInfo` 也读得到，只是没有输入可收；`GetCursorPos` 读不到。验证感知逻辑用 `sim-focus`、`sim-idle`、`sim-session` 注入。
- 枚举桌面窗口要排除被 DWM 隐藏的与工具窗口，否则名册里全是看不见的东西。
- DPI 与 RDP：`monitors::monitors()` 入口必须先调 `window::init_dpi()` 开启 Per-Monitor V2，否则枚举早于建窗时会拿到虚拟化逻辑坐标。`WM_SETTINGCHANGE`（`SPI_SETWORKAREA`）以及 `SessionEvent::RemoteConnect` / `Unlock` / `Resume` 都会触发重新布局；跨不同 DPI 显示器拖拽时，`driver::follow_monitor` 按新旧倍率等比换算 `drag_anchor`。三个原生 Win32 辅助窗（`settings_dialog.rs`、`debug_window.rs`、`onboard_input.rs`）目前仍使用 96-DPI 硬编码像素尺寸。

### 渲染

- tiny-skia 的 `post_*` 表示后执行：`a.post_concat(b)` 先 a 后 b，与 Skia 的同名方法含义相反。拼变换时从左往右读就是执行顺序。
- 镜像必须在最后：`draw_head_rig` 与 `draw_cover_paws_rig` 等子部位必须先在 192×192 朝右局部空间完成绕支点旋转、头部平移与歪头，**最后**再 `.post_concat(base)` 做水平镜像或转身缩放。若先镜像再绕未镜像支点旋转，右耳支点 `x = 147.5` 与镜像后位置 `x = 44.5` 相距 103 逻辑像素，转动时会直接飞离头部。
- 旋转角度单位统一为**度**：`Pose` / `RigPose` 中 `head_tilt`、`ear_l`、`ear_r`、`tail_lift`、`tail_wag`、`body_tilt` 均按度解释（仅 `lick_phase` 等相位字段为弧度）。注意历史上 `commands/render.rs:233-249`、`behavior.rs:645-646`、`onboard.rs:800-802,837-838` 残留了极小的类弧度赋值，改动作时不要照抄。
- `Canvas::clipped` 里的内容与裁剪形状共用同一个局部坐标系，靠 view 变换跟随。闭包里画的东西必须用裁剪形状的坐标，不能用画布坐标。
- 猫朝左时整只镜像，头在窗口的另一侧。`World::head_center` 跟着翻，画脸时的视线偏移也要翻。头的位置按身体形态取自 `BodyMode::head_center`，渲染与内核共用这一个出处。
- 绕支点的变换，比如压扁、歪头、甩尾，必须先在猫自己的 192×192 坐标系里算完，再整体平移到窗口里的落点。先平移再变换，支点会跑到猫头顶上方 96 像素处。
- 窗口永远是 192×288 的整窗，没有话也按整窗画。只画猫会让窗口高度在 192 与 288 之间跳，内核认的头也跟着错位。
- 姿态里出现非有限数会让整条路径画不出来。内核的 `Pose::sanitized` 先把这类值换回默认值，渲染侧也挡了一道。
- 字体文件用内存映射，不整个读进堆。微软雅黑 18.8 MB，读进来一只猫的私有内存 22 MB，映射后 2.1 MB，工作集从 29.4 MB 降到 9.2 MB，2026-12-15 在 Windows 上实测。
- 文字默认按像素直接写进画布，不经任何变换。要跟着道具转、压扁、挪动就用 `text::draw_t`，它把每个字形栅格成一小张预乘像素再带变换贴上去。变换给的是逻辑坐标，`draw_t` 自己换成像素上的等价变换，先折回逻辑、过变换、再放大回像素，顺序反了字就不跟着道具走。
- 开箱的道具画法在 `props.rs`：包裹、铭牌、罐头电话、信号波纹。只管画，什么时候动由开箱的状态机给；参数越界就地收拢，不是有限数回默认值。`voocat render --prop` 把一个道具的一段动作并排画出来，在 Mac 上看效果。

### 主循环与控制通道

- 帧与轮询是两回事。`ms_until_wake` 取“到下一帧”与“轮询间隔”里更早的，`tick_due` 才决定要不要推进节拍；窗口消息与轮询会把主循环提前叫醒，那时只更新状态，不多画帧。
- 控制管道显式设安全描述符，只放行本用户、SYSTEM 与管理员。默认描述符放行所有账户。
- 控制管道成帧逻辑在 `whisker-platform::framing`（可跨平台测试），Windows 侧 `whisker-platform-win::pipe` 在 R7 已改为重叠 IO（`FILE_FLAG_OVERLAPPED`），等连接、读请求、写回复与客户端整轮均带超时（`SERVER_CONNECT_TIMEOUT` / `SERVER_READ_TIMEOUT` / `SERVER_WRITE_TIMEOUT` / `CLIENT_TIMEOUT`），非完成路径会先 `CancelIoEx` 再释放栈上 `OVERLAPPED`。
- 单元测试中 `voocat` 的 `runtime::tests::onboard::*`（3 项）与 `whisker-llm` 的 `client::tests::*`（7 项）会绑定 `127.0.0.1:0` 本地回环假服务，离线沙箱会报 `PermissionDenied`，需允许本地网络后再验。
- 退出前等 200 毫秒，让管道线程把最后一句回复写完。退出前先放开请求通道，最后这 200 毫秒里来的请求立刻收到“实例正在退出”。
- 控制管道的线程只在出错时退出，退出前把原因写进共享的一格，主循环下一拍记一条 error。以前只往 stderr 写一句，经计划任务投出去的实例没人看 stderr，之后 `status`、`stop` 从此连不上却查不出原因。
- 请求办完了回复却送不出去，记一条 warn。主循环被卡住超过 5 秒时命令行已经按超时回去，请求照样办了，`stop` 是典型。超时的请求没有取消机制，只是留了痕。
- 大模型每次读等 45 秒，整条回复最多 10 分钟，单行最多 1 MiB、整条流最多 4 MiB，读到 `[DONE]` 就停。实例退出时工作线程可能还卡在一次请求上，它不拦退出，进程结束它就没了，在途的问题记一句日志。
- 提醒表 `config/reminders.json` 谁都能改：命令行、实例里的大模型。改动一律走 `reminders::update`，在同目录的 `reminders.lock` 里读、改、写。锁文件放了 30 秒算持有者死了，会被清掉。等锁最多 3 秒，实例这边在后台线程上等，命令行那边在自己的进程里等。表里读回零间隔的条目算坏文件，报错并指出编号。
- 提醒表坏了不拦启动，记一条警告后不带提醒运行。

### mod

- 沙箱的闸：指令预算靠 Lua 的 hook，每一千条指令查一次，另挂调用钩子，每次进函数看一眼墙钟，一次回调超过 100 毫秒作废。只数指令拦不住 C 函数，排一张大表只算几条指令。hook 按线程挂，所以不给 mod `coroutine`：自己开协程就绕过去了。
- `__gc` 不能用。Lua 跑析构函数时 hook 不响，析构函数里一个死循环能把整只猫卡住。拦的办法是包 `setmetatable`，拒绝带 `__gc` 的元表。
- `pcall` 与 `xpcall` 是包过的。闸抛出的错 `pcall` 接不住，不然 `while true do pcall(f) end` 在预算用完之后停不下来。
- 模式匹配是自己照 `lstrlib.c` 移植的，走模式的匹配数步数，上限 100 万步。病态模式配 8 KB 的串在 C 实现上跑五秒以上，任何长度上限都不够。被查的字符串超过 8 KB 不给走模式；字面查找走线性那条路，自带 6400 万字节的上限。`gmatch` 的状态放在 Lua 表里、`gsub` 的输出上限跟着内存上限，不然这部分内存不受 Lua 的上限管，实测能把进程顶到几百 MB。
- Lua 5.4.9 在内存上限上报过一次错之后，紧急回收不再收走垃圾，直到有一次正常的 GC 步骤，一次越线会连成好几次失败。原味 mlua 也一样，根因未查。宿主在回调因内存不够失败后做一次完整回收。
- 2026-12-15 在 Apple Silicon 上实测，release 下烧完 500 万条指令 22 毫秒、50 万条 2.2 毫秒。调试构建里钩子慢四倍，全是函数调用的 mod 可能被墙钟闸误伤。只要挂了 hook，Lua 整体慢六成。
- JSON 递进 Lua 不用 mlua 自带的 serde 转换，走 `sandbox::from_json`：自带的那条把 `null` 变成空指针 userdata，`== nil` 是 false，`state.focus` 这类可空的字段一判就错。现状里给 mod 看的字段名也不能撞 Lua 的关键字，`local` 改成了 `local_time`。
- `ModHost::check` 只装目标那一个目录，旁边的 mod 不会在检查时被跑一遍。目录名按磁盘上的真实写法找，大小写敲错也对得上，对上之后照样拿真实写法去比清单里的 id。
- `voocat.look` 是登记期调的，只能查权限，不能走 `begin`，`begin` 会拒掉登记期。
- 重载 mod 会把定时器从头计时、连续出错计数清零、排着的话清空。重载在主循环上做，`init.lua` 跑多久主循环就停多久；停过一轮钩子会重装。命令行等满 5 秒就按超时回去，重载照样做完，结果用 `voocat mod list` 看。
- `commands/pack.rs` 把整个压缩包读进内存，上限 64 MB；解开后的上限在 `PackLimits`。这些是 Rust 这边的缓冲，不受 Lua 的上限管。
- 解包把条目名里的反斜杠当目录分隔符。Windows PowerShell 5.1 的 `Compress-Archive` 在条目名里写反斜杠，pwsh 7 与别的工具写斜杠，2026-12-15 在 Windows 上实测。`check_name` 自己照拒反斜杠，归一只在 `unpack` 里做，归完再过同一套检查。打包那一侧不放宽：盘上名字里带反斜杠的文件放进包里，对方解开来就成了目录。
- 运行时的测试夹具把本地时刻钉在下午三点半。headless 平台的时区是 UTC，测试跟着真实钟点走的话，UTC 5 点到 11 点里第一拍的早上好会让断言气泡的测试天天红。

## 11. 文件索引

<!-- index:start -->
| 文件 | 职责 | 行数 |
|---|---|---|
| **voocat** | | |
| crates/voocat/src/builtin.rs | 内置 mod：跟着 exe 一起发的默认内容。用户可以用同 id 的 mod 盖掉，也可以用 `voocat mod disable` 停掉。 | 31 |
| crates/voocat/src/cli.rs | 子命令解析与分发。手写而不用 clap：命令很少，省依赖，AI 也能一眼看完。 | 654 |
| crates/voocat/src/commands/bench.rs | bench：headless 性能剖析与 24 小时模拟稳定性压测。 | 556 |
| crates/voocat/src/commands/control.rs | status、stop、shot、frame 与 sim-*：命令行通过控制通道和运行中的实例对话。sim-* 是测试用的注入。协议见 `runtime::control`。 | 392 |
| crates/voocat/src/commands/instance.rs | `voocat instance list|start|stop`：列出已知与运行中的实例、拉起新猫或停止指定实例。 | 96 |
| crates/voocat/src/commands/llm.rs | llm：探活与看配置。chat：跟猫说一句话，回答出现在猫的气泡与日志里。 | 92 |
| crates/voocat/src/commands/mod.rs | 子命令实现。每个命令一个文件，对外只有 `run`。 | 26 |
| crates/voocat/src/commands/mod_switch.rs | mod 的停用与启用：在 mods 目录里放或拿走一个记号文件，再让运行中的实例重载。 | 64 |
| crates/voocat/src/commands/mods.rs | mod 命令：列出与重载运行中实例的 mod；不起实例也能检查一个 mod 目录，给 mod 作者用。 | 326 |
| crates/voocat/src/commands/pack.rs | mod 包的导入与导出：把别人发来的 zip 装进 mods 目录，把装着的 mod 打成 zip 发给别人。 | 529 |
| crates/voocat/src/commands/reminder.rs | reminder：手动定时提醒的增删查。改完提醒正在跑的实例重读一遍，没在跑也不报错。 | 314 |
| crates/voocat/src/commands/render.rs | render：headless 把猫画成 PNG。不建窗口，SSH 会话里也能验渲染结果。 | 400 |
| crates/voocat/src/commands/selftest.rs | selftest：headless 自检，不建窗口。每项检查有名字、结果与细节，`--json` 给 AI 读。 | 146 |
| crates/voocat/src/commands/settings.rs | `voocat settings show|set`：查看或修改音量、静音、开机自启与大模型配置，并通知运行中的实例热重载。 | 175 |
| crates/voocat/src/commands/usage.rs | usage：读某一天的使用记录并汇总。默认今天。没有记录的日子按零算，不报错。 | 160 |
| crates/voocat/src/crash.rs | 崩溃报告与启动自检清理：捕获未处理 panic 写脱敏报告，启动时清理过期日志、崩溃记录与孤儿临时文件。 | 437 |
| crates/voocat/src/instances.rs | 多实例管理：列出已知与运行中的猫、分配新编号、拉起新实例与通过控制管道停止实例。 | 215 |
| crates/voocat/src/llm_config.rs | 大模型配置：`<数据根>/config/llm.toml`。没写配置但环境里有 key 时按预设自动启用。 | 521 |
| crates/voocat/src/llm_fail.rs | 大模型失败时的基础回应：把错误归类成与开箱第四幕共用的猫的话，并控制播报频率与恢复提示。 | 388 |
| crates/voocat/src/main.rs | 产品入口：解析子命令、初始化目录与日志，然后把活交给各 whisker crate。业务不写在这里。 | 31 |
| crates/voocat/src/onboard.rs | 首次开箱的纯逻辑：名字校验、暗号校验、进度持久化、呼叫喵星结果归类与配置写盘。 | 523 |
| crates/voocat/src/pngutil.rs | PNG 输出。tiny-skia 的像素是预乘 alpha，写文件前要还原成普通 alpha，否则抗锯齿边缘发暗。 | 23 |
| crates/voocat/src/profile.rs | 实例档案：每个实例自己的数值、性格、位置与心思进度，存成 JSON。启动时读，运行中定期写。 | 306 |
| crates/voocat/src/reminders.rs | 手动定时提醒：存成 JSON。命令行与实例里的大模型都会改它，改动一律在跨进程锁里读、改、写，不互相盖。 | 593 |
| crates/voocat/src/runtime/brain/tests.rs | 脑子的单元测试：记忆、同类只排一件、死了的工作线程、请求里带着什么、换下来的工具表、话的整理、聊天历史。 | 353 |
| crates/voocat/src/runtime/brain.rs | 脑子：把现状交给大模型，决定说什么、做什么，并把结果经 channel 交回主循环。 | 391 |
| crates/voocat/src/runtime/context.rs | 提示词：把猫的身份、现状与刚发生的事整理成给大模型的话。只做文字，不发请求。 | 462 |
| crates/voocat/src/runtime/control.rs | 控制协议：命令行与实例之间的 JSON 行协议。请求与回复各一行，经 Platform 的控制通道走。 | 997 |
| crates/voocat/src/runtime/driver.rs | 驱动：窗口事件翻成内核事件，内核效果交给平台执行。运行时的“手脚”。 | 1245 |
| crates/voocat/src/runtime/mod.rs | 实例运行时：主循环。窗口消息、控制通道、节拍翻成 Event 喂给内核，Effect 交给平台执行。 | 890 |
| crates/voocat/src/runtime/mods.rs | mod 接线：把猫的现状递给 mod，把 mod 交出的意图翻成内核的 Event。 | 579 |
| crates/voocat/src/runtime/peers.rs | 同伴在场同步：把本实例的位置与朝向原子写入共享目录，并读取同机其他活着的猫。 | 210 |
| crates/voocat/src/runtime/sensors.rs | 感知接线：把平台的查询结果翻成内核事件。前台窗口、空闲时长、可见窗口快照都在这里。 | 231 |
| crates/voocat/src/runtime/status.rs | 状态查询：把实例此刻的样子拼成一份 JSON，`voocat status` 与排障都看它。 | 178 |
| crates/voocat/src/runtime/tests/brain.rs | 运行时里大模型这条线的测试：回话接上规则版的话、工具名单、请求失败时的表现、mod 改写的话怎么接上来。 | 657 |
| crates/voocat/src/runtime/tests/builtin.rs | 默认台词这部分的测试：内置 mod 接上后猫按原因说话，停掉它猫就只剩动作，用户能用自己的版本盖掉它。 | 497 |
| crates/voocat/src/runtime/tests/llm_fail.rs | 大模型失败时的基础回应集成测试：按原因说话、配置错一次、临时错一小时一次、恢复报接通、聊天按同表说。 | 295 |
| crates/voocat/src/runtime/tests/mod_tools.rs | 运行时里 mod 这条线的测试里工具这部分：`sim-tool`、工具名、意图翻成内核事件、mod 读到的现状快照。助手在 `mods.rs`。 | 278 |
| crates/voocat/src/runtime/tests/mods.rs | 运行时里 mod 这条线的测试里钩子、装载、说话排队、`mod list` 与 `reload` 这部分。 | 561 |
| crates/voocat/src/runtime/tests/onboard.rs | 首次开箱运行时集成测试：用本地假 HTTP 服务与控制命令跑通五幕、错误表、续跑与重播。 | 304 |
| crates/voocat/src/runtime/tests.rs | 运行时主循环的测试：假窗口配 headless 平台，搭出不碰 OS 的实例。 | 973 |
| crates/voocat/src/runtime/worker.rs | 后台线程：会等锁的小事与网络探活放到这里做，主循环不等。结果经 channel 回主循环，由它决定怎么收尾。 | 152 |
| crates/voocat/src/settings.rs | 应用设置持久化与设置面板变更应用：`<数据根>/config/settings.toml`。 | 466 |
| crates/voocat/src/usage_log.rs | 使用记录的落盘与读回：按天一个 JSONL 文件，每行一个焦点时段。只有传感器中枢往里写。 | 298 |
| **whisker-core** | | |
| crates/whisker-core/src/anim.rs | 动画状态：呼吸、眨眼时间表、视线与朝向。走动、追逐这类动作在 behavior.rs，这里只管与行为无关的那一层。 | 179 |
| crates/whisker-core/src/apps/table.rs | 进程名到软件名与类目的规则表。只认路径最后一段，不分大小写。 | 472 |
| crates/whisker-core/src/apps.rs | 软件分类：可执行文件名与窗口标题到类目的规则表。只认进程名和标题关键词，不做猜测。 | 267 |
| crates/whisker-core/src/behavior/tests.rs | 行为层：决定猫此刻在做什么、往哪走、摆什么姿势的单元测试。 | 364 |
| crates/whisker-core/src/behavior.rs | 行为层：决定猫此刻在做什么、往哪走、摆什么姿势，是规则版的行为层。 | 1022 |
| crates/whisker-core/src/effect.rs | 内核输出效果。内核不碰 OS，想做什么都通过 Effect 交给平台层执行，headless 测试里只断言效果。 | 56 |
| crates/whisker-core/src/event.rs | 内核输入事件。平台层、IO 线程、mod、大模型的一切输入都归一成 Event，内核只吃这一种。 | 134 |
| crates/whisker-core/src/gaze.rs | 分段注视与输密码捂眼状态机：控制视线节奏、多目标权重、快速光标捕捉，以及密码框聚焦时的捂眼与偷瞄。 | 623 |
| crates/whisker-core/src/geom.rs | 几何：整数像素的点与矩形。内核与平台层共用的纯数据，坐标都是屏幕物理像素。 | 113 |
| crates/whisker-core/src/lib.rs | 引擎内核：事件与效果模型、几何、姿态、动画、感知状态机、软件分类、世界状态机、时间、日志、目录约定。 | 21 |
| crates/whisker-core/src/logging.rs | 日志：JSON 行，同时写 stderr 与日志文件。带 target 字段，AI 用一条命令就能按模块过滤。 | 150 |
| crates/whisker-core/src/mind/tests.rs | 心思的单元测试：每条规则什么时候想说话、说的是哪一类、什么时候不说。 | 361 |
| crates/whisker-core/src/mind.rs | 心思：规则版的提醒与问候。看信号、时间与数值，决定要不要叫醒猫、想说哪一类话。 | 390 |
| crates/whisker-core/src/onboard.rs | 首次开箱五幕状态机：纯内核逻辑，无 OS 依赖，按单调时钟确定性推进。 | 1424 |
| crates/whisker-core/src/paths.rs | 目录约定。环境变量 `VOOCAT_HOME` 可整体改道，测试与便携模式靠它。 | 153 |
| crates/whisker-core/src/perceive/tests.rs | 感知状态机：把传感器事件攒成“现在是什么情况”的单元测试。 | 477 |
| crates/whisker-core/src/perceive.rs | 感知状态机：把传感器事件攒成“现在是什么情况”。光标、输入活跃度、焦点时段、在场状态、电源。 | 531 |
| crates/whisker-core/src/pose.rs | Pose：猫的全部可动参数。动画就是随时间改这些数，画法只读它们。 | 306 |
| crates/whisker-core/src/rig.rs | 2D 主动布娃娃骨骼系统（Active Ragdoll）与惯性融合混合器： | 1146 |
| crates/whisker-core/src/stats/tests.rs | 数值模型：饥饿、口渴、疲劳、肥胖、开心五个变量，按小时速率积分，变量之间互相牵制的单元测试。 | 130 |
| crates/whisker-core/src/stats.rs | 数值模型：饥饿、口渴、疲劳、肥胖、开心、健康、肌肉量七个变量，按小时速率积分，变量之间互相牵制。 | 576 |
| crates/whisker-core/src/time.rs | 时间约定：内核只认两种毫秒数，进程内单调时钟和墙钟。间隔与超时用前者，落盘和时间语义用后者。 | 151 |
| crates/whisker-core/src/usage.rs | 使用记录的汇总：把一天的焦点时段按类目与软件加总，给 status、提醒与认知识别用。 | 102 |
| crates/whisker-core/src/world/tests/gaze.rs | World 里的分段注视与输密码捂眼测试：节奏、外部目标接口、转身解耦、捂眼停手偷瞄与不叫醒睡猫。 | 180 |
| crates/whisker-core/src/world/tests/mind.rs | World 里与心思有关的测试：午饭时段的回来、久坐提醒、睡觉时被叫醒、说话的截断。 | 423 |
| crates/whisker-core/src/world/tests/perception.rs | World 里与感知有关的测试：在场切换、离开回来、焦点时段、工作累计。 | 134 |
| crates/whisker-core/src/world/tests.rs | World：内核状态机的单元测试。 | 614 |
| crates/whisker-core/src/world.rs | World：内核状态机。收 Event 出 Effect，单线程，不碰 OS。 | 1287 |
| **whisker-llm** | | |
| crates/whisker-llm/src/client/tests.rs | HTTP 客户端的测试：一段段假流，加上本机回环上的假服务。都不碰外网。 | 474 |
| crates/whisker-llm/src/client.rs | HTTP 客户端：发请求，读流，把增量交给回调。阻塞式，放在工作线程上跑。 | 369 |
| crates/whisker-llm/src/lib.rs | 大模型接入：OpenAI 兼容的 chat/completions，流式，带工具调用。预设 DeepSeek 与 GLM 两家。 | 11 |
| crates/whisker-llm/src/message.rs | 对话消息与工具定义。字段名与 OpenAI 的格式一致，序列化后直接进请求体。 | 167 |
| crates/whisker-llm/src/provider.rs | 服务商预设与配置。统一按 OpenAI 兼容格式说话，差别只在地址、模型与几个开关。 | 216 |
| crates/whisker-llm/src/sse.rs | SSE 流的解析：把一行行 `data:` 攒成文字、推理与工具调用。 | 241 |
| **whisker-mod** | | |
| crates/whisker-mod/src/api.rs | 宿主接口：mod 眼里的 `voocat` 表。登记类只在 init.lua 里有效，动作类逐个查权限， | 468 |
| crates/whisker-mod/src/assets.rs | 素材：mod 读自己目录里的文件。名字只能是文件名，不许带路径，大小有上限。 | 126 |
| crates/whisker-mod/src/error.rs | mod 侧的错误：哪个 mod、出了什么事。装不上与跑出错分开，前者整个 mod 不加载。 | 60 |
| crates/whisker-mod/src/host/bundled.rs | 内置 mod 的测试：从编进程序的文本里装、盘上的同 id 目录压过它、记号文件停用、个数上限留位子。 | 167 |
| crates/whisker-mod/src/host/cases.rs | 宿主的测试：装 mod、调工具、钩子改话、定时器、跑飞与越权被拦。 | 515 |
| crates/whisker-mod/src/host/gates.rs | 宿主的测试：登记数到上限就拒、mod 停用后说清楚、`mod check` 只装目标、隐藏目录不算 mod、`voocat.look` 是登记类的。 | 426 |
| crates/whisker-mod/src/host/load.rs | 装 mod：从 mods 目录与编进程序的内置清单读清单与入口脚本，管停用记号与个数上限。`voocat mod check` 也在这里。 | 374 |
| crates/whisker-mod/src/host/tools.rs | 宿主的工具与信号钩子的测试：名字与参数的规矩、停用后的报错、信号钩子收到的字段。 | 169 |
| crates/whisker-mod/src/host.rs | 宿主：管 mod 的沙箱与登记结果，把工具调用、钩子、定时器派进去，把意图收出来。 | 429 |
| crates/whisker-mod/src/intent.rs | 意图：mod 想让猫做的事。运行时把它们翻成内核的 Event，mod 自己碰不到内核。 | 44 |
| crates/whisker-mod/src/lib.rs | mod 宿主：读 `mod.toml`，在每个 mod 自己的 Lua 沙箱里跑 `init.lua`， | 26 |
| crates/whisker-mod/src/manifest.rs | `mod.toml`：一个 mod 的身份、权限与预算。字段写错、id 不合规都在这里拦下。 | 257 |
| crates/whisker-mod/src/pack/tests.rs | mod 包的测试：打包与解包来回、别处做的 zip 也认、危险的路径与超限都被拦下，而且拦下时盘上不留东西。 | 615 |
| crates/whisker-mod/src/pack.rs | mod 包：一个 mod 目录打成 zip，或者把 zip 解开成文件。 | 632 |
| crates/whisker-mod/src/pattern/cases.rs | 模式匹配的测试：与 Lua 自带的 C 实现逐例对照返回值与报错，另验步数上限把病态模式截住。 | 350 |
| crates/whisker-mod/src/pattern.rs | Lua 模式匹配的 Rust 实现，带步数上限。Lua 自带的跑在 C 里，病态模式一回溯就能把主循环卡住几秒到几小时： | 536 |
| crates/whisker-mod/src/pattern_fns.rs | 模式函数：`string.find`、`match`、`gmatch`、`gsub` 的参数与返回值，与 Lua 自带的一模一样， | 462 |
| crates/whisker-mod/src/sandbox/cases.rs | 沙箱的测试：读盘的函数不在、`__gc` 挂不上、`pcall` 循环绕不过预算、墙钟拦得住 C 函数循环、表转 JSON 的边界。 | 362 |
| crates/whisker-mod/src/sandbox.rs | Lua 沙箱：白名单标准库、指令预算、墙钟上限。一个 mod 一个实例，全局表互相看不见。 | 388 |
| crates/whisker-mod/src/testkit.rs | 测试公用的东西：带进程号与自增序号的临时 mods 目录、往里写 mod 与起宿主的助手、模式匹配的原味对照。 | 132 |
| crates/whisker-mod/src/tool.rs | 工具：mod 登记给大模型用的能力。清单进大模型的工具表，调用回到 mod 的回调。 | 89 |
| **whisker-platform** | | |
| crates/whisker-platform/src/debug.rs | 原生实时数值调试窗口的数据快照。内核与运行时只把纯数据交出去，平台层负责展示。 | 32 |
| crates/whisker-platform/src/framing.rs | 控制通道成帧与超时约定：一行 JSON 请求换一行 JSON 回复，行尾是 `\n`。 | 220 |
| crates/whisker-platform/src/headless.rs | Headless 平台：不碰 OS 的占位实现，给测试与非 Windows 目标用。 | 111 |
| crates/whisker-platform/src/info.rs | 平台查到的事实：会话、内存、显示器、前台窗口、可见窗口快照、会话事件、感知器报告。 | 161 |
| crates/whisker-platform/src/lib.rs | 平台抽象：内核、运行时与 OS 之间的契约。只放 trait 和纯数据类型，任何平台都能 headless 实现。 | 10 |
| crates/whisker-platform/src/onboard.rs | 首次开箱的平台交互窗抽象：第三幕取名输入框、第四幕呼叫喵星表单，不碰 OS 类型。 | 65 |
| crates/whisker-platform/src/platform.rs | Platform trait。内核与运行时只通过它拿事实、下命令，拿到的都是纯数据，失败走 io::Error。 | 121 |
| crates/whisker-platform/src/settings.rs | 设置面板的数据契约：运行时组装当前视图交给平台层展示，用户确认后把改动交回运行时落盘。 | 83 |
| crates/whisker-platform/src/surface.rs | Surface：宠物窗口的抽象。运行时只认这个 trait，Windows 与 macOS 各自实现。 | 96 |
| **whisker-platform-win** | | |
| crates/whisker-platform-win/src/autostart.rs | 开机自启：写入或删除当前用户的 `HKCU\Software\Microsoft\Windows\CurrentVersion\Run\VooCat`。 | 132 |
| crates/whisker-platform-win/src/capture.rs | 屏幕截取：把屏幕上一块矩形抓成 Frame。会话没有连接显示设备时整屏抓取会失败，比如 RDP 断开后的会话。 | 125 |
| crates/whisker-platform-win/src/debug_window.rs | 原生 Win32 实时数值调试窗口：双缓冲 GDI 绘制，零闪烁展示饥饿、口渴、疲劳、肥胖、 | 606 |
| crates/whisker-platform-win/src/desktop.rs | 可见顶层窗口的快照：矩形、标题、所属程序、是否最小化。给“躲到窗口后面探头”“沿窗口边走”这类行为用。 | 90 |
| crates/whisker-platform-win/src/focus.rs | 前台窗口：谁在前台、属于哪个进程、标题是什么。用 WinEvent 钩子等切换事件，不轮询。 | 257 |
| crates/whisker-platform-win/src/hooks.rs | 全局输入钩子：低级鼠标与键盘。只统计活动量，不记键码也不记内容。 | 113 |
| crates/whisker-platform-win/src/idle.rs | 用户空闲时长：系统报告的距上一次键鼠输入过了多久。 | 21 |
| crates/whisker-platform-win/src/input.rs | 鼠标的原始输入查询：光标位置与左键状态。全局键鼠活动在 `hooks`，空闲时长在 `idle`。 | 23 |
| crates/whisker-platform-win/src/lib.rs | Windows 平台实现：窗口与消息泵、显示器、光标、控制管道、截屏、会话、内存、时区。 | 40 |
| crates/whisker-platform-win/src/locks.rs | 命名互斥量：多个实例之间抢“唯一写者”这类角色。拿到的人独占，进程退出时系统自动释放。 | 50 |
| crates/whisker-platform-win/src/memory.rs | 进程内存占用。给 status 与 selftest 报数，判断“内存占用低”靠它。 | 31 |
| crates/whisker-platform-win/src/monitors.rs | 显示器：边界、工作区、哪块是主屏。坐标是物理像素，前提是进程已声明按显示器 DPI 感知。 | 54 |
| crates/whisker-platform-win/src/onboard_input.rs | 首次开箱的原生 Win32 可聚焦输入浮窗：第三幕鱼形铭牌取名条、第四幕呼叫喵星表单。 | 703 |
| crates/whisker-platform-win/src/pipe.rs | 实例控制管道：`\\.\pipe\voocat-<id>`，一行请求换一行回复，都以 `\n` 结尾。 | 386 |
| crates/whisker-platform-win/src/platform.rs | WinPlatform：把会话、内存、时区、显示器、光标拼起来交给 Platform trait。 | 141 |
| crates/whisker-platform-win/src/security.rs | 管道的安全描述符：只许本用户、SYSTEM 与管理员连上来。 | 120 |
| crates/whisker-platform-win/src/session.rs | 会话与权限：进程在哪个会话、是否在交互桌面、是否提权。SSH 会话里 interactive 为 false。 | 75 |
| crates/whisker-platform-win/src/settings_dialog.rs | 原生 Win32 设置面板：不嵌 WebView、不开端口，管理大模型、音量、开机自启、定时提醒与多实例。 | 791 |
| crates/whisker-platform-win/src/timezone.rs | 本地时区：按给定墙钟时刻算偏移，夏令时交给系统，不自己维护时区表。 | 48 |
| crates/whisker-platform-win/src/tray.rs | 系统托盘图标：挂在宠物窗口句柄上，右键弹托盘菜单、双击开设置，资源管理器重启后自动补挂。 | 149 |
| crates/whisker-platform-win/src/window.rs | 宠物窗口：分层、置顶、不进任务栏、不抢焦点的无边框窗口，逐像素 alpha 经 UpdateLayeredWindow 上屏。 | 743 |
| **whisker-render** | | |
| crates/whisker-render/src/bubble.rs | 气泡：圆角对话框加一条指向猫的尾巴，里面排好文字。整块透明背景，画在猫的窗口里。 | 123 |
| crates/whisker-render/src/canvas.rs | Canvas：tiny-skia 的薄封装。统一线型、路径构造与裁剪，画法代码只管形状与颜色。 | 461 |
| crates/whisker-render/src/cat/tests.rs | 默认猫画法的单元测试。 | 213 |
| crates/whisker-render/src/cat.rs | 默认猫的程序化骨骼画法。坐标是 192×192 的逻辑画布，猫朝右，朝左时整体镜像。 | 1287 |
| crates/whisker-render/src/frame.rs | Frame：一块预乘 alpha 的 RGBA 像素，内核与平台层之间搬运画面的唯一格式。 | 136 |
| crates/whisker-render/src/lib.rs | 渲染：把姿态与文字画成预乘 RGBA 像素。纯计算，不碰 OS，headless 与各平台共用。 | 10 |
| crates/whisker-render/src/look.rs | 配色包：把 mod 用 `voocat.look` 交来的一张表合进猫的配色。 | 198 |
| crates/whisker-render/src/props.rs | 开箱道具的画法：包裹、铭牌、罐头电话、信号波纹。坐标是猫那块 192×192 的逻辑画布， | 786 |
| crates/whisker-render/src/scene.rs | 整窗合成：上面 96 给气泡，下面 192 是猫。窗口的像素就是这里画出来的。 | 392 |
| crates/whisker-render/src/text.rs | 文字：用系统字体把一段话排成行再栅格化。逐字符排版，中文够用，不做连写与复杂断词。 | 519 |
| **xtask** | | |
| crates/xtask/src/main.rs | 仓库工具：生成并校验 ARCHITECTURE.md 的文件索引。`cargo run -p xtask -- index [--check]`。 | 153 |
<!-- index:end -->
