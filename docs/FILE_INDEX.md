# 文件索引

> 由 `cargo run -p xtask -- index` 从 `crates/` 下各 `.rs` 文件首行 `//!` 及内置资源/样例自动生成，**不要手改**。架构与硬红线见 `ARCHITECTURE.md`，常见改动入口见 `AGENTS.md` 任务路由。

<!-- index:start -->
## Crate 总览

| Crate | 源码目录 | 文件数 | 总行数 | 入口 |
|---|---|---:|---:|---|
| `voocat` | `crates/voocat/src/` | 321 | 63190 | `lib.rs` / `main.rs` |
| `whisker-core` | `crates/whisker-core/src/` | 375 | 78819 | `lib.rs` |
| `whisker-llm` | `crates/whisker-llm/src/` | 21 | 3149 | `lib.rs` |
| `whisker-mod` | `crates/whisker-mod/src/` | 63 | 10391 | `lib.rs` |
| `whisker-platform` | `crates/whisker-platform/src/` | 35 | 9084 | `lib.rs` |
| `whisker-platform-win` | `crates/whisker-platform-win/src/` | 163 | 34118 | `lib.rs` |
| `whisker-render` | `crates/whisker-render/src/` | 132 | 28413 | `lib.rs` |
| `xtask` | `crates/xtask/src/` | 22 | 3731 | `main.rs` |
| **合计** | - | **1132** | **230895** | - |

## 源码索引

### voocat（321 个文件，63190 行）

> 路径前缀：`crates/voocat/src/`

| 文件 | 职责 | 行数 |
|---|---|---:|
| `lib.rs` | VooCat 独立共享模块入口：对外暴露可被测试与后续模块直接复用的纯逻辑与后台拉取能力。 | 6 |
| `main.rs` | 产品入口：解析子命令、初始化目录与日志，然后把活交给各 whisker crate。业务不写在这里。 | 135 |
| `builtin.rs` | 内置 mod：跟着 exe 一起发的默认内容。用户可以用同 id 的 mod 盖掉，也可以用 `voocat mod disable` 停掉。 | 31 |
| `cli.rs` | 子命令解析与分发。手写而不用 clap：命令很少，省依赖，AI 也能一眼看完。 | 274 |
| `cli/help.rs` | `voocat help` 输出的命令行帮助文本。 | 102 |
| `cli/opts.rs` | 轻量命令行选项解析器：支持 `--key value` 与 `--flag`，不依赖外部参数解析库。 | 88 |
| `cli/r21_tests.rs` | R21 接线的 CLI 参数解析、帮助文案与错误分支测试。 | 79 |
| `cli/support.rs` | 命令行分发的选项解析辅助、退出码收敛与子命令选项表定义。 | 121 |
| `cli/tests.rs` | 命令行子命令解析、选项校验与退出码约定单元测试。 | 49 |
| `cli/tests/exit_codes.rs` | 命令行子命令退出码约定、参数校验矩阵与提示文本一致性测试。 | 258 |
| `cli/tests/static_checks.rs` | 命令行静态一致性检查单元测试：全局选项冲突、USAGE/dispatch 同步与控制命令覆盖率。 | 217 |
| `cli/tests/static_checks/scan.rs` | 命令行静态检查的源码扫描、注释剥离与语法切分辅助函数。 | 154 |
| `commands/mod.rs` | 子命令实现。每个命令一个文件，对外只有 `run`。 | 28 |
| `commands/bench.rs` | bench：headless 性能剖析与 24 小时模拟稳定性压测。 | 203 |
| `commands/bench/render.rs` | bench 单帧渲染耗时基准：对代表性姿态与气泡先热身，再统计耗时分布。 | 108 |
| `commands/bench/soak.rs` | bench 命令的 24 小时确定性虚拟长跑压测与状态不变量校验。 | 273 |
| `commands/control.rs` | status、stop、shot、frame、pomodoro 与 sim-*：命令行通过控制通道和运行中的实例对话。sim-* 是测试用的注入。协议见 `runtime::control`。 | 214 |
| `commands/control/pomodoro.rs` | `voocat pomodoro` 命令行子命令实现：校验预设/自定义互斥参数并通过控制通道驱动实例番茄钟。 | 113 |
| `commands/control/sim.rs` | `sim-*` 与 `say` 控制命令：向运行中的实例注入光标、拖动、微动作、前台窗口、时间、会话与对话交互。 | 361 |
| `commands/control/sim/play.rs` | 桌面氛围、环境互动、猫窝、小剧场、快捷倒计时与猫步计步器 `sim-*` 控制命令。 | 352 |
| `commands/control/sim/world.rs` | 窗口地形注入、跳跃与开箱交互（`sim-windows`/`sim-jump`/`sim-onboard`/`sim-text`/`sim-call`）控制命令实现。 | 190 |
| `commands/control/terrain.rs` | `dump-terrain` 客户端命令与 `sim-windows --file` fixture 提取辅助函数。 | 182 |
| `commands/control/terrain_svg.rs` | 零依赖静态 SVG 地形诊断图渲染器（纯字符串拼装，不含窗口标题或可执行路径）。 | 268 |
| `commands/control/terrain_svg/fixture.rs` | 地形诊断 SVG 的 JSON fixture 解析与几何校验。 | 125 |
| `commands/control/terrain_svg/tests.rs` | 静态 SVG 地形诊断图渲染、隐私脱敏与参数校验单元测试。 | 75 |
| `commands/control/tests.rs` | `commands::control` 的离线解析与文本格式化单元测试。 | 206 |
| `commands/doctor/mod.rs` | 只读脱敏排障快照引擎：汇总版本、实例、设置摘要、大模型配置状态、mod 列表、数量统计与脱敏日志尾部。 | 211 |
| `commands/doctor/collect.rs` | 只读脱敏排障快照的数据采集辅助：实例、设置、大模型配置、Mod 状态、数量统计与脱敏日志尾部。 | 248 |
| `commands/doctor/redact.rs` | 排障快照脱敏器：清除 API 密钥、Bearer token、`api_key` 键值对、URL 凭证与用户主目录路径。 | 240 |
| `commands/doctor/tests.rs` | 排障快照脱敏与环境变量隔离单元测试。 | 240 |
| `commands/instance.rs` | `voocat instance list\|start\|stop`：列出已知与运行中的实例、拉起新猫或停止指定实例。 | 96 |
| `commands/llm.rs` | llm：探活与看配置。chat：跟猫说一句话，回答出现在猫的气泡与日志里。 | 92 |
| `commands/mod_switch.rs` | mod 的停用、启用与卸载：在 mods 目录里放或拿走记号文件，或安全移除外部 mod 目录，再让运行中的实例重载。 | 114 |
| `commands/mod_switch/tests.rs` | `commands::mod_switch` 单元测试：校验 id 防护、内置 mod 拒卸、符号链接防护与状态记录清理。 | 214 |
| `commands/mods.rs` | mod 命令：列出与重载运行中实例的 mod；不起实例也能检查一个 mod 目录，给 mod 作者用。 | 217 |
| `commands/mods/format.rs` | `voocat mod list/check` 的人类可读输出格式化函数。 | 131 |
| `commands/mods/templates.rs` | `voocat mod init` 脚手架模板：支持 v1 `lua` 与 v2 零 Lua 的 `pools` / `sprites` 模板。 | 228 |
| `commands/mods/tests.rs` | `voocat mod` 与 `sim-tool` 命令的格式化、参数校验及脚手架单元测试。 | 186 |
| `commands/mods_smoke.rs` | `mod check --smoke` 离线冒烟测试引擎：在隔离沙箱中加载目标 mod 并依次触发常见 speech、signal 与定时器回调。 | 264 |
| `commands/mods_smoke/stage.rs` | 离线冒烟测试的临时隔离目录复制（含文件数/体积上限）与脱敏模拟快照。 | 118 |
| `commands/mods_smoke/tests.rs` | `mods_smoke` 离线冒烟引擎的单元测试（正常 mod、抛错熔断、越权拦截与死循环预算保护）。 | 178 |
| `commands/mods_smoke/tests/sprites.rs` | `mods_smoke` 官方示例全量冒烟、序列帧损坏拦截与检查输出描述单元测试。 | 206 |
| `commands/pack.rs` | mod 包的导入与导出：把别人发来的 zip 装进 mods 目录，把装着的 mod 打成 zip 发给别人。 | 242 |
| `commands/pack/cli.rs` | mod 包导出落盘、运行中实例重载通知以及 `voocat mod import` / `export` 命令行入口。 | 205 |
| `commands/pack/tests.rs` | mod 导入导出命令的单元测试，覆盖安装、回滚、覆盖与通知归类。 | 192 |
| `commands/pack/tests/export_and_notify.rs` | mod 导入导出命令的导出覆盖、非法 id 拒绝、实例通知归类与符号链接拦截测试。 | 165 |
| `commands/pack/tests/locking.rs` | mod 导入并发互斥锁、陈旧锁清理与撤回报错单元测试。 | 100 |
| `commands/reminder.rs` | reminder：手动定时提醒的增删查、启停与清理，支持周期（Interval）、每天/按周定点（Daily）与单次定点（Once）。 | 266 |
| `commands/reminder/format.rs` | 手动定时提醒 CLI 的输出格式化（JSON / 人类可读列表）与实例重读通知状态辅助。 | 177 |
| `commands/reminder/schedule.rs` | reminder 三模式调度参数解析：支持周期（Interval）、每天定点（Daily）与单次定点（Once）。 | 200 |
| `commands/reminder/tests.rs` | reminder 子命令单元测试：通知结果文案、参数校验与三模式增删查回环。 | 263 |
| `commands/render.rs` | render：headless 把猫画成 PNG。不建窗口，SSH 会话里也能验渲染结果。 | 206 |
| `commands/render/args.rs` | `voocat render` 命令行参数解析与校验：遮挡矩形、帧数、气泡档位、品种、体格与范围数值。 | 223 |
| `commands/render/poses.rs` | `voocat render --pose` 的命名姿态表与多帧条带时长约定，核心动作直接复用 `whisker_core::behavior::sample_preview_pose`。 | 254 |
| `commands/render/poses/meta.rs` | 命名姿态元数据：默认多帧条带采样时长、退出演出主题与互动扩展道具映射。 | 77 |
| `commands/render/poses/presets.rs` | `voocat render --pose` 的静态与手工编排预设姿态表（含基础表情、惊吓、落地与疾冲姿态）。 | 198 |
| `commands/render/poses/tests.rs` | `voocat render --pose` 命名姿态表单元测试：核心采样器对齐与表情通道符号校验。 | 109 |
| `commands/render/props.rs` | 道具预览与开箱第三幕铭牌渲染：支持包裹、铭牌刻字/擦除、信号波与整窗叠加预览（详见 `props/overlays.rs`）。 | 373 |
| `commands/render/props/overlays.rs` | 道具整窗场景预览辅助：猫窝、气泡皮肤、深夜月光柔化、桌面小水碗、呼吸引导光环与番茄钟进度弧。 | 398 |
| `commands/render/tests.rs` | headless 渲染命令单元测试：诊断 JSON、探头裁剪与参数校验。 | 130 |
| `commands/selftest.rs` | selftest：headless 自检，不建窗口。每项检查有名字、结果与细节，`--json` 给 AI 读。 | 150 |
| `commands/settings.rs` | `voocat settings show\|set`：查看或修改音量、静音、漫步频率、窗顶地形、开机自启与大模型配置，并通知运行中的实例热重载。 | 235 |
| `commands/settings/validate.rs` | `voocat settings` 参数解析、LLM 配置草稿校验与单元测试。 | 65 |
| `commands/usage.rs` | usage：读某一天（或最近多天）的使用记录并汇总，支持 `--summary` 产出脱敏猫味回顾小结，以及 `--tokens` 查看四项独立的 token 用量统计。默认今天，无记录按零算，不报错。 | 260 |
| `commands/usage/date.rs` | usage 命令的日期解析、多天窗口读取与时长文案格式化。 | 120 |
| `commands/usage/llm.rs` | 每日使用回顾的大模型口吻润色与脱敏回退：仅发送 `usage_summary::llm_fact_brief`，无模型或失败时回退规则模板。 | 112 |
| `commands/usage/llm/tests.rs` | 每日使用回顾大模型润色、脱敏回退与参数校验单元测试。 | 194 |
| `commands/usage/tests.rs` | 命令行 `usage` 子命令单元测试（日期校验、汇总回顾与 `--tokens` 统计输出）。 | 230 |
| `crash.rs` | 崩溃报告与启动自检清理：捕获未处理 panic 写脱敏报告，启动时清理过期日志、崩溃记录与孤儿临时文件。 | 265 |
| `crash/redact.rs` | 崩溃报告正文的提取、控制字符转义、密钥脱敏与长度截断。 | 131 |
| `crash/tests.rs` | 崩溃报告脱敏、落盘、损坏配置隔离与过期文件清理的单元测试。 | 130 |
| `data_dir.rs` | 数据目录启动自动迁移与自定义路径指针文件管理。 | 232 |
| `data_dir/fs_ops.rs` | 数据目录迁移的文件树无覆盖复制、空目录判断与跨平台路径归一化/重叠检测辅助。 | 202 |
| `data_dir/lock.rs` | 数据目录自动迁移的跨实例文件锁、过期锁清理与目录存在性辅助函数。 | 100 |
| `data_dir/pointer.rs` | 数据目录启动日志输出与自定义路径指针文件校验、读取和原子保存。 | 101 |
| `data_dir/tests.rs` | 数据目录自动迁移、并发锁与路径边界单元测试。 | 173 |
| `data_dir/tests/edge_cases.rs` | 数据目录指针读写、目录边界跳过、并发迁移锁与路径重叠检测单元测试。 | 175 |
| `instances.rs` | 多实例管理：列出已知与运行中的猫、分配新编号、拉起新实例与通过控制管道停止实例。 | 177 |
| `llm_config.rs` | 大模型配置：`<数据根>/config/llm.toml`。没写配置但环境里有 key 时按预设自动启用。 | 265 |
| `llm_config/models.rs` | 大模型可用列表查询与表单参数解析，供首次开箱与设置面板在后台线程复用。 | 173 |
| `llm_config/scrub.rs` | 大模型配置文件 `llm.toml` 的解析错误摘要与 `api_key` 脱敏工具。 | 111 |
| `llm_config/tests.rs` | 大模型配置加载、环境变量预设回退与密钥校验单元测试。 | 217 |
| `llm_config/tests/models_and_scrub.rs` | 大模型配置默认保存、模型拉取密钥复用防护与日志脱敏回归测试。 | 152 |
| `llm_fail.rs` | 大模型失败时的基础回应：把错误归类成与开箱第四幕共用的猫的话，并控制播报频率与恢复提示。 | 185 |
| `llm_fail/tests.rs` | 大模型失败分类、播报频率与恢复提示纯逻辑单元测试。 | 202 |
| `onboard.rs` | 首次开箱的纯逻辑：名字校验、暗号校验、进度持久化、呼叫喵星结果归类与配置写盘。 | 264 |
| `onboard/store.rs` | 首次开箱进度持久化以及猫名（`persona.toml`）、大模型配置（`llm.toml`）原子写盘。 | 106 |
| `onboard/tests.rs` | 首次开箱纯逻辑的单元测试：名字与暗号校验、探活结果归类与配置进度往返。 | 218 |
| `pngutil.rs` | PNG 输出：通过 `whisker_render::frame::Frame::encode_png` 还原普通 alpha 并原子落盘。 | 10 |
| `profile.rs` | 实例档案：每个实例自己的数值、性格、年龄、品种、位置与心思进度，存成 JSON。启动时读，运行中定期写。 | 387 |
| `profile/cases.rs` | 实例档案的读写 round-trip、损坏保留、记忆清洗与 v1 性格升级单元测试。 | 278 |
| `reminders.rs` | 手动定时提醒：存成 JSON。命令行与实例里的大模型都会改它，改动一律在跨进程锁里读、改、写，不互相盖。 | 219 |
| `reminders/format.rs` | 提醒星期规范化、解析、中文格式化与单次提醒动态展示标签纯函数。 | 50 |
| `reminders/lock.rs` | 提醒表与 `voocat mod import` 共用的跨进程文件锁及过期锁清理。 | 100 |
| `reminders/parse.rs` | 定时提醒日期、时刻、间隔解析与单行文本安全清洗辅助函数。 | 103 |
| `reminders/store.rs` | 手动定时提醒 JSON 表的校验读取、跨进程加锁原子更新、7 天清理与新编号生成。 | 151 |
| `reminders/tests.rs` | 手动定时提醒落盘校验、上限约束、7 天清理与跨进程原子读写单元测试。 | 267 |
| `reminders/tests/format.rs` | 手动定时提醒时长、时钟、重复日、本地日期与单次标签解析格式化单元测试。 | 232 |
| `replay.rs` | 确定性事件录制格式与离线回放引擎，全部序列化 DTO 驻留 `voocat` 以守住内核零依赖。 | 85 |
| `replay/dto.rs` | 脱敏 NDJSON 事件录制格式 DTO、受限写出器与内置多场景示例生成器。 | 207 |
| `replay/dto/sample.rs` | 脱敏 NDJSON 内置多场景示例生成器与示例文件写出函数。 | 129 |
| `replay/runner.rs` | 确定性离线回放执行器与核心不变量校验器。 | 271 |
| `replay/runner/convert.rs` | 离线回放记录到内核 `World` 与 `Event` 的校验与转换。 | 200 |
| `replay/tests.rs` | `voocat replay` 脱敏录制、确定性回放、隐私门控与异常输入单元测试。 | 152 |
| `runtime/mod.rs` | 实例运行时：主循环。窗口消息、控制通道、节拍翻成 Event 喂给内核，Effect 交给平台执行。 | 276 |
| `runtime/brain.rs` | 脑子：把现状交给大模型，决定说什么、做什么，并把结果经 channel 交回主循环。 | 275 |
| `runtime/brain/lane_tests.rs` | 双泳道单线程 panic 隔离与 `pending` 清理回归测试。 | 154 |
| `runtime/brain/memory.rs` | 长期记忆（`ID-09`）：分级权重（核心事实 / 普通记录 / 周期摘要）、自动压缩合并与向后兼容读写。 | 174 |
| `runtime/brain/memory/compact.rs` | 长期记忆的评级信号词、分级压缩合并、有界提示词拼装与非核心淘汰辅助。 | 248 |
| `runtime/brain/memory_tests.rs` | 长期记忆分级权重、自动压缩与向后兼容读写单元测试（`ID-09`）。 | 167 |
| `runtime/brain/poll.rs` | 大脑的回包轮询、聊天流式预览累积、泳道异常回收与对话历史记录。 | 132 |
| `runtime/brain/tests.rs` | 脑子的单元测试：记忆、同类只排一件、死了的工作线程与请求内容。 | 239 |
| `runtime/brain/tests/speech_and_history.rs` | 脑子台词清洗、引号边界处理与聊天历史长度上限单元测试。 | 57 |
| `runtime/brain/tests/trace_and_tools.rs` | 脑子的工具表、mod 工具替换与聊天流式预览单元测试。 | 187 |
| `runtime/brain/tests/trace_and_tools/logging.rs` | 脑子的请求/响应日志脱敏追踪与落盘单元测试。 | 188 |
| `runtime/brain/token_usage.rs` | 运行时 token 用量轻量持久化与只读汇总查询（按总量、按日、按服务商、按模型）。 | 207 |
| `runtime/brain/token_usage/tests.rs` | token 用量持久化与只读汇总查询单元测试。 | 113 |
| `runtime/brain/token_usage/types.rs` | token 用量数据结构：累计用量、分组桶与只读汇总视图。 | 81 |
| `runtime/brain/tools.rs` | 猫自带的大模型内置工具清单定义。 | 131 |
| `runtime/brain/trace.rs` | 大模型发言请求与响应的日志格式化与凭据脱敏辅助。 | 150 |
| `runtime/brain/trace/redact.rs` | 凭据脱敏与单行日志截断辅助：对密钥、Bearer/Basic 头、URL userinfo 与独立令牌先脱敏再按字边界截断。 | 248 |
| `runtime/brain/trace/redact/tokens.rs` | 独立令牌识别（`sk-`、智谱密钥格式）脱敏与按字符边界省略截断辅助。 | 56 |
| `runtime/brain/trace/tests.rs` | 大模型日志格式化与凭据脱敏单元测试。 | 123 |
| `runtime/brain/worker.rs` | 大脑双泳道后台工作线程（聊天与反应）启动、存活守卫与测试用离线假实现。 | 228 |
| `runtime/context.rs` | 提示词：把猫的身份、现状与刚发生的事整理成给大模型的话。只做文字，不发请求。 | 307 |
| `runtime/context/format.rs` | 运行时系统提示词的状态、时段、行为、互动与短事件中文文案映射。 | 195 |
| `runtime/context/tests.rs` | 提示词拼装、人设读取与窗口标题隐私边界单元测试。 | 306 |
| `runtime/context/tests/prompt_sections.rs` | 系统提示词中的 mod 人设补充、记忆分级预算与提醒摘要注入单元测试。 | 210 |
| `runtime/control.rs` | 控制协议：命令行与实例之间的 JSON 行协议。请求与回复各一行，经 Platform 的控制通道走。 | 229 |
| `runtime/control/bio_debug.rs` | Phase 2 T6 生理调试控制协议解析与执行：支持四分区快照查询、状态写入、仅内存 `BioTuning` 覆盖/重置与时间快进。 | 163 |
| `runtime/control/capture.rs` | 控制通道的截图与窗口抓帧命令（`shot`/`frame`）及矩形裁剪辅助函数。 | 82 |
| `runtime/control/env_act.rs` | 窗台晒太阳与猫抓板解压环境互动控制协议解析与执行处理器（`sim-env`）。 | 75 |
| `runtime/control/handle.rs` | 控制指令派发与事件投递：将解析后的 `Control` 分发给 `App` 各子系统并返回 JSON 回复。 | 245 |
| `runtime/control/laser.rs` | 激光红点逗猫控制协议解析与执行（`sim-laser on\|off\|status`）。 | 68 |
| `runtime/control/nest_pawprints.rs` | 桌面猫窝小基地（`sim-nest`）与踩踩肉垫印（`sim-pawprints`）控制协议解析与执行处理器。 | 92 |
| `runtime/control/parse.rs` | 控制协议 JSON 行命令解析器，将请求文本反序列化为 `Control` 枚举。 | 277 |
| `runtime/control/parse/sim.rs` | 控制协议的模拟、同伴与开箱引导命令解析（`sim-jump`、`peer-ping`、`sim-onboard`、`sim-text`、`sim-call`、`sim-micro`）。 | 132 |
| `runtime/control/parse/windows.rs` | 控制协议 `sim-windows` 窗口列表解析与边界校验。 | 123 |
| `runtime/control/peek_box.rs` | 「钻纸箱躲猫猫」控制协议解析与执行（`sim-peek-box start\|swat\|pop\|stop\|status`）。 | 54 |
| `runtime/control/peer_skit.rs` | 多猫同屏互动小剧场（`sim-skit`）控制协议解析与执行处理器。 | 54 |
| `runtime/control/pomodoro.rs` | 番茄钟控制协议解析、执行与状态 JSON 序列化。 | 130 |
| `runtime/control/sim.rs` | 控制协议测试注入与开箱模拟处理：拖动、窗口列表、连续跳跃、同伴广播与开箱交互。 | 265 |
| `runtime/control/terrain.rs` | 脱敏桌面地形快照导出（`dump-terrain`）：白名单裁剪窗口字段并确保控制回复不超单行帧上限。 | 103 |
| `runtime/control/terrain/tests.rs` | 脱敏地形快照导出白名单裁剪、单行上限与分类往返测试。 | 203 |
| `runtime/control/tests.rs` | 控制协议解析与分发的单元测试。 | 349 |
| `runtime/control/tests/commands.rs` | 控制命令全分支往返解析、气泡类型与番茄钟状态契约单元测试。 | 244 |
| `runtime/control/tests/commands_features.rs` | 零食投喂、毛线球、微天气、环境互动、猫窝、肉垫印与多猫小剧场控制命令契约单元测试。 | 331 |
| `runtime/control/tests/timer_pedometer.rs` | 快捷喝水歇眼倒计时（`sim-timer`）与每日猫步计步器（`sim-pedometer`）双向控制协议契约测试。 | 80 |
| `runtime/control/tests/water_bowl_todo.rs` | `sim-drink`、`sim-todo-clear`、`sim-breathe` 与 `sim-plant` 控制协议解析与分发契约单元测试。 | 276 |
| `runtime/control/timer_pedometer.rs` | 快捷喝水歇眼倒计时（`sim-timer`）与每日猫步计步器（`sim-pedometer`）控制协议解析与执行处理器。 | 97 |
| `runtime/control/treat.rs` | 小鱼干 / 猫条交互投喂控制协议解析与执行（`sim-treat fish\|tube\|status`）。 | 48 |
| `runtime/control/water_bowl_todo.rs` | 桌面小水碗喝水打卡（`sim-drink`）、今日便签全清庆贺（`sim-todo-clear`）、道具复位（`sim-reset-props`）、呼吸引导（`sim-breathe`）、小花盆（`sim-plant`）与专注里程碑彩蛋（`sim-milestone`）控制面处理。 | 180 |
| `runtime/control/weather.rs` | 桌面微天气氛围控制协议解析与执行处理器（`sim-weather`）。 | 64 |
| `runtime/control/yarn.rs` | 可拨动桌面毛线球控制协议解析与执行（`sim-yarn spawn\|flick\|stop\|status [--vx <值>]`）。 | 84 |
| `runtime/driver.rs` | 驱动：窗口事件翻成内核事件，内核效果交给平台执行。运行时的“手脚”。 | 251 |
| `runtime/driver/ambient_audio.rs` | 运行时伴随环境音循环驱动（ID-58 / ID-66 / ID-83）：按 `App::active_ambient_sound()` 与昼夜/月光柔和音量增量同步播放器状态，支持番茄钟自动联动与音量变更重合成，静默态与退出时立刻静音。 | 299 |
| `runtime/driver/brain_io.rs` | 运行时大模型回包处理、快捷聊天门控、情绪感知主动闲聊与失败恢复。 | 261 |
| `runtime/driver/brain_io/mood_chat.rs` | 情绪感知主动闲聊触发器：长冷却平静间隙结合今日专注小结、三元情绪与显式记忆发起暖心闲聊，支持异步大模型润色与离线优雅降级。 | 243 |
| `runtime/driver/brain_io/quick_chat.rs` | 桌面内联快捷聊天栏门控与轮询，以及大模型调用失败时的回应与控频处理。 | 154 |
| `runtime/driver/brain_io/tool_tests.rs` | 大模型仅工具回复、常驻确认气泡与记忆分级工具单元测试。 | 325 |
| `runtime/driver/brain_io/tool_tests/reminders.rs` | 大模型定时提醒工具（set_reminder / list_reminders / cancel_reminder）参数校验与落盘单测。 | 174 |
| `runtime/driver/brain_io/tool_tests/reminders/list_cancel.rs` | 定时提醒列表查询、过滤、截断上限与异步取消工具单测。 | 159 |
| `runtime/driver/brain_io/tools.rs` | 大模型与 mod 共用的内置工具分派、工具兜底话术与后台线程收尾（提醒类工具见 `reminders` 子模块）。 | 331 |
| `runtime/driver/brain_io/tools/reminders.rs` | 大模型定时提醒工具（set_reminder / list_reminders / cancel_reminder）与绝对时间点解析。 | 201 |
| `runtime/driver/brain_io/tools/reminders/query.rs` | 大模型定时提醒工具的查询与取消分支（list_reminders / cancel_reminder）。 | 87 |
| `runtime/driver/brain_io_tests.rs` | 运行时大模型回包处理、快捷聊天门控与日志脱敏单元测试。 | 275 |
| `runtime/driver/brain_io_tests/gates_and_usage.rs` | 大模型回包脱敏、隐私/离场门控与 token 用量落盘单元测试。 | 243 |
| `runtime/driver/care.rs` | 领养纪念日、固定节假日彩蛋与久坐/熬夜通宵分级主动关怀的运行时周期接线。 | 332 |
| `runtime/driver/control_io.rs` | 控制通道与卡顿恢复：控制请求日志脱敏、排队请求处理与主循环卡顿后重装低级键鼠钩子。 | 73 |
| `runtime/driver/debug.rs` | 运行时调试面板的快照组装、4Hz 推送与双向编辑/动作触发轮询。 | 266 |
| `runtime/driver/debug/bio.rs` | 运行时生理调试内存态管理：直连真实 `World` 生理状态、`BioTuning` 覆盖、`BioAuditRing` 日志采集与动作执行。 | 443 |
| `runtime/driver/debug/bio_panel.rs` | Phase 2 T6 调试面板 4 分区 UI 视图模型与 Win7 微软雅黑兼容纯文本/JSON 渲染器（零彩色 Emoji）。 | 395 |
| `runtime/driver/debug/bio_tests.rs` | Phase 2 T6 调试面板四分区、仅内存 `BioTuning` 覆盖、`BioAuditRing` 采集与控制协议离线单测。 | 356 |
| `runtime/driver/debug/cli.rs` | 调试窗口常用 CLI 快捷命令派发：内存态指令复用 `control::handle`，外部/IO 指令在后台线程异步执行。 | 213 |
| `runtime/driver/debug/cli/process.rs` | 调试窗口 CLI 快捷命令标签映射、外部子命令参数构造与子进程执行辅助。 | 172 |
| `runtime/driver/debug/cli/worker.rs` | 调试 CLI 快捷命令后台线程队列、并发去重守卫与已完成结果回收。 | 106 |
| `runtime/driver/debug/snapshot.rs` | 调试面板 4Hz 快照组装与地形诊断摘要单槽缓存。 | 253 |
| `runtime/driver/debug/triggers.rs` | 调试面板的动作直触、番茄钟命令转发与地形刷新执行辅助方法。 | 162 |
| `runtime/driver/dialogs.rs` | 调试面板切换、托盘右键菜单、原生设置面板、我的猫咪档案与今日便签入口（Windows 优先非阻塞打开，主循环零卡顿）。 | 459 |
| `runtime/driver/dialogs/finish.rs` | 非阻塞弹窗（设置面板、我的猫咪档案、今日便签）的每帧结果轮询与关闭后应用逻辑。 | 342 |
| `runtime/driver/effects.rs` | 内核效果执行：窗口移动、渲染呈帧、语音插曲润色、开箱落盘与提示音播放。 | 226 |
| `runtime/driver/layout.rs` | 运行时显示器热插拔重排、档案读写与提醒重载驱动方法。 | 218 |
| `runtime/driver/mood_vocal.rs` | 多情绪拟猫声谱运行时控制器（Batch 77 · ID-89）：严守静音、免打扰、全屏、密码框、隐私遮挡与离场门控，并维护单类独立冷却与全局最小间隔防连发。 | 270 |
| `runtime/driver/onboard.rs` | 运行时首次开箱输入窗轮询、提交与状态同步方法。 | 261 |
| `runtime/driver/onboard/models.rs` | 运行时首次开箱第四幕大模型列表异步拉取、序号去重与重置逻辑。 | 99 |
| `runtime/driver/pomodoro_window.rs` | 番茄钟独立迷你计时浮窗（方案 B）的运行时驱动与极简读数胶囊（方案 A）纯映射辅助。 | 300 |
| `runtime/driver/reminders.rs` | 运行时提醒气泡队列、确认回写、隐私/聊天让位恢复、主动关怀轮询与多实例重载广播。 | 282 |
| `runtime/driver/settings.rs` | 运行时应用设置同步与设置/大模型配置热重载驱动方法。 | 106 |
| `runtime/driver/weather_sync.rs` | 桌面微天气非阻塞后台同步与调试摘要：接入 `voocat::weather_sync::WeatherSyncer`，按冷却周期轮询实况并静默降级异常。 | 241 |
| `runtime/driver/wind_down.rs` | 定时收尾陪伴模式（午间小憩 / 晚安仪式，ID-81）的运行时驱动与菜单交互辅助。 | 75 |
| `runtime/helpers.rs` | 运行时辅助函数与 `App` 单轮步进收口方法。 | 211 |
| `runtime/helpers/cat_attributes_view.rs` | 猫咪属性面板运行时视图桥接：将 `World::cat_attributes_snapshot()` 组装为跨平台 `CatAttributesView`。 | 217 |
| `runtime/helpers/hub.rs` | 传感器中枢命名锁竞选、使用记录清理与提醒摘要同步辅助。 | 110 |
| `runtime/helpers/render.rs` | 运行时整窗渲染组装、窗口定位与常驻气泡动作按钮命中点击辅助。 | 221 |
| `runtime/helpers/render_overlays.rs` | 运行时场景只读叠层映射辅助：将内核激光、氛围、毛线球、微天气与逗猫神态映射为渲染叠加参数。 | 340 |
| `runtime/helpers/render_overlays_ambient_tests.rs` | 动作强绑定头顶氛围粒子、毛线球安全区夹紧与激光红点退场的实机叠层回归单测（R113）。 | 156 |
| `runtime/helpers/render_overlays_hand_play_tests.rs` | 自然鼠标逗猫神态微调（4 档 `HandPlayReaction` + 隐私/勿扰门控）与 2x DPI 小花盆/暖绒猫窝构图边界回归单测（R114）。 | 235 |
| `runtime/helpers/render_overlays_plant_tests.rs` | 桌面小花盆实时渲染叠层接线离线单测（覆盖五阶成长映射、浇水脉动、微风相位、勿扰/遮盖门控与非有限值保护）。 | 139 |
| `runtime/helpers/render_overlays_scene.rs` | 运行时场景活动叠层与整窗扩展叠层映射：汇总晒太阳、抓板、爪印、猫窝、水碗、呼吸光环、专注弧、桌面绿植、番茄钟胶囊与闲置微剧场。 | 499 |
| `runtime/helpers/render_overlays_tests.rs` | 运行时场景只读叠层映射辅助的离线单元测试（覆盖激光、毛线球、氛围、微天气、晒太阳、抓板、肉垫爪印、暖绒猫窝与配饰）。 | 298 |
| `runtime/helpers/render_overlays_tests_morning.rs` | 运行时场景晨光微光叠层测试子模块：覆盖 `dew_drop`、`morning_sun` 渲染、静默门控与全量叠层共存。 | 272 |
| `runtime/helpers/render_overlays_tests_scene.rs` | 运行时场景叠层测试子模块：覆盖小水碗、外观风格、专注环、呼吸光环、静默门控、仪式感与轻庆祝彩屑。 | 586 |
| `runtime/helpers/render_overlays_tests_wind_down.rs` | 运行时场景午间小憩与晚安仪式叠层测试子模块：覆盖 `wind_down_glow`、`night_lamp` 渲染、静默门控与多叠层共存。 | 481 |
| `runtime/helpers/standalone_bubble.rs` | 独立发言气泡弹窗管理：按纯系统 DPI 排版渲染、随猫头动态定位与贴边夹紧、支持上下翻边及按钮点击回传。 | 460 |
| `runtime/helpers/sticker.rs` | 透明 PNG 萌态贴纸导出辅助（ID-55）：渲染 384×384 高清透明帧并安全落盘至 `stickers/` 目录。 | 196 |
| `runtime/init.rs` | 实例运行时启动引导：日志清理、控制通道监听、存档/配置/mod/大模型加载与开箱触发。 | 280 |
| `runtime/init/post_boot.rs` | 启动后装配：应用设置、传感器中枢竞选、mod/档案/提醒/人设/大模型加载与开箱触发。 | 120 |
| `runtime/init/setup.rs` | 启动前置装配辅助：控制通道监听、显示器枚举、档案与设置加载、字体及后台线程启动。 | 127 |
| `runtime/menu.rs` | 宠物右键上下文菜单构建与调试选项分发（按重要性分为对话、照顾玩耍、专注陪伴与档案系统四级）。 | 368 |
| `runtime/menu/actions.rs` | 宠物右键菜单与调试面板共用的移动、跳跃、气泡门控、窗口刷新与设置落盘辅助方法。 | 244 |
| `runtime/menu/christmas.rs` | 平安夜限定隐藏菜单与圣诞彩蛋状态机：12/24–12/26 自动浮现、全年聊天暗号解锁、6 项圣诞互动与氛围无损还原。 | 520 |
| `runtime/menu/companion.rs` | 右键菜单中的陪伴与日常交互项（番茄钟、今日回顾、追逐游戏、钻纸箱躲猫猫、丢毛线球、投喂零食、今日便签与「我的猫咪」档案入口）。 | 407 |
| `runtime/menu/companion/appearance.rs` | 右键陪伴与调试触发中的呼吸引导、桌面道具、布局复位与伴随白噪音运行期同步。 | 156 |
| `runtime/mods.rs` | mod 接线：把猫的现状递给 mod，把 mod 交出的意图翻成内核的 Event。 | 256 |
| `runtime/mods/app_sync.rs` | mod 接线在 `App` 侧的同步与快照刷新：工具/人设同步、重载、配色应用、报告日志与只读现状快照。 | 143 |
| `runtime/mods/intents.rs` | mod 钩子派发、工具路由、意图落地与气泡排队刷新。 | 264 |
| `runtime/mods/mapping.rs` | mod 接线键值映射：把内核枚举、事件原因与信号稳定地翻成 mod 可读的脱敏键值与 JSON 片段。 | 141 |
| `runtime/mods/sprites.rs` | 运行时序列帧形象包桥接：将 `whisker-mod` 编排好的 `sprites.toml` 与 PNG 资产解码为 `whisker-render::sprite_pack::SpritePack`。 | 123 |
| `runtime/mods/tests.rs` | 运行时 mod 接线层的事件与原因键值映射单元测试。 | 174 |
| `runtime/peers.rs` | 同伴在场同步：把本实例的位置与朝向原子写入共享目录，并读取同机其他活着的猫。 | 256 |
| `runtime/peers/tests.rs` | 同伴在场同步单元测试：心跳读写、过期过滤、孤儿清理、动作与睡眠字段往返。 | 213 |
| `runtime/runner.rs` | 实例运行时主循环入口：消息泵节拍、错误退避、档案定时落盘与优雅退出收尾。 | 107 |
| `runtime/sensors.rs` | 感知接线：把平台的查询结果翻成内核事件。前台窗口、空闲时长、可见窗口快照都在这里。 | 260 |
| `runtime/sensors/tests.rs` | 感知层基础辅助（全屏覆盖判定与忽略进程匹配）单元测试。 | 25 |
| `runtime/sensors/windows.rs` | 感知层的窗口快照与 100ms 快通道跟踪轮询辅助。 | 121 |
| `runtime/status.rs` | 状态查询：把实例此刻的样子拼成一份 JSON，`voocat status` 与排障都看它。 | 197 |
| `runtime/status/telemetry.rs` | 状态查询中的身份、情绪、需求、感知与姿态 JSON 序列化辅助。 | 119 |
| `runtime/tests.rs` | 运行时主循环的测试：假窗口配 headless 平台，搭出不碰 OS 的实例。 | 253 |
| `runtime/tests/brain.rs` | 运行时里大模型这条线的测试：回话接上规则版的话、工具名单、请求失败时的表现、mod 改写的话怎么接上来。 | 74 |
| `runtime/tests/brain/replies.rs` | 运行时大模型回话衔接、失败限频提示、身体工具单轮限次与记忆持久化测试。 | 213 |
| `runtime/tests/brain/tools_and_control.rs` | 运行时内置工具校验、批量截断、提醒后台写盘与控制通道日志测试。 | 162 |
| `runtime/tests/brain/tools_and_control/control_pipe.rs` | 控制管道请求丢弃、超时放弃、线程故障日志与内置工具分支完整性测试。 | 160 |
| `runtime/tests/brain_rewrite.rs` | 运行时大模型改写防覆盖与 mod speech 钩子替换时长的单元测试。 | 124 |
| `runtime/tests/builtin.rs` | 默认台词这部分的测试：内置 mod 接上后猫按原因说话，停掉它猫就只剩动作，用户能用自己的版本盖掉它。 | 129 |
| `runtime/tests/builtin/lines.rs` | 默认台词内置 mod 的原因覆盖、无台词静默与菜单摸头即时说话测试。 | 229 |
| `runtime/tests/builtin/look_and_phase.rs` | 默认台词停用覆盖、配色包换色容错、重载清队列与昼夜时段语气测试。 | 266 |
| `runtime/tests/debug_cli.rs` | 调试窗口 CLI 快捷入口参数校验、内存态直调与后台异步派发回填单元测试（不访问真实网络）。 | 195 |
| `runtime/tests/debug_cli/async_cases.rs` | 调试窗口 CLI 后台异步派发、去重、输出截断与 SVG 导出的单元测试。 | 243 |
| `runtime/tests/default_lines.rs` | 内置 `default-lines/init.lua` 台词池完整性（全池 `>= 3` 句）与防连续重复抽取校验。 | 149 |
| `runtime/tests/flavor.rs` | 动作风味台词（`Reason::Flavor`）的集成测试：台词池覆盖与跳过大模型。 | 235 |
| `runtime/tests/flavor/guards.rs` | 动作风味台词的守卫门控短路与副作用意图丢弃回归测试。 | 125 |
| `runtime/tests/llm_fail.rs` | 大模型失败时的基础回应集成测试：按原因说话、配置错一次、临时错一小时一次、聊天按同表说；恢复测试见 `recovery`。 | 149 |
| `runtime/tests/llm_fail/recovery.rs` | 大模型失败后恢复接通提示、历史不污染与空回复保护集成测试。 | 158 |
| `runtime/tests/loop_and_display.rs` | 运行时主循环、拖拽、显示器重排与整窗合成的单元测试。 | 186 |
| `runtime/tests/loop_and_display/display.rs` | 多显示器布局、显示变更、远程连入重排与位置恢复单元测试。 | 170 |
| `runtime/tests/loop_and_display/signals_and_logging.rs` | 运行时信号消费、工具日志去重与整窗合成尺寸断言测试。 | 135 |
| `runtime/tests/mod_tools.rs` | 运行时里 mod 这条线的测试里工具这部分：`sim-tool`、工具名、意图翻成内核事件、mod 读到的现状快照。助手在 `mods.rs`。 | 184 |
| `runtime/tests/mod_tools/state_and_noop.rs` | mod 工具线补充测试：无 mod 实例空操作保护与 mod 读取猫咪现状快照及权限校验。 | 102 |
| `runtime/tests/mods.rs` | 运行时里 mod 这条线的测试里钩子、装载、说话排队、`mod list` 与 `reload` 这部分。 | 74 |
| `runtime/tests/mods/hooks.rs` | 运行时 mod 说话钩子、信号派发、定时器与说话排队测试。 | 275 |
| `runtime/tests/mods/lifecycle.rs` | 运行时 mod 装载、重载、错误日志、熔断停用与隐私退场门控测试。 | 167 |
| `runtime/tests/mods/lifecycle/gates.rs` | 运行时 mod 熔断停用、隐私/退场发言门控与外部移除告警测试。 | 171 |
| `runtime/tests/onboard.rs` | 首次开箱运行时集成测试：用本地假 HTTP 服务与控制命令跑通五幕、错误表、续跑与重播。 | 173 |
| `runtime/tests/onboard/errors_and_replay.rs` | 首次开箱第四幕错误矩阵与菜单重播不覆盖已有配置测试。 | 151 |
| `runtime/tests/onboard/models_and_note.rs` | 开箱第四幕异步拉取模型列表与第一幕便签条同步/落盘集成测试。 | 244 |
| `runtime/tests/peers.rs` | 多实例传感器中枢选举、故障接任与同伴发现的单元测试。 | 161 |
| `runtime/tests/poke.rs` | 运行时短按轻戳、连续狂点烦躁与拖拽阈值分离的回归测试。 | 233 |
| `runtime/tests/reminders.rs` | 运行时提醒气泡队列与非提醒确认互不干扰单元测试。 | 217 |
| `runtime/tests/reminders/preview.rs` | 运行时提醒气泡在大模型改写、流式预览与非提醒确认并发时的挂起恢复测试。 | 148 |
| `runtime/tests/reminders/snooze.rs` | 运行时提醒开箱/退场/隐私门控与非中枢门控单元测试。 | 189 |
| `runtime/tests/reminders/snooze/click_and_restart.rs` | 稍后提醒写盘广播、跨重启不提前重弹与气泡按钮点击全链路回归测试。 | 165 |
| `runtime/tests/settings_dialog.rs` | 运行时托盘退出、设置弹窗应用补丁、改猫名删实例与开箱铭牌聚焦测试。 | 359 |
| `runtime/tests/settings_dialog/companion_menu.rs` | 调试触发器道具/实验动作、右键高频投喂与便签/档案入口、以及伴随白噪音/周报端到端集成测试。 | 566 |
| `runtime/tests/settings_dialog/instance_and_fetcher.rs` | 设置弹窗改猫名与安全删除实例集成测试；模型列表回调测试见 `model_fetcher`。 | 168 |
| `runtime/tests/settings_dialog/instance_and_fetcher/model_fetcher.rs` | 设置弹窗模型列表拉取回调注入与已保存密钥复用集成测试。 | 158 |
| `runtime/tests/settings_dialog/menu_checks.rs` | R112 极简右键菜单收敛（<= 12 项）、开发者调试入口开关、番茄钟阶段展示与新设置字段落盘回环测试。 | 424 |
| `runtime/tests/settings_dialog/nest_and_ambient.rs` | 调试面板「小猫窝」「踩屏幕」、伴随白噪音音量同步与番茄钟自动联动单测（R103 / R104 / R112）。 | 257 |
| `runtime/tests/settings_dialog/r105_companion.rs` | 小配饰持久化同步、「我的猫咪」今日步数展示及快捷闹钟核心状态端到端单元测试。 | 161 |
| `runtime/tests/settings_dialog/r107_drink_todo.rs` | R107 一起喝水打卡（调试触发）、气泡皮肤与深夜月光柔化持久化的离线测试。 | 47 |
| `runtime/tests/settings_dialog/r108_reset_props.rs` | R108 调试触发「道具复位」的猫窝/水碗锚点复位、温和确认气泡与隐私门控离线回归测试。 | 44 |
| `runtime/tests/settings_dialog/r109_daily_mood.rs` | R109 每日心情打卡（调试触发）、隐私/全屏静默落盘、周报心情微栏与宠物档案字段离线回归测试。 | 185 |
| `runtime/tests/settings_dialog/r110_breathing_plant.rs` | R110 调试触发「呼吸放松」（ID-76）与「桌面小花盆」显隐/浇水（ID-79）离线回归测试。 | 128 |
| `runtime/tests/settings_mods.rs` | 运行时打开设置面板时 Mod 回调、Token 用量加载器注入与取消关闭后的 Mod 重载测试；令牌隔离用例见 `stale_token`。 | 231 |
| `runtime/tests/settings_mods/stale_token.rs` | 设置面板关闭后旧 Mod 会话回调不得污染新会话的令牌隔离测试。 | 77 |
| `runtime/tests/terrain.rs` | 运行时窗口地形与跳跃感知测试：双速事件顺序、密码框抢占与快通道降级（复查与穿透见 `terrain_recheck`）。 | 110 |
| `runtime/tests/terrain/fast_poll.rs` | 快通道窗口矩形轮询节流、目标切换即时轮询与禁用跳过回归测试。 | 187 |
| `runtime/tests/terrain/mock.rs` | 窗口地形与跳跃感知测试共用的模拟平台、窗体构造与拖拽落窗辅助。 | 166 |
| `runtime/tests/terrain_control.rs` | 运行时窗口地形控制与状态测试：`sim-windows`/`sim-jump` 解析校验、平台上限、状态字段与热重载。 | 5 |
| `runtime/tests/terrain_control/sim_commands.rs` | 运行时 `sim-windows` 与 `sim-jump` 解析校验、覆盖切换、平台上限与设置热重载测试。 | 255 |
| `runtime/tests/terrain_control/sim_commands/caps_and_jump.rs` | 运行时 `sim-windows` 平台上限截断与 `sim-jump` 自动选目标及跳回地面测试。 | 83 |
| `runtime/tests/terrain_control/tracking_and_dump.rs` | 运行时支撑宽限期、快通道追踪与菜单门控测试（跳跃拒绝与脱敏导出见 `jump_and_dump`）。 | 210 |
| `runtime/tests/terrain_control/tracking_and_dump/jump_and_dump.rs` | 模拟跳跃结构化拒绝原因码与实时脱敏地形导出测试。 | 76 |
| `runtime/tests/terrain_recheck.rs` | 运行时窗口地形复查与命中测试：`terrain_recheck`、单调时钟同步与窗后阴影点击穿透。 | 181 |
| `runtime/worker.rs` | 后台线程：本地提醒表等锁写盘留在专用 `voocat-worker` 队列，耗时的开箱网络探活拆离到独立分离线程。 | 202 |
| `runtime/worker/jobs.rs` | 后台工作线程的本地提醒任务定义与同步落盘执行分发。 | 112 |
| `runtime/worker/probe.rs` | 后台开箱网络探测分离通道：将耗时的 LLM 探活与模型列表拉取独立于本地提醒写盘队列运行，避免阻塞退出收尾。 | 51 |
| `runtime/worker/reminders.rs` | 后台线程提醒落盘辅助：在跨进程文件锁内完成新增、确认、触发基线记录与按编号删除。 | 151 |
| `runtime/worker/tests.rs` | 后台工作线程队列、慢网探活隔离与提醒落盘清理的单元测试。 | 237 |
| `settings.rs` | 应用设置持久化与设置面板变更应用：`<数据根>/config/settings.toml`。 | 498 |
| `settings/appearance.rs` | 外观偏好辅助：气泡微边框皮肤（`bubble_skin`）与全局 UI 主题预设（`ui_theme`）的规范化校验。 | 84 |
| `settings/bedtime.rs` | 就寝时间配置校验与归一化辅助（ID-91）：复用 `off_work` 严格 `HH:MM` 规则，默认 `"23:30"`，空字符串关闭。 | 98 |
| `settings/instances.rs` | 设置面板多实例管理辅助：实例猫名读写、目录清理与异步停止/删除。 | 136 |
| `settings/media.rs` | 应用设置中的伴随白噪音模式、音量档位与小配饰选项解析及 serde 适配。 | 133 |
| `settings/mods.rs` | 设置面板 Mod 加载列表的读取、启用/禁用、重载校验、安全卸载与 `.zip` 导入辅助。 | 260 |
| `settings/mods/action.rs` | 设置面板 Mod 动作分发与运行时错误缓存清理实现。 | 124 |
| `settings/off_work.rs` | 下班 / 午休准点催收工作息守护纯逻辑判定器（ID-67）：严格校验 `HH:MM`，每日到点后 30 分钟窗口内仅触发一次温柔猫味提醒，严守静默门控。 | 159 |
| `settings/patch.rs` | 设置面板变更补丁应用：汇总设置、大模型配置、开机自启、数据目录指针与提醒增删结果。 | 226 |
| `settings/tests.rs` | 应用设置持久化、默认值回退、损坏隔离与 `apply_patch` 单元测试。 | 313 |
| `settings/tests/extras.rs` | 设置模块扩展单元测试：多模式提醒、阴影样式往返与按实例猫名读写。 | 166 |
| `settings/tests/mods.rs` | 设置面板 Mod 列表、安全卸载、`.zip` 导入冲突处理与 Token 用量映射单元测试。 | 212 |
| `settings/tests/mods/import_and_usage.rs` | 设置面板 Mod `.zip` 导入冲突覆盖与 Token 用量映射单元测试。 | 159 |
| `settings/tests/patch.rs` | `apply_patch` 全量字段持久化、数据目录切换与损坏配置隔离单元测试。 | 254 |
| `settings/tests/reminders.rs` | `apply_patch` 提醒启停、已完成项清理、星期字段持久化与视图展示测试。 | 150 |
| `settings/tests/theme.rs` | 全局 UI 主题预设持久化与补丁校验单元测试。 | 56 |
| `settings/token_usage.rs` | 设置面板 Token 用量统计映射：复用 `runtime::token_usage`，保持四项计数独立不混淆。 | 47 |
| `settings/view.rs` | 设置面板快照组装与提醒表变更落盘辅助。 | 216 |
| `updater.rs` | 自动更新模块：支持自定义更新链接（GitHub 仓库地址 / Releases API / 自定义 JSON 清单）、SHA-256 校验与 Windows 单文件热替换。 | 510 |
| `updater/install.rs` | 更新包下载、SHA-256 完整性校验、ZIP 解包与 Windows 单文件热替换重启逻辑。 | 474 |
| `updater/prefs.rs` | 自动更新偏好持久化（`<数据根>/config/update.conf`）：保存自定义更新链接与启动静默检查开关。 | 73 |
| `updater/sha256.rs` | 零外部依赖的 FIPS 180-4 SHA-256 摘要计算与 `.sha256` 校验文件解析。 | 114 |
| `updater/tests.rs` | 自动更新模块单元测试：URL 归一化、版本号比较、GitHub/自定义 JSON 解析、SHA-256 与 ZIP 解包校验。 | 350 |
| `updater/zip_extract.rs` | 轻量 ZIP 解包器：使用工作区 `flate2` 从发布压缩包中安全提取目标 `voocat.exe` 字节。 | 139 |
| `usage_log.rs` | 使用记录的落盘与读回：按天一个 JSONL 文件，每行一个焦点时段。只有传感器中枢往里写。 | 173 |
| `usage_log/tests.rs` | 使用记录落盘、跨午夜滚动、坏行容错、旧文件清理与文件名日期解析测试。 | 155 |
| `usage_summary.rs` | 每日使用回顾小结：按类目聚合焦点时段、产出克制自然的猫味规则小结，并提供脱敏后的 LLM 事实摘要。 | 227 |
| `usage_summary/chat_affect.rs` | 对话显著情绪波动的脱敏本地记录与每日/近 7 天回顾摘要（ID-86）。 | 297 |
| `usage_summary/format.rs` | 每日使用回顾小结的文案生成、终端格式化与脱敏 LLM 事实摘要拼装。 | 129 |
| `usage_summary/mood.rs` | 桌面情绪日记 / 每日心情贴纸卡（ID-77）：4 档轻量心情的本地脱敏持久化与 7 日心情微栏格式化。 | 311 |
| `usage_summary/tests.rs` | 每日使用回顾小结与隐私脱敏单元测试。 | 213 |
| `usage_summary/weekly.rs` | 陪伴周报 / 猫咪小日记脱敏汇总（ID-60）：基于近 7 天类目专注记录与真实互动里程碑生成温暖猫味周报，绝不输出任何原始窗口标题、应用名或路径。 | 437 |
| `weather_sync.rs` | `ID-84` 实时天气同步：WMO 天气码到 `WeatherKind` 纯映射、Open-Meteo JSON 轻量解析与 30 分钟冷却静默后台拉取器。 | 503 |

### whisker-core（375 个文件，78819 行）

> 路径前缀：`crates/whisker-core/src/`

| 文件 | 职责 | 行数 |
|---|---|---:|
| `lib.rs` | 引擎内核：事件/效果、几何、姿态、2D 骨骼、舞台道具、动画、行为、地形、注视、开箱、数值、情绪、心思、感知、软件分类、番茄钟、世界状态机与基础约定。 | 44 |
| `affect.rs` | 三元非对称瞬时情绪：维护 `joy` / `fear` / `anger` 三通道的冲抵互斥与指数衰减。 | 245 |
| `anim.rs` | 动画状态：呼吸、眨眼时间表、视线与朝向。走动、追逐这类动作在 behavior.rs，这里只管与行为无关的那一层。 | 207 |
| `anim/tests.rs` | 动画状态单元测试：眨眼开合、呼吸周期、转身迟滞、视线夹取与 DPI 互动范围。 | 105 |
| `apps.rs` | 软件分类：可执行文件名与窗口标题到类目的规则表。只认进程名和标题关键词，不做猜测。 | 270 |
| `apps/meeting.rs` | 会议进行中窗口判定：基于进程名与窗口标题的纯内存规则，不区分大小写、零外部依赖。 | 67 |
| `apps/table.rs` | 进程名到软件名与类目的规则表。只认路径最后一段，不分大小写。 | 122 |
| `behavior.rs` | 行为层：决定猫此刻在做什么、往哪走、摆什么姿势，是规则版的行为层。 | 268 |
| `behavior/affect_weights.rs` | 双层心情（长期心境 `MoodTone` + 三元瞬时情绪 `Affect`）对行为权重的独立乘子调制（`ID-31`）。 | 199 |
| `behavior/affect_weights_tests.rs` | `ID-31` 三元情绪 `Affect` 行为权重与微动作调制单元测试。 | 362 |
| `behavior/api.rs` | `BehaviorState` 对外状态查询、唤醒、外部请求、隐私静默与随机数辅助方法。 | 158 |
| `behavior/care.rs` | 照顾互动动作的多变体行为与微动作反馈解析（零外部依赖、完全确定性）。 | 231 |
| `behavior/care_tests.rs` | 照顾互动多变体解析与 `World` 端安全边界单元测试。 | 276 |
| `behavior/contagion.rs` | 同伴动作传染与近距离多猫社交互动状态机。 | 262 |
| `behavior/contagion_tests.rs` | 同伴传染性打哈欠与伸懒腰的确定性单元测试。 | 268 |
| `behavior/dizzy.rs` | 可复用晕眩反应状态机与近距光标绕头转圈检测（供 `ID-29` 与后续剧烈甩动反应共用）。 | 232 |
| `behavior/dizzy/curve.rs` | 晕眩包络与姿态曲线：管理淡入淡出强度、相位推进、姿态叠加及无状态预览采样。 | 84 |
| `behavior/dizzy/trackers.rs` | 晕眩触发检测器：近距光标绕头转圈累积与拖拽剧烈甩动能量追踪。 | 227 |
| `behavior/dizzy_tests.rs` | 晕眩状态机与近距光标绕头转圈检测单元测试。 | 266 |
| `behavior/dizzy_tests/hooks_and_shake_tests.rs` | 晕眩共享触发钩子、隐私捂眼清除、极端坐标防护与剧烈拖拽甩动触发测试。 | 193 |
| `behavior/drop.rs` | 下落（`Drop`）物理推进：重力积分、水平阻尼、连续单向防隧穿平台扫描与落地缓冲。 | 131 |
| `behavior/embarrass_tests.rs` | 扑空与高落差落地后的尴尬理毛（`Groom(FacePaw)`）短窗加权与过期测试。 | 188 |
| `behavior/embarrass_tests/pounce_cases.rs` | 扑击命中、扑空尴尬与全屏/密码框抑制歪头（`HeadTilt`）回归测试。 | 109 |
| `behavior/enter.rs` | 行为状态机的状态进入、微动作推进与待门控风味台词触发。 | 262 |
| `behavior/enter/micros_and_bubble.rs` | 微动作双槽推进、扑击负载准备、风味台词门控与气泡管理。 | 296 |
| `behavior/gaze.rs` | 行为层向注视状态机输出的视线覆盖、被挡抬头与动作视线提示。 | 108 |
| `behavior/geom.rs` | 行为层的平滑插值、步态周期、头部坐标、同伴距离与活动范围几何辅助函数。 | 243 |
| `behavior/jump.rs` | 跳跃状态查询、手动/自主跳跃抽样与单跳/多跳路线编排。 | 212 |
| `behavior/jump/plan.rs` | 自主跳跃候选抽样、落点微抖动与单跳/多跳路线编排。 | 212 |
| `behavior/jump/reject.rs` | 跳跃请求结构化拒绝原因枚举 `JumpRejectReason` 及其错误码与中文提示。 | 82 |
| `behavior/jump_arc.rs` | 跳跃防往返记录：4 槽 LRU 近期平台表。 | 67 |
| `behavior/jump_exec.rs` | 跳跃起跳校验与蓄力、飞行、落地三阶段状态推进。 | 222 |
| `behavior/jump_exec/launch.rs` | 跳跃起跳校验与中断下落辅助：目标容差计算、包络校验、顶点高度与 `Drop` 转入。 | 94 |
| `behavior/jump_pose.rs` | 跳跃四段真猫生物力学帧姿态合成：蓄力下蹲 -> 蹬地窜起 -> 过顶微收 -> 俯冲伸爪落地缓冲。 | 207 |
| `behavior/micro.rs` | 双槽位过程微动作运行时：精确竞争泊松采样、三段包络、通道互斥与槽位调度。 | 264 |
| `behavior/micro/sample.rs` | 双槽位过程微动作的竞争泊松采样、槽位推进与性格/情绪速率调制。 | 121 |
| `behavior/micro/types.rs` | 过程微动作核心类型、枚举标识、三段包络、只读规格与活跃槽位定义。 | 172 |
| `behavior/micro/types/id.rs` | 过程微动作标识 `MicroId` 的固定顺序表、下标映射、规格查找与协议标识解析。 | 114 |
| `behavior/micro_ledge_tests.rs` | 窗边低头观察/测距微动作（`MicroId::LedgeDangle`）与发呆歪头（`HeadTilt`）门控、边距换算与姿态有限性测试。 | 201 |
| `behavior/micro_ledge_tests/cheek_rub.rs` | ID-39 蹭颊（`CheekRub`）微动作规格、Quiet 门控、通道互斥、情绪调制与姿态边界回归测试。 | 257 |
| `behavior/micro_ledge_tests/chin_stretch.rs` | ID-39 抬头舒颈/伸下巴（`ChinStretch`）微动作规格、Quiet 门控、通道互斥、情绪调制与姿态边界回归测试。 | 267 |
| `behavior/micro_ledge_tests/chirp.rs` | ID-39 看鸟咔哒/颤颚低鸣（`ChirpChatter`）微动作规格、安静模式、情绪调制与姿态边界回归测试。 | 228 |
| `behavior/micro_ledge_tests/detail.rs` | 慢眨眼（`SlowBlink`）与轻甩单爪（`PawShake`）包络、安静模式与边界回归测试。 | 223 |
| `behavior/micro_ledge_tests/ear_swivel.rs` | ID-39 听声转耳/雷达耳（`EarSwivel`）微动作规格、Quiet 门控、通道互斥、情绪调制与姿态边界回归测试。 | 229 |
| `behavior/micro_ledge_tests/head_tilt.rs` | 窗缘探望姿态与发呆歪头微动作（`HeadTilt`）有限性及触发回归测试。 | 92 |
| `behavior/micro_ledge_tests/id39.rs` | ID-39 真实猫写生微动作（`BackRipple` 与 `LoafTuck`）规格、安静模式、情绪调制与姿态边界回归测试。 | 188 |
| `behavior/micro_ledge_tests/id39/loaf_tuck.rs` | ID-39 真实猫写生微动作 `LoafTuck` 规格、安静模式、情绪调制与姿态边界回归测试。 | 149 |
| `behavior/micro_ledge_tests/nose_twitch.rs` | ID-39 轻耸鼻尖/嗅空气微颤（`NoseTwitch`）微动作规格、Quiet 门控、通道互斥、情绪调制与姿态边界回归测试。 | 257 |
| `behavior/micro_ledge_tests/paw_tuck_shift.rs` | ID-39 换爪重垫/卧姿微调（`PawTuckShift`）微动作规格、Quiet 门控、通道互斥、情绪调制与姿态边界回归测试。 | 273 |
| `behavior/micro_ledge_tests/shoulder_roll.rs` | ID-39 轻舒肩胛/前胸微展（`ShoulderRoll`）微动作规格、Quiet 门控、通道互斥、情绪调制与姿态边界回归测试。 | 265 |
| `behavior/micro_ledge_tests/tail_tip_flick.rs` | ID-39 尾尖轻勾（`TailTipFlick`）微动作规格、Quiet 门控、通道互斥、情绪调制与姿态边界回归测试。 | 229 |
| `behavior/micro_ledge_tests/whisker.rs` | ID-39 探嗅张须（`WhiskerSplay`）微动作规格、安静模式、情绪调制与姿态边界回归测试。 | 217 |
| `behavior/micro_poses.rs` | 27 个内置过程微动作的姿态叠加入口与公共插值工具（所有旋转角单位均为度）。 | 105 |
| `behavior/micro_poses/detail.rs` | 基础轻细节组（`EarTwitch`/`LedgeDangle`/`HeadTilt`/`SlowBlink`/`PawShake`/`EarFlatten`）微动作的姿态叠加曲线。 | 164 |
| `behavior/micro_poses/expressive.rs` | 显著插曲组（`MicroGroup::Expressive`）微动作的姿态叠加与覆写曲线。 | 160 |
| `behavior/micro_poses/id39.rs` | ID-39 轻细节微动作（`TailWrap`/`NoseLick`/`BackRipple`/`LoafTuck`）的姿态叠加曲线。 | 164 |
| `behavior/micro_poses/id39_extra.rs` | ID-39 扩展轻细节微动作中段（`WhiskerSplay`/`ChirpChatter`/`CheekRub`）的姿态叠加曲线。 | 112 |
| `behavior/micro_poses/id39_more.rs` | ID-39 扩展轻细节微动作后段（`TailTipFlick`/`EarSwivel`/`PawTuckShift`/`ChinStretch`/`NoseTwitch`/`ShoulderRoll`）的姿态叠加曲线。 | 239 |
| `behavior/micro_specs.rs` | 27 个内置过程微动作的静态只读规格表（槽位分组、宿主掩码、通道与触发率）。 | 192 |
| `behavior/micro_specs/detail.rs` | ID-39 扩展的轻细节组（`MicroGroup::Detail`）微动作静态规格常量。 | 240 |
| `behavior/micro_specs/detail/rest.rs` | ID-39 扩展轻细节组（`MicroGroup::Detail`）其余五项微动作静态规格常量。 | 99 |
| `behavior/micro_specs/extra.rs` | 过程微动作扩展规格常量：睡梦踢腿、踩键盘、舔毛停顿、沿边悬垂与歪头观察。 | 115 |
| `behavior/micro_tests.rs` | 微动作运行时单元测试：帧率无关性（INV-A1）、通道互斥（INV-A5）、调制单调性（INV-A8）与数值健壮性（INV-A10）。 | 191 |
| `behavior/micro_tests/modulation.rs` | 微动作挣扎与调制单调性测试：验证 `ScruffStruggle`、`DreamKick` 互斥及 `INV-A8` 边界。 | 133 |
| `behavior/micro_tests/poses_and_walk.rs` | 微动作数值健壮性（INV-A10）、梦中踢腿 IK、镜像视线符号与亚像素行走回归测试。 | 194 |
| `behavior/micro_tests/poses_and_walk/drag_and_dt.rs` | 拎起清理待办、静默模式兴趣抑制与微动作单拍 `dt_ms` 钳制测试。 | 100 |
| `behavior/modulate.rs` | 性格（`Personality`）、动态活泼度与数值（`Needs`）对行为及微动作权重的温和调制函数。 | 221 |
| `behavior/modulate/circadian.rs` | 昼夜节律时段与腺苷睡眠压力曲线调制函数。 | 189 |
| `behavior/modulate/state.rs` | 行为状态机的昼夜节律访问器、清醒预算计算、离线腺苷补算及调制单测。 | 125 |
| `behavior/obstacle.rs` | 地面行走/追逐的窗口障碍避让、路由查询构造与免打扰模式切换处理。 | 221 |
| `behavior/obstacle/control.rs` | 地面行为的免打扰中断、调试菜单定向行走与窗缘跳离控制。 | 145 |
| `behavior/obstacle/query.rs` | 障碍避让的路由查询构造、多跳规划单槽缓存与地面追逐水平夹紧。 | 173 |
| `behavior/pass.rs` | 遇高窗穿行实验模式：定义穿行/遮挡样式枚举与地面窗后穿行几何规划辅助。 | 267 |
| `behavior/pass/runtime.rs` | 地面窗后穿行与遮挡停驻的运行时查询、启动、取消与截止时长延长。 | 178 |
| `behavior/pass/runtime/refresh.rs` | 窗后穿行与停驻遮挡的实时复核：窗口快照变化、模式切换及行进中动态并入/退出的状态维护。 | 172 |
| `behavior/peek.rs` | 窗后与屏幕边缘探头动作：定义探头几何规划、自主概率抽样与状态进入准备。 | 245 |
| `behavior/peek/roll.rs` | 探头动作的自主概率抽样：靠近障碍窗或屏幕左右边缘时决定是否触发探头。 | 76 |
| `behavior/peek/step.rs` | 探头动作的调试直触、三段式滑入/停留/退回推进与写生姿态合成。 | 176 |
| `behavior/peek/step/debug_trigger.rs` | 探头动作的调试面板直触入口：选取附近合法窗口边缘或屏幕左右边缘并排入行走/探头计划。 | 120 |
| `behavior/physical.rs` | 行为层的物理强制态（被拎起 `Held`、下落 `Drop`、跳跃 `Jump`）入口、支撑辅助与捂眼期间物理步进。 | 129 |
| `behavior/physical/drag_drop.rs` | 拎起 `Held` 与下落 `Drop` 物理入口：处理左键拎起、松手初速夹限、失撑跌落与平台吸附。 | 163 |
| `behavior/physical/pounce.rs` | 行为层 `Pounce` 扑跃的三阶段物理步进（蓄力扭屁股、腾空前扑、落地压扁缓冲）。 | 305 |
| `behavior/poses.rs` | 行为状态机除发呆（`Idle`）外各行为的帧姿态合成与预览采样入口。 | 242 |
| `behavior/poses/actions.rs` | 高频复合行为的帧姿态合成辅助（扑跃、伸懒腰、踩奶，理毛/哈欠/下跳视差见 `care`）。 | 209 |
| `behavior/poses/actions/care.rs` | 舔毛、打哈欠与高处下跳视差测距的帧姿态合成辅助。 | 130 |
| `behavior/poses/physical.rs` | 拖拽拎起（`Held`）与松手下落/着陆缓冲（`Drop`）物理姿态合成。 | 91 |
| `behavior/poses/preview.rs` | 无状态预览采样入口：复用内核主动作与微动作姿态公式供 `voocat render` 出图与条带采样。 | 42 |
| `behavior/poses/tests.rs` | 行为主动作姿态与第二变体、下跳视差、下落平衡及预览采样单元测试。 | 211 |
| `behavior/select.rs` | 行为层的同帧仲裁、待办请求消费、睡眠计划编排与加权自主调度。 | 249 |
| `behavior/select/ambient.rs` | 行为层的自主日常候选抽样、多样性调制、回窝睡眠计划编排与安静策略判定。 | 212 |
| `behavior/select/ambient/sleep_plan.rs` | 回窝睡眠计划编排：处理地面回窝、窗顶经跳路线回窝与免打扰原地打盹回退。 | 92 |
| `behavior/select/focus_quiet_tests.rs` | 非全屏阅读与影音焦点下低打扰权重调制及自主敲键盘抑制单元测试。 | 218 |
| `behavior/select/focus_quiet_tests/pool_debug.rs` | 被动焦点与全屏安静下 `ambient_pool_status` 权重折扣与原因标签回归测试。 | 95 |
| `behavior/select/preempt.rs` | 行为层运行中抢占检查：限定在 `{Idle, Walk(Wander), Watch}` 范围内处理睡眠、追鼠标、注视与同伴打招呼抢占。 | 131 |
| `behavior/spec.rs` | 行为与动作的静态规格表、优先级、打断策略、身体通道位掩码与视线覆盖定义。 | 251 |
| `behavior/spec/table.rs` | 18 个主行为的静态只读规格表与编译期下标一致性断言。 | 169 |
| `behavior/spec/table/tail.rs` | 后半段 9 个主行为（`Greet` 至 `Knead`）的静态只读规格常量。 | 165 |
| `behavior/spec_tests.rs` | 行为层 R9b 契约规格、计划队列、待办过期与全屏安静模式的单元测试。 | 147 |
| `behavior/state.rs` | 动作运行时状态：类型安全负载、定长动作计划、单槽待办请求与冷却账本。 | 223 |
| `behavior/state/action.rs` | 活动动作实例、定长环形动作计划与单槽待办请求。 | 242 |
| `behavior/state/cooldown.rs` | 零堆分配定长冷却账本、单拍步进结果与动作运行器。 | 174 |
| `behavior/stats.rs` | 仅测试编译的行为状态机与微动作确定性统计钩子（零运行期开销）。 | 120 |
| `behavior/stats_tests.rs` | 行为与微动作统计钩子的基础计数与长时确定性泊松分布回归测试。 | 232 |
| `behavior/stats_tests/focus_and_stability.rs` | 行为统计的长时防 ping-pong 抖动与安静聚焦/番茄钟零打扰回归测试。 | 220 |
| `behavior/stats_tests/micro.rs` | 微动作全集往返、规格门控、情绪调制与姿态边界回归测试。 | 176 |
| `behavior/stats_tests/micro/detail_poses.rs` | 轻细节组微动作（`EarFlatten`、`TailWrap`、`NoseLick`）规格、情绪调制与姿态边界回归测试。 | 245 |
| `behavior/step.rs` | 行为状态机的活跃动作单拍推进与同伴猫查找。 | 196 |
| `behavior/step/peer.rs` | 同伴社交互动单拍推进：处理 `Greet`、`ChasePeer`、`Nuzzle` 状态转移与同伴查找。 | 145 |
| `behavior/step/walk.rs` | 行为状态机中 `Walk` 动作的单拍避障、穿行与步进推进。 | 159 |
| `behavior/tests.rs` | 行为层：决定猫此刻在做什么、往哪走、摆什么姿势的单元测试。 | 255 |
| `behavior/tests/chase_and_peer.rs` | 行为层追逐、扑击、朝向锁定、冒泡与同伴互动相关单元测试。 | 258 |
| `behavior/tests/idle_lie.rs` | 待机姿演变单元测试：验证 `Stand → Sit → Lie` 阈值、安静模式切换与计时重置。 | 143 |
| `behavior/tests/peer_sleep.rs` | 伴睡不打扰单元测试：跳过睡着同伴与社交中途入睡退出。 | 166 |
| `behavior/tick.rs` | 行为状态机的主循环推进（`tick`）、身体形态、头部位置、姿态合成与理毛权重计算。 | 234 |
| `behavior/types.rs` | 行为层公共类型：主行为枚举、气泡文案与单拍上下文。 | 147 |
| `behavior/variant_tests.rs` | `ID-40` 第二步：9 个高频动作确定性双变体接入与 `started_at = MonoMs(0)` 零回归单元测试。 | 137 |
| `behavior/wander.rs` | 自主散步频率配置、等待时长抽样与目标落点计算。 | 90 |
| `behavior/weights.rs` | 自主日常动作候选池的权重接口、门控状态诊断与调试直触入口。子模块导航：状态诊断快照与静默原因 `status`。 | 237 |
| `behavior/weights/status.rs` | 自主日常动作候选池的门控状态诊断快照（`ambient_pool_status`）与静默原因文案辅助。 | 174 |
| `depart.rs` | 退出演出状态机（`Depart`）：点托盘/窗口退出时播放约 1.35s 的离场动画（支持小木门、猫窝、纸箱三种主题），并设 2.0s 硬超时兜底。 | 217 |
| `depart/poses.rs` | 退出离场演出的三套主题（小木门、猫窝、瓦楞纸箱）逐帧姿态采样。 | 151 |
| `depart/tests.rs` | 退出离场演出阶段步进、多主题抽样与硬超时单元测试。 | 121 |
| `depart/theme.rs` | 退出演出视觉主题枚举、字符串解析、对应舞台道具映射与时段权重随机选择。 | 70 |
| `effect.rs` | 内核输出效果。内核不碰 OS，想做什么都通过 Effect 交给平台层执行，headless 测试里只断言效果。 | 62 |
| `event.rs` | 内核输入事件。平台层、IO 线程、mod、大模型的一切输入都归一成 Event，内核只吃这一种。 | 558 |
| `gaze.rs` | 分段注视与输密码捂眼状态机：控制视线节奏、多目标权重、快速光标捕捉，以及密码框聚焦时的捂眼与偷瞄。 | 260 |
| `gaze/action.rs` | 动作配合眼神模式：近距光标迟滞与静止脱敏、动作默认视线与前向轻扫视。 | 193 |
| `gaze/action/tests.rs` | 动作配合眼神模式单元测试：远距忽略、近距迟滞脱敏、坐标覆写与模式解析。 | 85 |
| `gaze/cover.rs` | 输密码时的双爪捂眼、爪缝偷瞄与放爪状态机。 | 136 |
| `gaze/select.rs` | 分段注视的目标切换、方向向量求解、随机数辅助与插值工具函数。 | 119 |
| `gaze/tests.rs` | 分段注视与输密码捂眼状态机单元测试。 | 235 |
| `geom.rs` | 几何：整数像素的点与矩形。内核与平台层共用的纯数据，坐标都是屏幕物理像素。 | 127 |
| `logging.rs` | 日志：JSON 行，同时写 stderr 与日志文件。带 target 字段，AI 用一条命令就能按模块过滤。 | 152 |
| `mind.rs` | 心思：规则版的提醒与问候。看信号、时间与数值，决定要不要叫醒猫、想说哪一类话。 | 211 |
| `mind/helpers.rs` | 心思层的发言构造、冷静期与需求催促辅助函数及时间窗判断。 | 77 |
| `mind/reason.rs` | 心思的说话意图与原因定义：原因键名、插曲台词枚举与优先级档位。 | 194 |
| `mind/reminder.rs` | 手动定时提醒的调度模式定义（周期 / 每天定点 / 单次定点）。 | 137 |
| `mind/schedule.rs` | 心思的手动定时提醒状态同步、确认/稍后状态更新与每拍触发调度。 | 264 |
| `mind/tests.rs` | 心思的单元测试：每条规则什么时候想说话、说的是哪一类、什么时候不说。 | 246 |
| `mind/tests/reminders.rs` | 心思的手动与日程提醒单元测试：时间窗、饥饿、时钟回拨、存档与动作标签往返。 | 141 |
| `mind/tests/reminders/grace.rs` | 单次提醒陈年补弹宽限上限（ADR-013）与边界回归单元测试。 | 135 |
| `mind/tests/reminders/modes.rs` | 心思的每天/单次与星期过滤调度模式单元测试。 | 197 |
| `mind/tests/reminders/modes/snooze.rs` | 稍后提醒（snooze）延后触发、跨宽限补弹与确认清零单元测试。 | 96 |
| `onboard.rs` | 首次开箱五幕状态机：纯内核逻辑，无 OS 依赖，按单调时钟确定性推进。 | 221 |
| `onboard/enter.rs` | 首次开箱各幕进入与状态初始化（包裹、惊逃、安抚、铭牌、呼唤、落户）。 | 74 |
| `onboard/flee.rs` | 第二幕惊逃与追逐物理状态机：真猫蓄力 → 贴地加速狂奔与急刹滑停 + 限速抛物线躲避弹跳与落地缓冲（全腾空统一 `FALL_G` 重力积分）。 | 239 |
| `onboard/flee/motion.rs` | 第二幕惊逃的运动子阶段定义、抛物线重力积分与姿态只读采样视图。 | 194 |
| `onboard/flee/motion/step.rs` | 第二幕惊逃各运动子阶段（蓄力、奔跑、急刹、跳跃与落地缓冲）的逐帧积分推进。 | 193 |
| `onboard/flee_tests.rs` | 开箱第二幕「惊逃乱窜」真实猫物理不变量单元测试（速度上限、蓄力/奔跑/急刹/弹跳/落地阶段与零空中阴影）。 | 255 |
| `onboard/input.rs` | 首次开箱的外部输入分发：便签随机与编辑、铭牌刻字与确认、大模型探活呼叫结果、跳过与跳幕。 | 202 |
| `onboard/layout.rs` | 首次开箱的纸箱落点与逃跑角落定位。 | 53 |
| `onboard/nameplate.rs` | 开箱第三幕鱼形铭牌子状态：草稿文本、聚焦状态、刻字/退格动画进度与 530ms 光标闪动相位。 | 142 |
| `onboard/package.rs` | 第一幕快递包裹子状态：空降落地、等待点击定时轻晃（15 秒超时自掀盖）与 `FALL_G` 重力窜出。 | 231 |
| `onboard/package/dart.rs` | 第一幕包裹窜出物理子模块：起跳速度解算、低平弧线积分、边界钳制与落地缓冲。 | 89 |
| `onboard/package/visual.rs` | 第一幕快递包裹道具的逐帧渲染参数计算（下落、轻晃、弹盖与自掀盖）。 | 118 |
| `onboard/pose.rs` | 首次开箱各幕的猫体姿态合成。 | 230 |
| `onboard/pose/flee_pose.rs` | 开箱第二幕（惊慌逃跑）各运动子阶段的猫体姿态合成。 | 205 |
| `onboard/pose/visual.rs` | 首次开箱各幕道具视觉参数合成（包裹、名牌与呼叫动画）。 | 57 |
| `onboard/tests.rs` | 首次开箱五幕状态机的单元测试，覆盖流程流转、追逐安抚、暂停、重播与跳过。 | 231 |
| `onboard/tests/flow_extra.rs` | 首次开箱重播模式、超时跳过、留用确认与第四幕呼叫天线姿势测试。 | 136 |
| `onboard/tests/package_and_nameplate.rs` | 开箱包裹点击与超时自开、名牌光标闪烁与刻字擦除音效单元测试。 | 182 |
| `onboard/tests/package_and_nameplate/nameplate.rs` | 名牌刻字擦除动画音效、直入定位与工作区左右边缘钳制回归测试。 | 200 |
| `onboard/tests/package_and_nameplate/shipping_note.rs` | 开箱第一幕猫星寄出便签的手动编辑、随机换一张与越界夹紧单元测试。 | 190 |
| `onboard/tick.rs` | 开箱五幕状态机的单调时钟步进与位置线性插值。 | 204 |
| `onboard/types.rs` | 首次开箱五幕状态机的公开枚举、输入事件、视觉快照与步骤输出类型。 | 201 |
| `paths.rs` | 目录约定与数据根目录解析。按 `VOOCAT_HOME`、程序旁指针文件 `data-dir.txt`、程序旁 `data/` 与旧用户目录的顺序定位。 | 184 |
| `paths/pointer.rs` | 数据目录指针文件 `data-dir.txt` 解析、旧默认路径计算与目录可写性探测。 | 124 |
| `paths/tests.rs` | 目录解析优先级、指针文件校验与只读回退单元测试。 | 142 |
| `paths/util.rs` | 数据根目录解析流程、实例编号校验与日志路径格式化工具。 | 134 |
| `perceive.rs` | 感知状态机：把传感器事件攒成“现在是什么情况”。光标、输入活跃度、焦点时段、在场状态、电源。 | 185 |
| `perceive/state.rs` | 感知状态机运行时推演：焦点时段确认、在场状态迁移与工作刻度累计（生命周期与窗口快照见 `lifecycle`）。 | 182 |
| `perceive/state/lifecycle.rs` | 感知状态机生命周期硬边界（锁屏、断开、休眠/唤醒）、窗口快照匹配与静默判定。 | 102 |
| `perceive/tests.rs` | 感知状态机：把传感器事件攒成“现在是什么情况”的单元测试。 | 272 |
| `perceive/tests/meeting_quiet.rs` | 会议期间静默单元测试：验证会议窗口规则、分类表与 `Perception` 静默状态（端到端抑制见 `end_to_end`）。 | 136 |
| `perceive/tests/meeting_quiet/end_to_end.rs` | 会议窗口端到端静默抑制与全零动作权重槽位回归测试。 | 153 |
| `perceive/tests/spans_and_cursor.rs` | 感知状态机：焦点段切分、连续工作计时与光标速度采样的单元测试。 | 214 |
| `perceive/types.rs` | 感知层公共数据模型：在场状态、焦点时段、可见窗口、传感器信号与生命周期事件。 | 116 |
| `pomodoro.rs` | 番茄钟陪伴模式纯内核状态机：单调时钟驱动、零外部依赖、零 OS 调用。 | 210 |
| `pomodoro/tests.rs` | 番茄钟陪伴模式状态机单元测试：覆盖 25/5、50/10 循环、暂停恢复、跳过停止、边界钳制与时钟回退。 | 198 |
| `pomodoro/types.rs` | 番茄钟陪伴模式的预设方案、时长配置、阶段枚举、控制命令、迁移事件与只读快照类型。 | 145 |
| `pose.rs` | Pose：猫的全部可动参数。动画就是随时间改这些数，画法只读它们。 | 245 |
| `pose/sanitize.rs` | `Pose` 有限值净化、越界夹取与竖腿舔毛节律生成器。 | 194 |
| `pose/tests.rs` | `Pose` 参数净化、越界夹取与变体零偏移单元测试。 | 124 |
| `pose/variants.rs` | `ID-40` / `ID-39` 高频动作的第二姿态变体采样（纯姿态层，供预览与后续随机变体池复用）。 | 243 |
| `pose/variants/extra.rs` | `ID-40` 高频动作后段第二姿态变体（`WatchCrouch`/`GreetBlink`/`TypeSleepy`/`HeldLong`）采样。 | 133 |
| `rig.rs` | 2D 主动布娃娃骨骼系统（Active Ragdoll）与惯性融合混合器，含 2-Bone IK 四肢与弹簧过渡。 | 272 |
| `rig/blender.rs` | 2D 骨骼惯性融合混合器 `RigBlender` 与弹簧阻尼积分器。 | 256 |
| `rig/blender/springs.rs` | `RigBlender` 的关节速度状态、刚度参数与临界/欠阻尼弹簧积分器。 | 264 |
| `rig/blender/springs/face_and_math.rs` | `RigBlender` 的面部/朝向通道积分与基础临界/欠阻尼弹簧数学。 | 147 |
| `rig/blender/tests.rs` | `RigBlender` 的非有限值防御、炸毛阻尼曲线、拉伸体积守恒与悬空链式滞后单元测试。 | 138 |
| `rig/ik.rs` | 2D 骨骼的 2-Bone 解析逆运动学（IK）、四肢与尾巴构建及几何插值辅助函数。 | 62 |
| `rig/ik/legs.rs` | 四肢骨骼（站/坐/卧/垂悬）的 2-Bone IK 目标点与关节位置构建。 | 276 |
| `rig/ik/tail.rs` | 尾巴三次贝塞尔控制点（站/坐/卧/窜/垂悬）的几何构建。 | 109 |
| `rig/physique.rs` | 年龄成长外观与体型视觉缩放因子：由档案月龄 `age_months`、体脂量 `weight` 与肌肉量 `muscle` 派生克制的骨骼/渲染比例。 | 255 |
| `rig/tests.rs` | 2D 骨骼 IK 与 `RigBlender` 弹簧融合的单元测试。 | 240 |
| `rig/types.rs` | 2D 猫骨骼类型定义（`LegRig`、`RigPose`）与坐标/状态查询辅助方法。 | 142 |
| `sound.rs` | 声音系统内核契约与防吵闹门控：纯语义音效提示枚举 `SoundCue` 与零依赖确定性 `SoundGate`。 | 219 |
| `sound/tests.rs` | 声音门控静音策略、全局间隔与分音效冷却单元测试。 | 114 |
| `stage_prop.rs` | 统一互动舞台道具契约：定义道具种类、三层渲染锚点、生命周期阶段与借用/打断退场状态机。 | 277 |
| `stage_prop/sample.rs` | 互动扩展舞台道具（饭碗、水碗、毛线球、猫抓板与钻纸箱躲猫猫）的真实猫写生姿态与驱动参数采样。 | 295 |
| `stage_prop/state.rs` | 舞台道具生命周期推进状态机：管理借用入场、稳态驱动、打断退场与切换衔接。 | 162 |
| `stage_prop/tests.rs` | 舞台道具生命周期状态机与互动扩展道具写生姿态采样单元测试。 | 118 |
| `stats.rs` | 数值模型：饥饿、口渴、疲劳、肥胖、开心、健康、肌肉量七个变量，按小时速率积分，变量之间互相牵制。 | 290 |
| `stats/action.rs` | 宠物的互动动作枚举、菜单标签映射与单次/批量数值增量应用。 | 106 |
| `stats/attributes.rs` | 双层心情体系与公开属性快照：将慢变量长期心境 `MoodTone`、瞬时三元情绪 `Affect` 及体态分级 `BodyCondition` 汇聚为面向用户的只读视图。 | 391 |
| `stats/bio_tests.rs` | 生物基线专项单元测试：覆盖品种偏置、性别与代谢稳态、四维性格、基因分布、食物营养画像与档案清洗。 | 244 |
| `stats/bonding.rs` | 长期信任与依恋边界模型（Phase 2 Track 5）：维护慢速信任曲线、单日增量封顶、事件冷却与渐进式触碰边界。 | 599 |
| `stats/capability.rs` | L4 只读实时能力快照（CapabilityView）：汇聚生理、体脂三段曲线、气质与情绪调制为统一边界出口。 | 236 |
| `stats/circadian.rs` | 主人作息昼夜偏移模型（Phase 2 Track 5）：按日统计活跃小时循环均值并经慢速 EMA 温和微调昼夜有效小时，永不颠倒基础生物钟。 | 218 |
| `stats/food.rs` | 食物营养画像表（`FoodSpec`）与先天口味偏置（`TasteProfile`），统一采用真实千卡量纲并预留 Phase 3 营养成分槽位。 | 272 |
| `stats/habits.rs` | 习得玩耍偏好模型（Phase 2 Track 5）：维护 5 类日常玩法的有界 EMA 亲和度与均值回归，使同种子猫在长期互动中分化个体癖好。 | 209 |
| `stats/metabolic.rs` | 基础代谢（BMR）、能量结余缓冲池与非对称体成分转化求解器，含体脂三段非线性气质曲线。 | 552 |
| `stats/phase1_tests.rs` | 生物共振 Phase 1 专项单元测试：覆盖胃门控、犯腻衰减、能量死区、非对称代谢、24h 上限、社交迟滞与 L4 能力视图。 | 579 |
| `stats/phase2_tests.rs` | Phase 2 依恋信任、习得玩耍偏好与主人作息昼夜偏移纯模型单元测试。 | 485 |
| `stats/profile.rs` | 猫的先天底色、品种、年龄与动态活泼度计算（无寿命死亡）。 | 568 |
| `stats/rules.rs` | 数值演化速率表（清醒/睡眠规则）与腺苷（Process S）疲劳昼夜相位倍率定义。 | 165 |
| `stats/social.rs` | 社交电量迟滞状态机、性格对瞬时情绪的调制倍率与桌面微天气轻量联动因子。 | 259 |
| `stats/stomach.rs` | 胃容积、消化缓冲排空与零食犯腻防刷分门控状态机（L3 内存态，预留按食物 ID 滑窗槽位）。 | 372 |
| `stats/tests.rs` | 数值模型：七个变量按小时速率积分及互相牵制的单元测试。 | 204 |
| `stats/tests/adenosine.rs` | 腺苷疲劳积累饱和、体重/精力调制、指数睡眠清除与异常倍率钳制单元测试。 | 138 |
| `stats/tuning.rs` | 生物共振 Phase 1 调参常量表与纯内存运行时调参结构体（永不落盘，支持合法化清洗与预设档位）。 | 474 |
| `stats/types.rs` | 实例基因系数（`Genes`）与七维数值快照（`Needs`）定义。 | 154 |
| `terrain.rs` | 窗口地形与单向平台管线：坐标换算、自顶向下水平区间减法遮挡、稳定门控、下落吸附扫描与单跳/多跳跳跃规划。 | 239 |
| `terrain/arc.rs` | 跳跃抛物线求解：重标定重力精确 `f64` 抛物线与安全时间钳制。 | 112 |
| `terrain/build.rs` | 地形平台构建与窗口几何辅助：区间减法遮挡、稳定锚点判定与背景墙过滤。 | 208 |
| `terrain/obstacle.rs` | 地面窗口障碍检测、免打扰空白活动带计算与窗外起跳/跳下边缘候选重映射。 | 263 |
| `terrain/obstacle/jump_remap.rs` | 跳跃落点避障、跳下安全区间裁剪与单跳候选重映射。 | 247 |
| `terrain/path.rs` | 多跳平台路由：基于固定容量 Dijkstra 在当前地形图上规划最多 `MAX_JUMP_HOPS` 跳的连续跳跃路径。 | 274 |
| `terrain/query.rs` | 地形查询：稳定门控判定、下落起落瞬时吸附、连续单向防隧穿扫描与跳跃包络可达候选规划。 | 355 |
| `terrain/tests.rs` | 地形管线单元测试：无悬空无裁顶（INV-T1）、遮挡减法（INV-T3）、稳定门控（INV-T9）、有界上限（INV-T10）、跳跃规划与快通道同步。 | 200 |
| `terrain/tests/jumps_and_sync.rs` | 跳跃可达性分类、快通道同步与落地扫掠边界单元测试。 | 244 |
| `terrain/tests/jumps_and_sync/backdrop.rs` | 区域覆盖容差极值与全屏/最大化背景墙截断地形和遮挡窗口单元测试。 | 63 |
| `terrain/tests/stability_and_caps.rs` | 稳定门控（INV-T9）与平台/分段上限（INV-T10）回归测试。 | 113 |
| `terrain/tracked.rs` | 窗口地形快通道跟踪更新：复用最近一次慢通道遮挡栈对单个已跟踪窗口进行重裁与原位平台更新。 | 109 |
| `terrain/types.rs` | 地形与跳跃管线的基础常量、坐标换算函数与核心数据结构。 | 194 |
| `time.rs` | 时间约定：内核只认两种毫秒数，进程内单调时钟和墙钟。间隔与超时用前者，落盘和时间语义用后者。 | 213 |
| `usage.rs` | 使用记录的汇总：把一天的焦点时段按类目与软件加总，给 status、提醒与认知识别用。 | 107 |
| `world.rs` | World：内核状态机。收 Event 出 Effect，单线程，不碰 OS。 | 480 |
| `world/ambient_mood.rs` | 氛围情绪粒子状态推导（只读）：将桌宠的睡眠、愉悦、踩奶、投喂余韵与昼夜静默陪伴映射为 4 种氛围粒子状态，并严格遵守全屏/隐私/勿扰/互动互斥门控。 | 124 |
| `world/bio_engine.rs` | 生物共振 Phase 1 全链路引擎接线：胃容积与犯腻门控、BMR 与非对称代谢求解、社交电量迟滞与 L4 能力视图。 | 522 |
| `world/bio_lifecycle.rs` | 四档连续平滑离线追赶、在线自主生活兜底与无头生物仿真单步入口。 | 412 |
| `world/bio_phase2.rs` | 生物共振 Phase 2 全链路引擎接线：长期信任状态、习得玩耍偏好、昼夜作息偏移、边界尊重与日常陪伴追踪。 | 250 |
| `world/breathing.rs` | 「桌面专注呼吸引导」纯内核 4-4-4-4 方块呼吸状态机（ID-76）：吸气-屏息-呼气-屏息节拍推进、猫咪呼吸微动姿态联动、6 类静默门控与玩耍模式互斥。 | 363 |
| `world/care_nudge.rs` | 领养纪念日 / 固定节假日彩蛋与久坐 / 熬夜通宵分级主动关怀引擎（纯 `whisker-core` 零外部依赖）。 | 551 |
| `world/celebration_cue.rs` | 纪念日与里程碑轻庆祝彩屑信号纯内核状态机（Batch 79 · ID-88）：提供零依赖的自动衰减包络、播放中防连发与严守静默/隐私/退出门控的只读快照。 | 137 |
| `world/ctor.rs` | `World` 实例构造、互动反馈与顶层事件入口分发（`new` / `react` / `handle`）。 | 143 |
| `world/debug.rs` | 内核调试覆写状态、开发期固定开关默认值与参数快照查询。 | 257 |
| `world/debug/apply.rs` | 内核调试的地形高度差诊断摘要、临时补丁应用、冷却清空与动画动作直触。 | 210 |
| `world/emergence.rs` | 「性格 × 心情」智能涌现导演（R108）：在日常平稳空闲期以 18–30 分钟长冷却克制地概率涌现毛线球、纸箱、晒太阳、入窝或猫抓板。 | 298 |
| `world/engagement.rs` | 「心情 × 性格」概率互动大脑、自然鼠标逗猫感知与统一原地演出位移锁（ID-85）。 | 440 |
| `world/events.rs` | `World::handle` 除节拍与光标外其余输入事件的分发处理。 | 414 |
| `world/events/drag_and_layout.rs` | 拖拽起止增量与显示器布局变更事件处理。 | 109 |
| `world/events/handlers.rs` | `World::handle` 的观察节拍、菜单与开箱启动事件处理器。 | 258 |
| `world/events/poke.rs` | `World::handle` 的轻戳摸头与连续狂点烦躁事件处理器。 | 131 |
| `world/expression.rs` | 运行时表情混合器：将三元瞬时情绪 `Affect`、当前主行为、微动作、疲劳与饥渴状态 | 218 |
| `world/helpers.rs` | `World` 的开箱步骤应用、声音门控、退出编排、朝向/注视/穿透同步与工作区夹紧辅助函数。 | 173 |
| `world/helpers/geometry.rs` | 窗口所在屏幕区域选择、矩形重叠面积、气泡文案裁剪与相关辅助单元测试。 | 126 |
| `world/helpers/onboard_and_quit.rs` | 开箱步骤应用、声音门控、焦点时段导出与退出关门演出编排。 | 145 |
| `world/helpers/step.rs` | `World` 的动作单调步进、即时落盘与落地特效、风味台词门控及照顾变体触发辅助函数。 | 257 |
| `world/idle_theater.rs` | 趣味闲置微剧场纯内核触发状态机（ID-87）：在安静睡眠态周期性吹出鼻尖泡泡，在清醒闲置久歇时低频偶发盘旋小飞虫，并严格服从全部静默与隐私门控。 | 249 |
| `world/laser.rs` | 激光红点逗猫状态机、体力收尾、安全退出门控与只读视觉快照。 | 408 |
| `world/laser/types.rs` | 激光红点逗猫状态机常量、阶段枚举、只读视觉快照与内部状态结构。 | 182 |
| `world/milestone_easter_egg.rs` | 「专注里程碑解锁猫咪专属小口头禅与彩蛋动作」纯内核引擎（ID-78）：监听专注、补水、便签、步数与小花盆五档高光首次达标跃迁，会话内每档仅自动庆祝一次，并严守隐私与静默门控。 | 183 |
| `world/milestones.rs` | 纯内核运行期互动里程碑计数与只读快照（ID-55 / ID-71）：汇总激光、纸箱、投喂、毛线球、呼噜、晒太阳、抓板、番茄钟、喝水打卡与今日便签全清累计次数，并处理便签全清庆贺联动。 | 139 |
| `world/mood_spark_cue.rs` | 四情绪伴随微光信号纯内核状态机（Batch 81 · ID-89）：提供零依赖的四情绪独立触发、自动衰减包络、防重复覆盖及严守静默/隐私/退出门控的只读快照。 | 164 |
| `world/morning_cue.rs` | 晨间问候小太阳与晨露叶尖微光信号纯内核状态机（Batch 87 · ID-81）：提供零依赖的 `MorningSun` / `DewDrop` 独立触发、自动衰减包络、防重复覆盖及严守静默/隐私/退出门控的只读快照。 | 148 |
| `world/nest.rs` | 「桌面猫窝小基地」纯内核锚点状态机（ID-57）：支持桌面摆放与收回、困倦/深夜/番茄钟专注期优先归巢蜷睡、温和回血与跨玩法严格互斥。 | 296 |
| `world/pawprints.rs` | 「踩踩肉垫印」纯内核触发状态机（ID-59）：支持手动与低频高兴/开箱后触发，2.4s 平滑进度推进与全量隐私安全静默门控。 | 152 |
| `world/pedometer.rs` | 「每日猫步计步器与窗顶跳跃里程碑」纯内核状态机（ID-64）：按自主漫步/追逐真实水平位移累计今日步数与里程、记录跳上窗顶次数，跨本地自然日自动翻篇清零且对时间倒退与极端坐标安全。 | 123 |
| `world/peek_box.rs` | 「钻纸箱躲猫猫」三段互动状态机（躲藏探头 `Hide`、鼠标靠近探爪 `Swat`、点击或超时惊喜蹦出 `Pop`）、自主低频触发与安全退出门控。 | 412 |
| `world/peer_skit.rs` | 多猫同屏轻量小剧场纯内核引擎（ID-61）：支持同步慢眨眼示好、轮流拨毛线球与互相蹭颊贴贴，带 260px 近距阈值、45s 防刷屏冷却、单猫玩法互斥与全量隐私门控。 | 254 |
| `world/petting.rs` | 「摸头呼噜」连抚节奏反馈与敏感区差异反应状态机（ID-52）：区分头/下巴/背舒适区渐进式呼噜与尾巴/肚皮敏感区真猫小脾气反应。 | 493 |
| `world/plant.rs` | 「桌面小花盆 / 每日浇水小绿芽」纯内核微养成状态机（ID-79）：五档成长阶梯、浇水欢快脉动、随风微摇相位、静默门控与道具锚点安全复位。 | 294 |
| `world/pomodoro.rs` | 番茄钟陪伴模式在 `World` 中的接入：状态查询、命令分发、阶段切换反馈与休息伸懒腰气泡。 | 108 |
| `world/pose.rs` | `World` 的帧率节拍调度与原始目标姿态计算。 | 176 |
| `world/pose/accessors.rs` | `World` 的骨骼输出、遮挡查询、微动作触发与只读状态访问器。 | 195 |
| `world/query.rs` | `World` 的公开只读查询、存档快照与恢复以及数值情绪访问接口（发言与提醒见 `speech`）。 | 293 |
| `world/query/speech.rs` | `World` 的气泡发言、提醒确认/延后同步与活跃气泡只读查询接口。 | 92 |
| `world/quick_timer.rs` | 「快捷小闹钟 / 喝水歇眼」纯内核极简倒计时状态机（ID-65）：支持 1..=180 分钟快捷定时、文案裁剪与默认兜底、到期温和提醒及 5 类静默门控。 | 150 |
| `world/rest_cue.rs` | 久坐喝水/伸懒腰休息提醒微特效信号纯内核状态机（Batch 85 · ID-87）：提供零依赖的 `WaterCup` / `StretchArc` 独立触发、自动衰减包络、防重复覆盖及严守静默/隐私/退出门控的只读快照。 | 148 |
| `world/ritual_cue.rs` | 照顾仪式感与无弹窗馋嘴轻量信号纯内核状态机（ID-88）：支持抖水甩毛、擦身短动作及温和饥饿阈值下的低频望饭提示，并严守静默与隐私红线。 | 278 |
| `world/sunbath_scratch.rs` | 「窗台晒太阳打盹」与「猫抓板解压」环境互动状态机（ID-54）：午后暖阳小憩、高频打字掏出猫抓板解压，带全屏/隐私/免打扰与道具互斥门控。 | 458 |
| `world/support.rs` | `World` 的窗顶支撑跟踪、失撑宽限隔离与恢复校准。 | 198 |
| `world/support/follow.rs` | 支撑窗瞬移护栏、局部遮挡裁空判定与随窗跟随平移逻辑。 | 119 |
| `world/support/loss_and_sway.rs` | `World` 的随窗平移稳身惯性、失撑宽限状态机与恢复后支撑校准。 | 175 |
| `world/terrain.rs` | `World` 的窗口地形开关、跳跃/行走命令、慢通道重建与布局复位。 | 261 |
| `world/terrain/sync.rs` | `World` 的慢通道地形重建、跨屏同步、布局复位与落地收敛辅助。 | 117 |
| `world/tests.rs` | World：内核状态机的单元测试入口。 | 111 |
| `world/tests/action.rs` | World 层动作系统不变量测试（单一步进、单调时钟与拖拽隐私）。 | 235 |
| `world/tests/action/lifecycle_and_privacy.rs` | World 层动作系统不变量测试（拖拽、开箱、节拍保真、隐私捂眼与退出拦截）。 | 257 |
| `world/tests/action_flavor.rs` | World 层动作风味台词（`Flavor`）门控、冷却与同拍仲裁测试。 | 179 |
| `world/tests/action_flavor/landing_and_perform.rs` | World 层动作风味台词（`Flavor`）的高落差落地提示与 `Perform` 同拍衔接测试。 | 116 |
| `world/tests/action_flavor/observe_suppress.rs` | 同拍心思台词压制 `Flavor` 且不消耗冷却的回归测试。 | 116 |
| `world/tests/audit_pedometer_timer.rs` | Batch 62 跨特性审计补充：计步器（自主计步、拖拽不计步、极端坐标无溢出）与快捷倒计时（启停、到期、5 类静默门控）。 | 177 |
| `world/tests/batch78_gates.rs` | Batch 78 跨特性联合回归：验证 `wind_down`、`idle_theater` 与 `ritual_cue` 在交错切换、全局静默门控与长时极端节拍推进下零冲突、零泄漏、零状态卡死。 | 285 |
| `world/tests/batch79_celebration.rs` | Batch 79 纪念日轻庆祝信号内核单测：验证 `CelebrationCueState` 生命周期包络、极端 `dt` 数值有限性、防连发及全部静默/隐私/退出门控无残留回收。 | 175 |
| `world/tests/batch80_integration.rs` | Batch 80 四大陪伴信号子系统联合回归：覆盖 `wind_down`、`idle_theater`、`ritual_cue` 与 `celebration_cue` 并行激活、全门控一键清扫、极端节拍稳定性及冷却幂等性。 | 309 |
| `world/tests/batch81_mood_spark.rs` | Batch 81 四情绪伴随微光信号内核单测：验证 `MoodSparkCueState` 四情绪独立触发、淡入/稳态/淡出包络、极端 `dt` 有限性、防重复覆盖及全门控无残留回收。 | 177 |
| `world/tests/batch82_five_cues.rs` | Batch 82 五大陪伴信号子系统联合回归：覆盖 `wind_down`、`idle_theater`、`ritual_cue`、`celebration_cue` 与 `mood_spark_cue` 并行激活、全门控清扫、极端节拍稳定性与重复触发幂等性。 | 320 |
| `world/tests/batch83_wind_down_visual.rs` | Batch 83 午间小憩与晚安仪式视觉快照派生接口单测：验证 `Idle`/`Counting` 抑制、`Nap`/`Goodnight` `Resting` 参数与全门控即时归 `None`。 | 133 |
| `world/tests/batch84_visual_gates.rs` | Batch 84 `wind_down_visual` 与五大陪伴信号全量联合回归：验证 `Nap`→取消→`Goodnight` 模式切换一致性、全门控同步清扫与极端节拍呼吸有界性。 | 231 |
| `world/tests/batch85_rest_cue.rs` | Batch 85 久坐休息提醒微特效信号内核单测：验证 `RestCueState` 独立触发、淡入/稳态/淡出包络、极端 `dt` 有限性、防重复覆盖及全门控无残留回收。 | 177 |
| `world/tests/batch86_all_cues.rs` | Batch 86 七路陪伴信号联合回归：覆盖 `wind_down`、`wind_down_visual`、`idle_theater`、`ritual_cue`、`celebration_cue`、`mood_spark_cue` 与 `rest_cue` 并行激活、按序收尾、全门控清扫与极端节拍稳定性。 | 327 |
| `world/tests/batch87_morning_cue.rs` | Batch 87 晨间问候微光信号内核单测：验证 `MorningCueState` 独立触发、淡入/稳态/淡出包络、极端 `dt` 有限性、防重复覆盖及全门控无残留回收。 | 177 |
| `world/tests/batch88_eight_cues.rs` | Batch 88 八路陪伴信号全量联合回归：覆盖 `wind_down`、`wind_down_visual`、`idle_theater`、`ritual_cue`、`celebration_cue`、`mood_spark_cue`、`rest_cue` 与 `morning_cue` 并行激活、按序收尾、全门控清扫与极端节拍稳定性。 | 369 |
| `world/tests/batch90_attributes_and_physique.rs` | Batch 90 联合回归：验证 `World::physique`、`World::cat_attributes_snapshot` 与双层心情及 `affect_weights` 行为权重的协同一致性。 | 243 |
| `world/tests/batch91_rig_physique_and_affect.rs` | Batch 91 联合回归：验证 `World::rig_pose` 实机接通肌肉量外形 `Physique` 与三元情绪 `Affect` 实时耳眼/瞳孔/炸毛调制及平静态零偏移。 | 146 |
| `world/tests/breathing.rs` | 「桌面专注呼吸引导」4-4-4-4 方块呼吸状态机、姿态微动联动、6 类静默门控与玩耍模式互斥单元测试（ID-76）。 | 358 |
| `world/tests/circadian.rs` | ID-03 昼夜节律与作息偏好回归测试。 | 250 |
| `world/tests/circadian/adenosine.rs` | 腺苷睡眠压力累积、离线追赶切片、哈欠/预算调制与退出主题选择的回归测试。 | 230 |
| `world/tests/cross_feature_audit.rs` | ID-62 跨特性互斥矩阵、隐私/安全门控一致性、里程碑单调性与确定性复合 Fuzz 回归测试。 | 596 |
| `world/tests/debug_edit.rs` | 内核调试覆写、跳跃包络/权重接口、门控诊断、最高窗失败原因与动作直触的单元测试。 | 271 |
| `world/tests/debug_edit/actions.rs` | 调试权重覆写、直触行为、鼠标释放/捂眼同步与边缘走动/探头打断测试。 | 247 |
| `world/tests/emergence.rs` | 「性格 × 心情」智能涌现导演单元测试（R108）：长冷却防刷屏、性格/心情/时段/敲键偏好差异、全静默门控与原地演出锁协调。 | 291 |
| `world/tests/engagement.rs` | 「心情 × 性格」概率互动大脑、自然鼠标逗猫响应分布、静默门控与窗口内有界毛线球物理单元测试（ID-85）。 | 315 |
| `world/tests/expression.rs` | 运行时连续眉眼通道（`Affect` 与行为状态机联动）的单元测试。 | 185 |
| `world/tests/expression/ear_droop.rs` | 饥饿/口渴垂耳单调递增、极值夹取与非有限值/抑制态保护单元测试。 | 111 |
| `world/tests/fuzz.rs` | 确定性种子化状态机不变量 Fuzz 测试：随机交错窗口、布局、DPI、隐私、菜单、倒退时钟与拖拽事件。 | 245 |
| `world/tests/fuzz/checks.rs` | 种子化 Fuzz 测试的随机源、窗口生成与姿态/落地不变量断言辅助。 | 129 |
| `world/tests/gaze.rs` | World 里的分段注视与输密码捂眼测试：节奏、外部目标接口、转身解耦、捂眼停手偷瞄与不叫醒睡猫。 | 189 |
| `world/tests/jump_route.rs` | 跳下边缘避窗、体格跳跃包络与连续多跳路由回归测试。 | 255 |
| `world/tests/jump_route/routing_and_jitter.rs` | 跳跃路由的垫脚窗绕障、拖拽微抖阻尼、空路线拒收与方向选窗回归测试。 | 174 |
| `world/tests/laser.rs` | 激光红点逗猫状态机、真实水平位移扑击、边界钳制、命中/扑空、体力收尾与安全退出门控单元测试。 | 381 |
| `world/tests/milestone_easter_egg.rs` | 「专注里程碑解锁猫咪专属小口头禅与彩蛋动作」五档自动跃迁、防重复刷屏、手动预览与五类静默门控单元测试（ID-78）。 | 286 |
| `world/tests/mind.rs` | World 里与心思有关的测试：午饭时段的回来、久坐提醒、睡觉时被叫醒、说话的截断。 | 265 |
| `world/tests/mind/greeting_action.rs` | 离开/回来/早安问候伴随短动作与抑制门控单元测试。 | 197 |
| `world/tests/mind/signals_and_menu.rs` | World 心思的信号防重、菜单边界、快照往返与离线追赶单元测试。 | 182 |
| `world/tests/night_owl.rs` | 熬夜、通宵守护与深夜静默关怀引擎的确定性单元测试（从 `treat_and_care.rs` 拆分）。 | 220 |
| `world/tests/pawprints_and_nest.rs` | ID-59 踩踩肉垫印与 ID-57 桌面猫窝小基地状态机的确定性单元测试。 | 221 |
| `world/tests/pedometer_and_timer.rs` | ID-64 每日猫步计步器与窗顶跳跃里程碑、ID-65 快捷喝水歇眼倒计时确定性单元测试。 | 264 |
| `world/tests/peek_box.rs` | 「钻纸箱躲猫猫」三段演出循环、鼠标探爪冷却、点击/超时蹦出、自主触发、6 类安全门控、逗猫互斥与 `RigPose` 道具编码单测。 | 329 |
| `world/tests/peer_skit.rs` | 多猫同屏互动小剧场（ID-61）单元测试：距离门槛、三类小剧场、45 秒防刷屏冷却、自动触发、单猫玩法互斥与 6 大隐私安全门控。 | 242 |
| `world/tests/perception.rs` | World 里与感知有关的测试：在场切换、离开回来、焦点时段、工作累计。 | 134 |
| `world/tests/petting_and_weather.rs` | ID-52「摸头呼噜」连抚节奏反馈与敏感区反应 + ID-51 桌面微天气状态机的确定性单元测试。 | 314 |
| `world/tests/plant.rs` | 「桌面小花盆 / 每日浇水小绿芽」五档成长阶梯、饱和计数、锚点复位与隐私静默门控单元测试（ID-79）。 | 231 |
| `world/tests/pomodoro.rs` | 番茄钟陪伴模式在 `World` 中的低打扰静默、休息伸懒腰气泡、隐私/开箱保护与控制闭环单测。 | 216 |
| `world/tests/ragdoll.rs` | `World` 骨骼惯性融合、动作中断平滑过渡与朝向约束的单元测试。 | 201 |
| `world/tests/ragdoll/drag_physics.rs` | 匀速拖拽惯性滞后、急停过冲回稳与半空松手主动平衡切换回归测试。 | 109 |
| `world/tests/ragdoll/pounce.rs` | 扑跃物理位移、边界阻挡夹取与跳跃飞行态零地面影子回归测试。 | 194 |
| `world/tests/ragdoll/pounce/bounds.rs` | 扑跃工作区边界、窗顶安全带与地面阻挡窗口夹取回归测试。 | 120 |
| `world/tests/ragdoll/pounce/guards.rs` | 扑跃目标朝向、边缘零速阻挡、极端输入与超时收尾边界守卫回归测试。 | 243 |
| `world/tests/screen_edge_peek.rs` | 桌面/屏幕边缘探头（ID-37）的几何朝向、画布滑入裁切、自主抵边触发、调试回退与打断回归测试。 | 163 |
| `world/tests/screen_edge_peek/symmetry.rs` | 屏幕边缘探头跨缩放、跨原点与左右对称性回归测试。 | 141 |
| `world/tests/sound.rs` | `World` 语义声音事件发出、静默门控（全屏/免打扰/密码框）与冷却节流单元测试。 | 251 |
| `world/tests/speech_and_props.rs` | `World` 头部基准联动、气泡截断、舞台道具生命周期与踩奶行为单元测试。 | 143 |
| `world/tests/sunbath_and_milestones.rs` | ID-54 窗台晒太阳打盹与猫抓板解压 + ID-55 纯内核里程碑计数的确定性单元测试。 | 273 |
| `world/tests/terrain_jump.rs` | 窗口地形、双速随窗跟踪、跳跃抛物线与下落吸附的不变量测试（INV-T2、INV-T4..INV-T10 内核侧）。 | 191 |
| `world/tests/terrain_jump/follow_and_guard.rs` | 窗口句柄复用防护、瞬移拦截、遮挡原因隔离与随窗平移/缩窄回归测试。 | 131 |
| `world/tests/terrain_jump/lifecycle.rs` | 窗口地形跳跃与生命周期回归测试：目标丢失、窗顶入睡、稳定门控、跨屏掉落与追光标边界。 | 221 |
| `world/tests/terrain_jump_edge.rs` | 窗口地形与跳跃边界回归测试：瞬移护栏、遮挡保留、宽限期隔离、布局复位、斜向扫描与自主门控。 | 273 |
| `world/tests/terrain_jump_edge/gates_and_restore.rs` | 快通道恢复、单调时钟护栏、主动下跳与斜向扫掠回归测试。 | 185 |
| `world/tests/terrain_jump_edge/gates_and_restore/jump_and_restore.rs` | 自主跳跃门控、低窗犯困下跳与存档地面线对齐回归测试。 | 125 |
| `world/tests/terrain_review.rs` | Part 6 全体审查回归测试：宽限期行走冻结、下落缓冲复位、初始/开箱支撑校准与边界助跑。 | 219 |
| `world/tests/terrain_review/miss_and_privacy.rs` | 同拍快慢双通道丢失去重与密码框聚焦期间菜单静音捂眼回归测试。 | 73 |
| `world/tests/terrain_review/sway.rs` | 随窗平移稳身脉冲回归测试：朝向反向倾身、DPI 归一化衰减与睡姿/捂眼/失撑清零。 | 250 |
| `world/tests/treat_and_care.rs` | 零食投喂状态机、氛围情绪粒子推导与领养纪念日/节假日/久坐深夜关怀引擎的确定性单元测试。 | 442 |
| `world/tests/water_bowl_and_todo.rs` | `ID-68` 桌面小水碗 / 一起喝水打卡与 `ID-71` 今日便签全清庆贺及里程碑计数单元测试。 | 286 |
| `world/tests/window_core.rs` | `World` 窗口多屏夹取、点击穿透、拖拽、帧间隔、朝向与菜单退出核心单元测试。 | 174 |
| `world/tests/window_core/timing_and_facing.rs` | `World` 帧间隔、唤醒上限、朝向随光标/行走保持与菜单退出单元测试。 | 209 |
| `world/tests/window_obstacle.rs` | 免打扰模式、地面窗口避障起跳、跳跃落点注视与窗顶轻落特效的集成测试。 | 223 |
| `world/tests/window_obstacle/floor_walk.rs` | 地面行走遇窗避障起跳、不可跳高窗边缘停驻抬头、追鼠标避障与回窝原地入睡测试。 | 124 |
| `world/tests/window_obstacle/peek_edge.rs` | 回窝遇窗入睡、窗顶边缘定向跳离与窗后探头遮挡集成测试。 | 261 |
| `world/tests/window_pass.rs` | 窗顶地形关闭放行与遇高窗穿行实验模式（阻挡、窗前过、窗后隐藏、窗后阴影）的集成测试。 | 229 |
| `world/tests/window_pass/cancel_and_edge.rs` | 窗后穿行贴边拒绝及模式重置、勿扰、拖拽、关闭地形取消回归测试。 | 81 |
| `world/tests/window_pass/edge_cases.rs` | 窗后穿行的边界场景：右缘左移、相邻连穿、途中折返、贴边拒绝与阻挡原因提示。 | 175 |
| `world/tests/window_pass_dead_end.rs` | 窗后穿行无出口死胡同集群、默认值、退出露出与副窗跟踪的集成测试。 | 204 |
| `world/tests/window_pass_dead_end/backdrop.rs` | 全屏与最大化背景墙遮挡、探头取消、跨屏独立与回弹跳过的集成测试。 | 259 |
| `world/tests/yarn_and_social.rs` | 可拨动桌面毛线球物理状态机（ID-49）与多猫近距离社交互动（Sniff/PlayChase/CuddleNap）的确定性单元测试。 | 362 |
| `world/tick.rs` | `World` 的单拍推进：更新开箱、捂眼、行为、朝向、注视、落地特效与骨骼惯性混合。 | 314 |
| `world/treat.rs` | 小鱼干 / 猫条交互投喂状态机：驱动 3.8s~4.2s 满足咀嚼/舔舐演出、饱腹与情绪提升、`SoundCue::Munch` 节拍音效与安全退场门控。 | 309 |
| `world/water_bowl.rs` | 「桌面小水碗 / 一起喝水打卡」纯内核状态机（ID-68）：走到碗边轻舔补水、抬头夸赞主人补水、6 类静默门控与互斥保护、跨日归零及只读快照导出。 | 395 |
| `world/weather.rs` | 桌面微天气氛围窗景状态机与猫咪天气反应（ID-51）：纯本地手工切换，零联网，全屏/隐私/免打扰/开箱/离场静默门控。 | 171 |
| `world/wind_down.rs` | 「午间小憩 / 晚安仪式」定时收尾陪伴模式纯内核状态机（ID-81）：支持 3 分钟温柔倒数、归巢蜷睡结束、随时取消与静默红线保护。 | 359 |
| `world/wind_down_visual.rs` | 午间小憩与晚安仪式视觉快照派生接口（Batch 83 · ID-81）：基于既有 `wind_down` 状态只读推导 `wind_down_glow` 与 `night_lamp` 所需的归一化呼吸参数，并严守静默/隐私/退出门控。 | 71 |
| `world/yarn_ball.rs` | 可拨动桌面毛线球物理状态机（ID-49）：工作区地面摩擦减速滚动、左右边缘弹性反弹、鼠标靠近拨动、猫追逐伸爪拍击再加速与安全互斥退场。 | 520 |

### whisker-llm（21 个文件，3149 行）

> 路径前缀：`crates/whisker-llm/src/`

| 文件 | 职责 | 行数 |
|---|---|---:|
| `lib.rs` | 大模型接入：支持 OpenAI 兼容与 Anthropic Messages 协议，流式，带工具调用；预设 DeepSeek 与 GLM 两家。 | 16 |
| `client.rs` | HTTP 客户端：发请求，读流，把增量交给回调。阻塞式，放在工作线程上跑。 | 206 |
| `client/anthropic.rs` | Anthropic Messages API 适配：把通用消息/工具定义转成 `/v1/messages` 请求体，流式与非流式解析见 `stream`。 | 141 |
| `client/anthropic/stream.rs` | Anthropic Messages SSE 流式与非流式 JSON 响应解析及用量合并辅助。 | 168 |
| `client/anthropic/stream/non_sse.rs` | Anthropic Messages 非流式 JSON 响应解析、文本事件分发与用量合并辅助。 | 129 |
| `client/openai.rs` | OpenAI 兼容请求体构建、`stream_options` 回退策略、SSE 流读取与基础 HTTP 客户端配置。 | 187 |
| `client/redact_tests.rs` | 错误正文先脱敏后截断与 URL 凭据脱敏的纯函数单元测试（不依赖回环网络）。 | 177 |
| `client/stream_io.rs` | HTTP 流式读取、非 SSE 响应兜底与错误正文脱敏截断辅助。 | 193 |
| `client/tests.rs` | HTTP 客户端的测试：一段段假流，加上本机回环上的假服务。都不碰外网。 | 5 |
| `client/tests/loopback.rs` | HTTP 客户端本机回环假服务、超时截断与密钥脱敏测试。 | 252 |
| `client/tests/loopback/live_and_anthropic.rs` | 可选真机联网工具调用与 Anthropic 端点协议回环测试。 | 104 |
| `client/tests/stream.rs` | HTTP 客户端纯内存流读取、非 SSE 兜底与错误处理单元测试。 | 211 |
| `client/tests/stream/anthropic.rs` | Anthropic SSE/非 SSE 响应解析、用量合并与 OpenAI `stream_options` 回退单元测试。 | 162 |
| `client/types.rs` | HTTP 客户端公共类型：流式增量事件、对话结果与调用错误分类。 | 78 |
| `message.rs` | 对话消息与工具定义。字段名与 OpenAI 的格式一致，序列化后直接进请求体。 | 167 |
| `provider.rs` | 服务商预设与配置。支持 OpenAI 兼容与 Anthropic Messages 协议端点，按 `base_url` 自动识别并拼接。 | 189 |
| `provider/tests.rs` | 服务商端点拼接、预设匹配、基址校验与 URL 凭据脱敏单元测试。 | 134 |
| `provider/url.rs` | 服务商基址校验、规范化与日志/展示级 URL 凭据脱敏辅助。 | 121 |
| `sse.rs` | SSE 流的解析：把一行行 `data:` 攒成文字、推理与工具调用。 | 192 |
| `sse/tests.rs` | SSE 增量解析、分片工具调用拼接、流内错误识别与内容数组兼容测试。 | 116 |
| `usage.rs` | 结构化大模型 token 用量解析与汇总（兼容 OpenAI、DeepSeek 与 Anthropic 字段）。 | 201 |

### whisker-mod（63 个文件，10391 行）

> 路径前缀：`crates/whisker-mod/src/`

| 文件 | 职责 | 行数 |
|---|---|---:|
| `lib.rs` | mod 宿主：在隔离的 Lua 沙箱中加载 `mod.toml` 与 `init.lua` 并收集意图。 | 40 |
| `api.rs` | 宿主接口：mod 眼里的 `voocat` 表，登记类仅在 init.lua 有效，动作类逐个查权限。 | 182 |
| `api/actions.rs` | 沙箱运行期动作与查询接口：绑定 say、act、micro、set_reminder、remember、state、read 与私有 kv。 | 229 |
| `api/register.rs` | 宿主接口的初始化登记绑定（`voocat.tool`、`on`、`every`、`persona`、`look`），仅在 `init.lua` 阶段有效。 | 172 |
| `assets.rs` | 素材：mod 读自己目录里的文件。名字只能是文件名，不许带路径，大小有上限。 | 131 |
| `error.rs` | mod 侧的错误：哪个 mod、出了什么事。装不上与跑出错分开，前者整个 mod 不加载。 | 60 |
| `host.rs` | 宿主：管 mod 的沙箱与登记结果，把工具调用、钩子、定时器派进去，把意图收出来。 | 195 |
| `host/bundled.rs` | 内置 mod 的测试：从编进程序的文本里装、盘上的同 id 目录压过它、记号文件停用、个数上限留位子。 | 167 |
| `host/cases.rs` | 宿主的测试：装 mod、调工具、预算拦截与危险库隔离。 | 230 |
| `host/cases/lifecycle.rs` | 宿主的生命周期与扩展测试：加载报错、钩子改话、定时器、状态素材、热重载与校验。 | 205 |
| `host/cases/lifecycle/validation.rs` | 宿主的扩展校验与边界测试：提醒参数校验、人设收集、单 mod 自检与极大值定时器。 | 107 |
| `host/cases/security.rs` | 宿主的文件安全测试：拒绝符号链接清单/入口脚本与阻塞型命名管道。 | 74 |
| `host/dispatch.rs` | 宿主事件派发：将工具调用、说话改写钩子、信号钩子与到点定时器派入各 mod 沙箱。 | 169 |
| `host/gates.rs` | 宿主的测试：登记数到上限就拒、mod 停用后说清楚、`mod check` 只装目标、隐藏目录不算 mod、`voocat.look` 是登记类的。 | 6 |
| `host/gates/check_and_look.rs` | 宿主单模检查、隐藏目录过滤、配色权限与多配色包顺位加载测试。 | 209 |
| `host/gates/examples_schema.rs` | 官方示例 mod 全量加载检查与 `docs/mod.schema.json` 清单约束对齐回归测试。 | 92 |
| `host/gates/examples_schema/bounds.rs` | `docs/mod.schema.json` 枚举值、版本号、优先级与预算边界对齐回归测试。 | 133 |
| `host/gates/examples_schema/examples.rs` | 官方示例 mod 全量加载、`ModHost::check` 契约与文档覆盖回归测试。 | 176 |
| `host/gates/limits.rs` | 宿主登记上限、连续失败熔断与内存回收门禁测试。 | 238 |
| `host/gates/limits/speech_and_cap.rs` | 语音钩子改写权限门禁与 Mod 加载数量上限回归测试。 | 60 |
| `host/load.rs` | 装 mod：从 mods 目录与编进程序的内置清单读清单、可选 `pools.toml` 与入口脚本，经拓扑与优先级编排后装载。`voocat mod check` 也在这里。 | 200 |
| `host/load/discover.rs` | 扫描 mods 目录、识别 `.disabled` 停用记号并按数量上限合并磁盘与内置 mod 来源列表。 | 114 |
| `host/load/instantiate.rs` | 单个 mod 沙箱实例化、`pools.toml`/`sprites.toml` 加载与 `voocat mod check` 离线检验。 | 196 |
| `host/load/known.rs` | 记录已知已启用的外部（非内置）mod 列表，用于在外部目录被手动移除时发出一次性告警。 | 244 |
| `host/load/source.rs` | Mod 来源发现与清单预检：区分盘上目录与内置文本、大小写回退路径解析及符号链接隔离测试。 | 152 |
| `host/order.rs` | 多 mod 拓扑与优先级编排：处理冲突隔离、`load_after` 拓扑排序、优先级稳定决胜与环路安全兜底。 | 234 |
| `host/pools.rs` | 声明式台词/反馈池：从 mod 根目录读取可选 `pools.toml`（零 Lua 即可扩展内容），按加载顺序叠加/替换并支持权重与防连续重复抽样。 | 255 |
| `host/pools/tests.rs` | 声明式台词/反馈池的叠加合并、权重抽样防重与边界校验单元测试。 | 104 |
| `host/query.rs` | 宿主只读查询、外观与序列帧资产汇总及状态摘要构建。 | 157 |
| `host/tools.rs` | 宿主的工具与信号钩子的测试：名字与参数的规矩、停用后的报错、信号钩子收到的字段。 | 169 |
| `host/v2_cases.rs` | Mod v2 编排与声明式台词池的宿主集成测试。 | 270 |
| `host/v2_cases/example.rs` | 官方 cozy-lines-v2 示例包的清单校验、叠载与全量共存回归测试。 | 83 |
| `intent.rs` | 意图：mod 想让猫做的事。运行时把它们翻成内核的 Event，mod 自己碰不到内核。 | 203 |
| `kv.rs` | mod 私有持久化 KV 存储：按 `mod_id` 隔离，严守 ADR-003 容量与键值格式闸，支持原子落盘与无盘内存回退。 | 297 |
| `manifest.rs` | `mod.toml`：一个 mod 的身份、权限、预算与 v2 编排元数据。字段写错、id 不合规都在这里拦下。 | 251 |
| `manifest/cases.rs` | `mod.toml` 清单解析、预算夹紧、大小拒收与 v2 字段校验单元测试。 | 140 |
| `manifest/io.rs` | mod 清单与脚本受限读取：拒绝符号链接、非普通文件与超限内容。 | 53 |
| `pack.rs` | mod 包：一个 mod 目录打成 zip，或者把 zip 解开成文件。 | 240 |
| `pack/path.rs` | mod 包路径安全校验、分隔符归一与大小写无关冲突归并。 | 130 |
| `pack/tests.rs` | mod 包的测试：打包与解包来回、别处做的 zip 也认、危险的路径与超限都被拦下，而且拦下时盘上不留东西。 | 198 |
| `pack/tests/round_trip.rs` | mod 包打包解包往返确定性与第三方工具生成 zip 兼容读取测试。 | 82 |
| `pack/tests/safety_and_unicode.rs` | mod 包路径安全门禁、反斜杠兼容、异常归档拦截与 0x7075 Unicode 路径测试。 | 151 |
| `pack/tests/safety_and_unicode/unicode_path.rs` | ZIP 0x7075 Unicode 路径扩展字段解码与安全门禁测试。 | 143 |
| `pack/tests/validation.rs` | mod 包上限校验、损坏归档回滚、重复与冲突路径、符号链接及清单定位的单元测试。 | 225 |
| `pack/zip.rs` | 标准单卷 zip 容器的目录读取、CRC32 校验与条目解压。 | 272 |
| `pack/zip/name.rs` | zip 中央目录条目的 UTF-8 文件名解析与 Info-ZIP `0x7075` Unicode 路径回退。 | 50 |
| `pack/zip/write.rs` | 标准单卷 zip 容器的归档写入、deflate 压缩回退与目录尾记录编码。 | 89 |
| `pattern.rs` | Lua 模式匹配的 Rust 实现，带步数上限以防病态回溯卡死主循环。 | 241 |
| `pattern/captures.rs` | Lua 模式匹配的捕获管理、回溯量词展开（`+`/`*`/`-`）与捕获提取辅助。 | 154 |
| `pattern/cases.rs` | 模式匹配的测试：与 Lua 自带的 C 实现逐例对照返回值与报错。 | 195 |
| `pattern/cases/limits.rs` | 模式匹配的步数上限、字面线性查找、内存约束与辅助函数单元测试。 | 170 |
| `pattern/classes.rs` | Lua 模式字符类解析、括号字符集匹配、配对查找与字面子串查找。 | 183 |
| `pattern_fns.rs` | 模式函数：为 Lua 暴露 `string.find`、`match`、`gmatch`、`gsub` 兼容封装。 | 185 |
| `pattern_fns/gmatch.rs` | `string.gmatch` 注册与受 Lua 内存上限约束的闭包迭代器实现。 | 106 |
| `pattern_fns/gsub.rs` | 受 Lua 内存上限约束的 `string.gsub` 实现与替换模板展开。 | 198 |
| `sandbox.rs` | Lua 沙箱：白名单标准库、指令预算、墙钟上限。一个 mod 一个实例，全局表互相看不见。 | 244 |
| `sandbox/cases.rs` | 沙箱的测试：读盘的函数不在、`__gc` 挂不上、`pcall` 循环绕不过预算、墙钟拦得住 C 函数循环、表转 JSON 的边界。 | 205 |
| `sandbox/cases/json.rs` | 沙箱的 JSON 与 Lua 值互转边界、null 映射、DAG 限制及钩子开销测试。 | 196 |
| `sandbox/json.rs` | Lua 值与 JSON 之间的有界安全互转（防共享 DAG 膨胀、深度超限、非有限数与非 UTF-8 字符串）。 | 212 |
| `sprites.rs` | 声明式序列帧清单 `sprites.toml` 与安全 PNG 资产读取：严守相对路径、禁符号链接、512 KiB 体积与 PNG 魔数校验。 | 184 |
| `sprites/tests.rs` | `sprites` 模块单元测试：覆盖合法序列帧加载、非法规格、路径穿越、魔数校验、超体积与符号链接拦截。 | 120 |
| `testkit.rs` | 测试公用的东西：带进程号与自增序号的临时 mods 目录、往里写 mod 与起宿主的助手、模式匹配的原味对照。 | 132 |
| `tool.rs` | 工具：mod 登记给大模型用的能力。清单进大模型的工具表，调用回到 mod 的回调。 | 89 |

### whisker-platform（35 个文件，9084 行）

> 路径前缀：`crates/whisker-platform/src/`

| 文件 | 职责 | 行数 |
|---|---|---:|
| `lib.rs` | 平台抽象：内核、运行时与 OS 之间的契约。只放 trait 和纯数据类型，任何平台都能 headless 实现。 | 159 |
| `bio_debug.rs` | Phase 2 T6 生理调试面板纯契约入口：汇总状态直写、仅内存 `BioTuning` 覆盖、计算型指南估算器与 `target = "bio"` 审计日志契约。 | 34 |
| `bio_debug/audit.rs` | Phase 2 生物共振审计日志契约：统一 `target = "bio"` 事件枚举、紧凑键值格式化与最近记录环形缓冲。 | 354 |
| `bio_debug/estimator.rs` | Phase 2 T6 调试面板「计算型指南」天数估算器：基于实时生理状态与 `BioTuning` 估算日维持热量及变圆、变胖、变瘦、解锁露肚皮天数。 | 290 |
| `bio_debug/snapshot.rs` | Phase 2 T6 调试面板四分区纯契约：状态直写载荷、时间快进枚举、只读因果遥测与面板动作指令。 | 326 |
| `bio_debug/tests.rs` | Phase 2 T6 生理调试面板契约、仅内存 `BioTuning` 校验、计算型指南估算器与 `target = "bio"` 审计格式单元测试。 | 316 |
| `bio_debug/tuning.rs` | 仅驻留内存的生物共振计算参数临时覆盖结构：提供预设档位、正数/区间防除零校验与审计差异生成。 | 467 |
| `capabilities.rs` | 跨平台只读能力契约：按系统版本与运行时权限分级描述视觉材质、DPI、深浅色与系统集成上限。 | 365 |
| `cat_attributes.rs` | 跨平台「猫咪属性面板」视图契约：统一基础资料、双层心情、公开状态条、体态摘要与照护提示的数据模型及纯函数格式化辅助。 | 330 |
| `debug.rs` | 原生实时数值调试窗口的数据快照与双向编辑/触发契约（临时覆写仅驻留内存，窗顶地形与眼神模式开关写入设置）。 | 235 |
| `framing.rs` | 控制通道成帧与超时约定：一行 JSON 请求换一行 JSON 回复，行尾是 `\n`。 | 220 |
| `headless.rs` | Headless 平台：不碰 OS 的占位实现，给测试与非 Windows 目标用。 | 119 |
| `info.rs` | 平台查到的事实：会话、内存、显示器、前台窗口、可见窗口快照、会话事件、感知器报告。 | 162 |
| `onboard.rs` | 首次开箱的平台交互窗抽象：第一幕便签编辑条、第三幕取名输入框、第四幕呼叫喵星表单，不碰 OS 类型。 | 138 |
| `pet_profile.rs` | 「我的猫咪」档案与成长卡片的跨平台视图/补丁结构、展示文案换算与测试覆写钩子。 | 323 |
| `pet_profile/eggs.rs` | 「我的猫咪」档案卡片中 ID-78 里程碑专属口头禅的展示结构与派生换算逻辑。 | 133 |
| `pet_profile/tests.rs` | 「我的猫咪」档案文案换算、校验、成就徽章与里程碑口头禅单元测试。 | 250 |
| `platform.rs` | Platform trait。内核与运行时只通过它拿事实、下命令，拿到的都是纯数据，失败走 io::Error。 | 226 |
| `settings.rs` | 设置面板的数据契约：运行时组装当前视图交给平台层展示，用户确认后把改动交回运行时落盘。 | 448 |
| `settings/mods.rs` | 设置面板 Mod 加载列表的数据契约、操作请求枚举与列表行格式化辅助。 | 85 |
| `settings/normalize.rs` | 设置面板表单保存时的纯逻辑归一化与校验辅助：番茄钟时长、模型供应商与数据目录比较。 | 112 |
| `settings/reminders.rs` | 设置面板中的提醒数据契约、星期表达式解析与列表行格式化辅助。 | 586 |
| `settings/session.rs` | 设置面板的扩展会话数据：猫名读写、按实例改名、删除实例请求暂存、模型列表拉取、Mod 管理、Token 用量与软件更新回调。 | 412 |
| `settings/tests.rs` | 设置面板数据契约、会话扩展与令牌隔离单元测试；提醒与星期用例见 `reminder_and_weekdays`。 | 251 |
| `settings/tests/reminder_and_weekdays.rs` | 设置面板提醒模式与星期输入解析格式化单元测试。 | 128 |
| `settings/token_usage.rs` | 设置面板 Token 用量统计的数据契约与多行文本格式化辅助（四项分项展示，不含合并混淆）。 | 107 |
| `settings/updater.rs` | 设置面板「软件更新」页的数据契约：自定义更新源配置、检查结果与异步下载安装回调。 | 89 |
| `sound.rs` | 跨平台程序化音频合成器（22050Hz 16-bit 单声道 PCM，零外部依赖）。 | 400 |
| `sound/ambient.rs` | 纯程序化伴随环境音合成器（ID-58）：零外部音频文件，纯数学生成可无缝循环的呼噜、细雨与暖阳微噪 PCM/WAV。 | 477 |
| `sound/ambient_player.rs` | 跨平台伴随环境音循环播放后端（ID-58）：Windows 侧基于 Win32 `PlaySoundW` 异步内存 WAV 循环（切歌/停播即刻生效、零句柄与缓冲泄漏），非 Windows 侧提供无副作用安全桩与录制器供离线单测校验。 | 274 |
| `sound/dsp.rs` | 纯 Rust 零依赖轻量音频 DSP 原语：确定性噪声、一阶低通、二阶共振峰/带通滤波与去爆音归一化。 | 218 |
| `sound/foley.rs` | 轻柔 Foley 拟物音、提醒风铃与多情绪拟猫声谱预设（ID-89：打招呼颤音、撒娇咕噜、委屈短哼、逗猫咔哒双连音）。 | 258 |
| `sound/tests.rs` | 13 种程序化音效 PCM 工程指标（时长、确定性、峰值、RMS、起止归零与互异性）测试。 | 120 |
| `sticky_notes.rs` | 迷你桌面便签与今日专注待办数据模型（零外部依赖）：最多 5 条今日小目标，支持增删勾选、按日归档、JSON 编解码与测试弹窗钩子。 | 566 |
| `surface.rs` | Surface：宠物窗口的抽象。运行时只认这个 trait，Windows 与 macOS 各自实现。 | 106 |

### whisker-platform-win（163 个文件，34118 行）

> 路径前缀：`crates/whisker-platform-win/src/`

| 文件 | 职责 | 行数 |
|---|---|---:|
| `lib.rs` | Windows 平台实现：窗口与消息泵、显示器、光标、控制管道、截屏、会话、内存、时区。 | 217 |
| `audio.rs` | Windows 异步音效播放后端：基于 Win32 `waveOut` API（零外部依赖）。 | 313 |
| `autostart.rs` | 开机自启：写入或删除当前用户的 `HKCU\Software\Microsoft\Windows\CurrentVersion\Run\VooCat`。 | 132 |
| `bubble_window.rs` | 独立发言气泡分层弹窗：脱离宠物缩放，按系统 DPI 独立渲染透明气泡、支持鼠标穿透与按钮点击回传。 | 414 |
| `capture.rs` | 屏幕截取：把屏幕上一块矩形抓成 Frame。会话没有连接显示设备时整屏抓取会失败，比如 RDP 断开后的会话。 | 118 |
| `cat_attributes_dialog.rs` | 窄长型「猫咪状态」无边框毛玻璃浮卡：支持右键菜单弹出与托盘图标悬停快览，点击卡外或按 Esc 立即收起。 | 357 |
| `cat_attributes_dialog/hover.rs` | 系统托盘悬停非模态「猫咪状态」浮卡：不抢焦点贴齐托盘图标上方，光标移出图标与浮卡（含中间走廊）后自动收起。 | 333 |
| `cat_attributes_dialog/layout.rs` | 窄长型「猫咪状态」浮卡网格常量：统一左右基准线（`x = 16..152`），四段纵向分区留足呼吸感。 | 49 |
| `cat_attributes_dialog/paint.rs` | 窄长型「猫咪状态」无边框毛玻璃浮卡绘制：统一左右基准线、四段纵向分区与主题令牌驱动（支持现代细条与卡通胶囊两种形态）。 | 239 |
| `chat_input.rs` | 桌面内联快捷聊天栏：80% 半透明高斯模糊真圆角现代浮窗，与「呼叫喵星」质感统一。 | 226 |
| `chat_input/create.rs` | 快捷聊天栏原生窗口与子控件创建：注册类、应用真圆角、挂载历史翻阅子类并截取背后毛玻璃背板。 | 245 |
| `chat_input/layout.rs` | 快捷聊天栏的几何布局常量、输入框底色画刷、真圆角区域裁剪与猫头锚点落位计算。 | 123 |
| `chat_input/state.rs` | 桌面内联快捷聊天栏的线程局部状态、句柄归属判断与提交队列管理。 | 122 |
| `chat_input/tests.rs` | 快捷聊天栏布局与圆角内缩几何单元测试。 | 24 |
| `chat_input/view.rs` | 桌面内联快捷聊天栏的窗口过程、焦点环切换、失焦自动收起与命令分发。 | 193 |
| `chat_input/view/render.rs` | 桌面内联快捷聊天栏的毛玻璃背板采集、窗口自绘与 DPI 切换重排。 | 209 |
| `compat.rs` | Win32 动态符号加载与 Windows 7+ 版本/DWM 能力探测降级层，彻底消除高版本 DLL 静态导入。 | 240 |
| `debug_window.rs` | 原生 Win32 可编辑三栏实时数值调试窗口：macOS 15 卡片风格，支持基础数值编辑、复选框临时覆写、调试开关、门控概率只读显示与 18 项动作直触。 | 138 |
| `debug_window/api.rs` | 调试窗口的对外控制入口：可见性切换、快照刷新、指令取出、前景过滤与退出销毁。 | 175 |
| `debug_window/bio_card.rs` | 调试窗口底部通栏卡片（Card 12）：Wave 3 T6 生理共振四分区遥测、状态直写、时间快进、成长倍率覆盖与审计流。 | 507 |
| `debug_window/cli_bar.rs` | 调试窗口底部全宽卡片（Card 10）：常用 CLI 快捷入口控件构建与点击派发。 | 221 |
| `debug_window/cli_bar/actions.rs` | 调试窗口 Card 10「常用 CLI 快捷入口」按钮点击派发与回放文件选择。 | 154 |
| `debug_window/cli_bar/catalog.rs` | 调试窗口 Card 10 控件 ID、快捷命令/微动作目录表、逻辑几何与防重叠单测。 | 180 |
| `debug_window/handlers.rs` | 调试窗口的消息过程、脏标记追踪、焦点环联动与命令分发。 | 280 |
| `debug_window/handlers/form.rs` | 调试窗口的严格表单解析、复选框即时生效与覆写参数提交逻辑。 | 275 |
| `debug_window/handlers/state.rs` | 调试窗口的隐藏重置、快照读取、脏标记追踪与编辑框焦点环联动。 | 114 |
| `debug_window/layout.rs` | 调试窗口的网格化 DPI 缩放控件构建与受 `SYNCING` 保护的只读快照同步。 | 421 |
| `debug_window/layout/builder.rs` | 调试窗口的 DPI 缩放子控件构建器，统一封装标签、输入框、复选框与自绘按钮创建。 | 98 |
| `debug_window/layout/sync.rs` | 调试窗口的受 `SYNCING` 保护只读快照同步与地形遥测文本格式化。 | 285 |
| `debug_window/lifecycle.rs` | 调试窗口的创建、外框尺寸约束、子控件销毁与跨 DPI 显示器重建辅助。 | 261 |
| `debug_window/paint.rs` | 调试窗口的 macOS 15 分组卡片几何、离屏缓存滚动背景绘制与焦点环辅助。 | 154 |
| `debug_window/paint/cache.rs` | 调试窗口滚动视口静态背景光栅化与缓存键构造（复用 `ui::scroll_pane::OffscreenBgCache`）。 | 87 |
| `debug_window/paint/controls.rs` | 调试窗口的宿主底栏与日志框绘制、自绘控件分发、控件着色与主题热更新。 | 236 |
| `debug_window/paint/grid.rs` | 调试窗口的严格网格布局常量、分组卡片表、统一矩阵排布与输入框/按钮逻辑坐标。 | 245 |
| `debug_window/paint/tests.rs` | 调试窗口滚动视口卡片几何、网格对齐轴与防重叠/防裁切回归单元测试。 | 265 |
| `debug_window/scroll.rs` | 调试窗口的垂直滚动子视口：复用通用 `ui::scroll_pane`，管理下拉框展开保护以及固定底栏重排。 | 138 |
| `debug_window/scroll/bar.rs` | 调试窗口垂直滚动条位置更新与 `WM_VSCROLL` 委托。 | 56 |
| `debug_window/scroll/layout.rs` | 调试窗口滚动子视口与固定底栏的 DPI 布局计算。 | 88 |
| `debug_window/scroll/wheel.rs` | 调试窗口滚动视口的滚轮事件拦截与日志框/下拉列表豁免判断。 | 98 |
| `debug_window/spec.rs` | 调试窗口的静态控件 ID、消息常量与字段/动作表定义。 | 134 |
| `desktop.rs` | 可见顶层窗口的显式 Z 序快照与单窗瞬时状态查询，供单向平台地形、遮挡减法与快通道随窗跟踪使用。 | 229 |
| `focus.rs` | 前台窗口与布局变化监测：用 WinEvent 钩子监听焦点切换、最小化、拖放结束与前台最大化/全屏变化，不轮询。 | 233 |
| `focus/paths.rs` | 前台窗口信息查询与带 TTL 缓存的进程可执行文件路径解析。 | 102 |
| `focus/uia.rs` | 后台 MTA 线程的 UI Automation 密码框焦点检测。 | 93 |
| `hooks.rs` | 全局输入钩子：低级鼠标与键盘。只统计活动量，不记键码也不记内容。 | 119 |
| `idle.rs` | 用户空闲时长：系统报告的距上一次键鼠输入过了多久。 | 21 |
| `input.rs` | 鼠标的原始输入查询：光标位置与左键状态。全局键鼠活动在 `hooks`，空闲时长在 `idle`。 | 23 |
| `locks.rs` | 命名互斥量：多个实例之间抢“唯一写者”这类角色。拿到的人独占，进程退出时系统自动释放。 | 50 |
| `memory.rs` | 进程内存占用。给 status 与 selftest 报数，判断“内存占用低”靠它。 | 31 |
| `monitors.rs` | 显示器：边界、工作区、哪块是主屏。坐标是物理像素，前提是进程已声明按显示器 DPI 感知。 | 58 |
| `onboard_input.rs` | 首次开箱的原生 Win32 可聚焦输入浮窗：第一幕便签编辑条、第三幕透明无边框铭牌 IME 焦点层、第四幕 80% 磨砂真圆角现代输入浮窗。 | 190 |
| `onboard_input/call_layout.rs` | 第三幕卡通铭牌与第四幕 80% 磨砂真圆角现代输入浮窗的布局几何与纯单测。 | 170 |
| `onboard_input/controls.rs` | 首次开箱输入浮窗的控件构建与 DPI 重排。 | 206 |
| `onboard_input/controls/call.rs` | 首次开箱第四幕（呼叫）浮窗控件创建、自定义字段显隐与模型按钮状态同步。 | 172 |
| `onboard_input/controls/layout.rs` | 首次开箱输入浮窗的子控件句柄快照与 DPI 重排布局。 | 119 |
| `onboard_input/handlers.rs` | 首次开箱输入浮窗的焦点点击、DPI 切换、背板刷新与窗口过程消息分派。 | 247 |
| `onboard_input/handlers/commands.rs` | 首次开箱输入浮窗的命令分派、焦点环更新及外链打开。 | 159 |
| `onboard_input/handlers/commands/call_actions.rs` | 首次开箱召唤幕的模型列表拉取、选择器弹窗与服务商切换逻辑。 | 161 |
| `onboard_input/handlers/commands/note_actions.rs` | 首次开箱档案幕的品种选择弹窗与月龄编辑交互。 | 135 |
| `onboard_input/handlers/name_edit.rs` | 第三幕铭牌隐形输入框子类化（隐藏原生光标与上报 IME 组合击键）及画布文字绘制辅助。 | 129 |
| `onboard_input/handlers/paint.rs` | 首次开箱输入浮窗的磨砂面板、铭牌透明色键与文字绘制。 | 289 |
| `onboard_input/note_layout.rs` | 第一幕「猫星寄出便签」紧凑悬浮条的布局几何与月龄解析工具。 | 121 |
| `onboard_input/state.rs` | 首次开箱输入浮窗的线程局部状态、句柄归属判断与动作队列管理。 | 122 |
| `onboard_input/sync.rs` | 首次开箱输入浮窗的状态同步、窗口拉起与第一幕月龄输入框防回环更新。 | 180 |
| `onboard_input/window.rs` | 开箱输入浮窗的 GDI 资源封装、真圆角裁切、锚点定位与 Win32 窗口创建。 | 266 |
| `pet_profile_dialog.rs` | 「我的猫咪」原生 Win32 档案卡片弹窗：macOS 15 分组卡片风格，含顶部实时品种头像卡、基础档案编辑、对话性格三档胶囊、显式记忆本、Per-Monitor DPI 与深浅主题热切。 | 411 |
| `pet_profile_dialog/actions.rs` | 「我的猫咪」档案窗口的绘制、控件交互、记忆增删、保存校验与 DPI 重排处理。 | 281 |
| `pet_profile_dialog/avatar.rs` | 「我的猫咪」顶部档案卡实时品种头像合成渲染。 | 76 |
| `pet_profile_dialog/eggs.rs` | 「我的猫咪」专属口头禅（ID-78）里程碑彩蛋卡片控件填充。 | 47 |
| `pet_profile_dialog/layout.rs` | 「我的猫咪」档案卡片的 macOS 15 分组卡片逻辑布局、子控件创建与 DPI 重排。 | 456 |
| `pet_profile_dialog/memory.rs` | 「我的猫咪」显式记忆卡片子模块：纯内存增删编辑器状态与 Win32 记忆卡片控件填充。 | 231 |
| `pet_profile_dialog/personality.rs` | 「我的猫咪」对话性格倾向卡片控件填充（粘人度 / 傲娇度 / 话痨度三档胶囊分段控件）。 | 122 |
| `pet_profile_dialog/tests.rs` | 「我的猫咪」档案弹窗保存补丁校验的单元测试。 | 33 |
| `pipe.rs` | 实例控制管道：`\\.\pipe\voocat-<id>`，一行请求换一行回复，都以 `\n` 结尾。 | 168 |
| `pipe/stream.rs` | 命名管道的单次重叠 IO 事件封装、超时等待与带整段截止时间的双工字节流。 | 250 |
| `platform.rs` | WinPlatform：把会话、内存、时区、显示器、光标拼起来交给 Platform trait。 | 247 |
| `pomodoro_mini_window.rs` | 番茄钟独立迷你计时浮窗（Batch 73 · 方案 B）：复用 `ui::floating_shell` 无边框圆角毛玻璃壳，支持顶部拖拽、Per-Monitor DPI、深浅主题热切与暂停/跳过/停止三钮操作。 | 420 |
| `pomodoro_mini_window/paint.rs` | 番茄钟独立迷你计时浮窗的字体创建、控制按钮布局与倒计时进度叠加绘制辅助。 | 259 |
| `pomodoro_mini_window/tests.rs` | 番茄钟独立迷你计时浮窗快照格式化、布局边界与多 DPI 命中测试回归单元测试。 | 117 |
| `security.rs` | 管道的安全描述符：只许本用户、SYSTEM 与管理员连上来。 | 120 |
| `session.rs` | 会话与权限：进程在哪个会话、是否在交互桌面、是否提权。SSH 会话里 interactive 为 false。 | 75 |
| `settings_dialog.rs` | 原生 Win32 设置面板：macOS 15 Sequoia 侧边栏导航 + 单列分组卡片风格，不嵌 WebView、不开端口，支持 Per-Monitor DPI。 | 435 |
| `settings_dialog/controls.rs` | 设置面板的 macOS 15 Sequoia 侧边栏 + 单列分组卡片几何、分页卡片表与输入框外框定义。 | 281 |
| `settings_dialog/controls/builder.rs` | 设置面板子控件构建器：封装主窗口固定控件与滚动视口分页控件（自动平移坐标）的创建。 | 319 |
| `settings_dialog/controls/layout.rs` | 设置面板子控件 `WM_DPICHANGED`/`WM_SIZE` 重排逻辑、滚动视口同步与 7 分页显隐切换。 | 171 |
| `settings_dialog/controls/layout/table.rs` | 设置面板 7 分页子控件的几何重排声明表与字体槽位定义。 | 467 |
| `settings_dialog/controls/layout/tests.rs` | 设置面板 5 分页×3 提醒模式几何防重叠、右边界防裁切与按钮最小高度单元测试。 | 176 |
| `settings_dialog/controls/populate.rs` | 设置面板 5 分页单列分组卡片控件填充、外观/天气/白噪音选项映射与数据目录初始提示文案生成。 | 488 |
| `settings_dialog/focus_rem.rs` | 设置面板第 6 页「专注与提醒」的 Win32 布局规格与卡片转换（纯逻辑已下沉至 `whisker_platform::settings::reminders`）。 | 76 |
| `settings_dialog/handlers.rs` | 设置面板的消息分发、自绘背景、焦点环、DPI 切换与提醒/实例/数据目录操作辅助函数。 | 421 |
| `settings_dialog/handlers/data_dir.rs` | 设置面板的数据目录打开与系统文件夹选择对话框操作。 | 127 |
| `settings_dialog/handlers/font_tuning.rs` | 设置面板「高级与数据」分页的界面字体、字号、字重与右键菜单比例实时微调卡片。 | 508 |
| `settings_dialog/handlers/models.rs` | 设置面板大模型列表的后台线程异步拉取、序号防串台、供应商切换清理与下拉选择交互。 | 227 |
| `settings_dialog/handlers/models/state.rs` | 设置面板模型列表异步拉取的回传槽、输入框占位文案与控件状态辅助。 | 69 |
| `settings_dialog/handlers/mods.rs` | 设置面板右栏「Mod 管理」卡片：列表展示、选择状态与按钮同步。 | 186 |
| `settings_dialog/handlers/mods/actions.rs` | 设置面板「Mod 管理」异步动作派发、确认弹窗与后台结果回填。 | 265 |
| `settings_dialog/handlers/paint_and_dpi.rs` | 设置面板主窗口绘制（侧边栏 + 底栏）、焦点环局部刷新、滚轮拦截路由与 `WM_DPICHANGED` 重排。 | 322 |
| `settings_dialog/handlers/paint_and_dpi/pane.rs` | 设置面板右侧滚动子视口的离屏 DIB 背景缓存、局部焦点环叠加与 Page 5 自绘胶囊/提醒卡片绘制。 | 469 |
| `settings_dialog/handlers/paint_and_dpi/pane/interaction.rs` | 设置面板右侧滚动子视口内的悬停、移出与左键点击交互（含 Page 5 自绘胶囊、提醒卡片与输入框焦点命中）。 | 225 |
| `settings_dialog/handlers/token_usage.rs` | 设置面板 Page 3 Card 2「Token 用量」卡片：按今日/累计及分项展示 `in / out / cache_read / cache_write`。 | 61 |
| `settings_dialog/handlers/update.rs` | 设置面板「软件更新」分页：支持自定义更新链接、后台检查新版本、展示发行说明、一键下载热替换与取消下载； | 478 |
| `settings_dialog/ids.rs` | 设置面板窗口样式、消息常量与全部子控件 ID 定义。 | 158 |
| `settings_dialog/instances.rs` | 设置面板 Card 4「实例管理」交互逻辑：选中回填猫名、按实例改名、停止实例与安全删除。 | 211 |
| `settings_dialog/instances/rename.rs` | 设置面板实例改名逻辑：猫名校验、按实例写回 `persona.toml` 与列表行刷新。 | 135 |
| `settings_dialog/reminders.rs` | 设置面板「定时提醒」多模式（周期 / 每天定点 / 单次定点）交互与时间解析。 | 208 |
| `settings_dialog/reminders/actions.rs` | 设置面板「定时提醒」卡片的添加/更新、删除、行内启停、回填编辑与清理已完成按钮响应处理。 | 331 |
| `settings_dialog/reminders/parse.rs` | 设置面板「定时提醒」的时间解析、单次目标推算与新增提醒参数校验。 | 139 |
| `settings_dialog/reminders/tests.rs` | 设置面板「定时提醒」时间解析与输入校验单元测试。 | 232 |
| `settings_dialog/save.rs` | 设置面板保存提交、非关键项即时生效采集、模型供应商归一化与数据目录比较逻辑。 | 299 |
| `settings_dialog/sidebar.rs` | 设置面板左侧 macOS 15 Sequoia 导航边栏：Win11 原生实时 Acrylic 磨砂底板（Win10 自动回退纯色）、5 分类纯色强调胶囊与带 Alpha 通道的 ClearType 文字绘制。 | 374 |
| `settings_dialog/window.rs` | 设置面板的窗口归属判定、应用图标绑定、主题热刷新、类注册与生命周期守卫。 | 134 |
| `sticky_notes_window.rs` | 「今日便签」原生 Win32 无边框圆角毛玻璃浮窗（浮窗壳首个样板）：Per-Monitor DPI、深浅主题热切与今日 5 条专注待办编辑。 | 587 |
| `sticky_notes_window/layout.rs` | 「今日便签」无边框圆角毛玻璃浮窗的 macOS 15 分组卡片逻辑布局、子控件创建、列表刷新与 DPI 重排。 | 396 |
| `timezone.rs` | 本地时区：按给定墙钟时刻算偏移，夏令时交给系统，不自己维护时区表。 | 48 |
| `tray.rs` | 系统托盘图标：挂在宠物窗口句柄上，右键弹托盘菜单、双击开设置，资源管理器重启后自动补挂。 | 153 |
| `ui.rs` | Windows 共享 macOS 15 风格 UI 基础设施：Per-Monitor DPI 缩放、目标显示器工作区、主题/字体缓存与 DWM 窗口外观。 | 236 |
| `ui/acrylic_child.rs` | Win11 DWM Acrylic 浮窗内原生 GDI `EDIT`/`STATIC` 子控件不透明 Alpha 包装。 | 224 |
| `ui/card_list.rs` | 共享自绘卡片行列表：圆角卡片项（主标题、副标题、悬停/选中态、可选内联开关与操作热区）、滚动裁剪与命中测试。 | 347 |
| `ui/dropdown.rs` | macOS 15 风格自定义下拉选择框（`VooCatDropdown`）：圆角表面 + 右侧双箭头徽章 + 磨砂弹出列表。 | 438 |
| `ui/file_dialog.rs` | 原生 Win32 文件打开对话框（`IFileOpenDialog`）与扩展名校验辅助，供设置面板与调试窗口复用。 | 137 |
| `ui/floating_shell.rs` | 共享无边框圆角毛玻璃浮窗壳：去除粗标题栏、Win11 DWM Acrylic 实时磨砂（Win10 圆角纯色回退）、顶部拖拽与右上角自绘关闭按钮。 | 472 |
| `ui/fonts.rs` | Windows UI 双套字体适配与实时切换：检测到苹方启用「苹方 500 专属比例」，缺失时回退「微软雅黑 500 比例」。 | 576 |
| `ui/fonts/custom.rs` | 自定义字体目录扫描、私有加载（`FR_PRIVATE`：苹方私人模式 + MiSans/HarmonyOS Sans 免费商用模式 + 手动切换）与菜单字体打开辅助。 | 254 |
| `ui/fonts/prefs.rs` | 界面字体与右键菜单比例微调配置的轻量持久化（`<数据根>/config/ui_font.conf`）。 | 169 |
| `ui/fonts/registry.rs` | Windows 字体注册表扫描与系统字体目录规范化校验。 | 198 |
| `ui/fonts/registry/gdi.rs` | GDI 已安装字体族名枚举、族名匹配与新增注册字面择优逻辑。 | 99 |
| `ui/fonts/registry/matching.rs` | 字体族名匹配打分、字重后缀推断与合成加粗强度计算。 | 124 |
| `ui/fonts/registry/tests.rs` | 字体注册表匹配打分、扩展名过滤与新增字面择优单元测试。 | 62 |
| `ui/menu.rs` | macOS 15 风格自绘分层弹出菜单：支持一级与二级子菜单、Per-Monitor DPI、悬停胶囊与键盘导航。 | 276 |
| `ui/menu/guard.rs` | 弹出菜单生命周期守卫：退出消息循环时成对释放捕获、窗口、DIB 资源并恢复前景焦点。 | 56 |
| `ui/menu/state.rs` | 弹出菜单活跃状态、二级子菜单窗口管理、句柄登记与帧提交辅助。 | 317 |
| `ui/menu/tests.rs` | 自绘弹出菜单字体读取重入安全性与渲染单元测试。 | 30 |
| `ui/menu/wndproc.rs` | 自绘分层弹出菜单窗口过程：处理一级与二级子菜单悬停点击、左右键展开/收起、失焦收起与系统主题热切。 | 305 |
| `ui/model_picker.rs` | 可滚动的模型候选下拉弹窗：供呼叫喵星与设置面板复用，支持长列表滚轮/滚动条、键盘确认与深浅主题。 | 257 |
| `ui/model_picker/tests.rs` | 模型候选下拉弹窗几何限高与翻转布局单元测试。 | 34 |
| `ui/model_picker/wndproc.rs` | 模型候选下拉弹窗与内嵌列表框的 Win32 窗口过程及子类化回调。 | 158 |
| `ui/pill_group.rs` | 共享圆角胶囊选择组：支持单选（如 `25/5`、`50/10`）与多选（如 `一 二 三 四 五 六 日`），含布局求解、命中测试与渲染。 | 178 |
| `ui/resources.rs` | Windows UI 共享 GDI 资源缓存：按 DPI 管理的 ClearType 字体集合、实色画刷集合与子控件描述。 | 125 |
| `ui/scroll_pane.rs` | 通用原生 Win32 垂直滚动子视口：统一管理滚动条范围、高精度滚轮余数累加、子控件同步平移与离屏 DIB 背景缓存。 | 345 |
| `ui/scroll_pane/cache.rs` | 滚动视口静态背景离屏 DIB 缓存与聚焦输入框焦点环局部叠加绘制。 | 142 |
| `ui/segmented.rs` | macOS 15 风格自定义分段控件（`VooCatSegmented`）：凹槽轨道 + 悬浮白色选中胶囊。 | 171 |
| `ui/segmented/paint.rs` | 自定义分段控件的 GDI 像素帧绘制、命中索引计算与父窗口变更通知。 | 180 |
| `ui/segmented/proc.rs` | 分段控件（`VooCatSegmented`）窗口过程、鼠标/键盘交互与点击提交判定。 | 221 |
| `ui/sfnt.rs` | 纯 Rust 轻量 SFNT/TTC 字体 `name`/`OS/2` 表解析器，用于读取自定义字体族名并按简体中文与目标字重选择 TTC 字面索引。 | 226 |
| `ui/sfnt/parse.rs` | SFNT/TTC 二进制目录偏移与 `name`/`OS/2` 表解析实现。 | 163 |
| `ui/sfnt/tests.rs` | SFNT/TTC 字体解析与简体中文/字重优先选择单元测试。 | 107 |
| `ui/slider.rs` | macOS 15 风格自定义滑块控件（`VooCatSlider`）：圆角轨道 + 圆形把手 + 右侧实时数值标签。 | 424 |
| `ui/surface.rs` | Windows UI 表面绘制与显示器几何辅助：Per-Monitor DPI 换算、目标显示器工作区与 GDI/分层窗口贴图。 | 274 |
| `ui/surface/dpi.rs` | 显示器几何与 Per-Monitor DPI 换算辅助：窗口外框尺寸、工作区居中钳制与 DPI 查询。 | 115 |
| `ui/theme.rs` | Windows 系统浅色/深色主题检测、注册表读取与 `WM_SETTINGCHANGE` 监听。 | 238 |
| `ui/theme/controls.rs` | Windows 主题外观应用：DWM 标题栏沉浸配色、控件 `DarkMode_Explorer` 主题、磨砂背板采集与底色画刷分发。 | 273 |
| `ui/theme/fonts.rs` | 子控件树字体热替换：按槽位更新标准控件与分段控件的 `HFONT`。 | 74 |
| `ui/theme/tests.rs` | 主题表面角色判定与自绘控件圆角边角一致性单元测试。 | 74 |
| `ui/widgets.rs` | 自绘 `BS_OWNERDRAW` 控件子类化：将 Win32 按钮、开关、卡通贴纸按钮与纯文字链接渲染为对应风格并叠加 ClearType 文字。 | 257 |
| `ui/widgets/cartoon.rs` | 手绘卡通贴纸按钮离屏渲染：透明画布绘制后按 alpha 阈值硬切换色键，杜绝品红抗锯齿紫边。 | 109 |
| `ui/widgets/draw.rs` | 自绘 `BS_OWNERDRAW` 控件绘制逻辑：负责背板切片合成、帧绘制与 ClearType 文本/链接下划线叠加。 | 389 |
| `window.rs` | 宠物窗口：分层、置顶、不进任务栏、不抢焦点的无边框窗口，逐像素 alpha 经 UpdateLayeredWindow 上屏。 | 188 |
| `window/menu.rs` | 宠物窗口右键菜单弹出实现：优先使用自绘菜单，不可用时回退原生 Win32 弹出菜单。 | 79 |
| `window/ops.rs` | 分层窗口上屏、移动、穿透切换、鼠标捕获与 DIB 尺寸调整实现。 | 189 |
| `window/pump.rs` | 宠物窗口的 Win32 消息过程、高精度帧定时器、消息泵与线程本地收件箱。 | 262 |
| `window/pump/timer.rs` | 线程本地高精度可等待定时器封装与帧间隔挂起辅助。 | 79 |
| `window/sensors.rs` | 宠物窗口全局输入钩子、前台窗口监听与会话通知的线程本地生命周期管理。 | 74 |
| `window/surface.rs` | 宠物窗口的 Win32 窗口类注册、DIB 位图创建与 `Surface` trait 实现。 | 115 |

### whisker-render（132 个文件，28413 行）

> 路径前缀：`crates/whisker-render/src/`

| 文件 | 职责 | 行数 |
|---|---|---:|
| `lib.rs` | 渲染：把姿态与文字画成预乘 RGBA 像素。纯计算，不碰 OS，headless 与各平台共用。 | 20 |
| `bubble.rs` | 气泡：圆角对话框加一条指向猫的尾巴，里面排好文字。整块透明背景，画在猫的窗口里。 | 416 |
| `bubble/layout.rs` | 气泡排版：负责样式归一化、文本折行截断、交互档位尺寸测量与自适应字号挑选。 | 209 |
| `bubble/paint.rs` | 气泡主体轮廓、尾巴、互动箭头、提醒圆点、微边框皮肤与胶囊按钮的矢量绘制实现。 | 362 |
| `bubble/tests.rs` | 气泡档位解析、矩形命中与渲染回归测试。 | 327 |
| `canvas.rs` | Canvas：tiny-skia 的薄封装。统一线型、路径构造与裁剪，画法代码只管形状与颜色。 | 266 |
| `canvas/blit.rs` | 画布像素级覆写（覆盖率遮罩）与预乘位图贴图辅助方法。 | 101 |
| `canvas/geom.rs` | 常用矢量路径构造（椭圆、圆角矩形、圆角三角形）与支点几何变换。 | 77 |
| `canvas/shadow.rs` | 窗后遮挡与阴影渲染：处理像素矩形清零、淡暗剪影与「深体浅边」双层高对比轮廓。 | 258 |
| `canvas/shadow/tests.rs` | 窗后阴影样式、DPI 缩放外描边宽度与暗色剪影不变性单元测试。 | 71 |
| `canvas/tests.rs` | 矢量画布缩放、裁剪与路径描边的单元测试。 | 173 |
| `canvas/tests/shadow.rs` | 像素遮罩压暗与 `ShadowStyle::NeutralHalo`（1x/2x DPI 及端到端场景）的单元测试。 | 236 |
| `cat.rs` | 默认猫的程序化骨骼画法。坐标是 192×192 的逻辑画布，猫朝右，朝左时整体镜像。 | 311 |
| `cat/accessory.rs` | 纯向量程序化猫猫小配饰与季节头饰绘制（ID-63 / ID-90）：支持多槽位位掩码混搭（酒红蝴蝶结领结、暖冬针织围巾、夏日编织草帽、平安夜绒红圣诞帽、耳侧奶油金星光发夹与玳瑁圆框眼镜）。 | 545 |
| `cat/accessory/santa_hat.rs` | 平安夜绒红圣诞帽矢量绘制：奶油白蓬松帽檐、垂落丝绒红帽身与蓬松白毛球，随头部变换与镜像自然贴合。 | 176 |
| `cat/accessory/slots.rs` | 多槽位位掩码配饰数据模型（ID-90）：支持跨部位混搭、多槽位占件互斥与软遮挡默认项圈。 | 459 |
| `cat/body.rs` | 默认猫的躯干包络、关节四肢、肉垫与四节点尾巴绘制。 | 374 |
| `cat/body/paw.rs` | 默认猫爪尖细节绘制：奶油色白袜、趾缝线条与粉色掌心肉垫/小肉球。 | 118 |
| `cat/body/tail.rs` | 默认猫四节点蓬松尾巴与炸毛瓶刷尾的曲线采样与绘制。 | 84 |
| `cat/breed_tests.rs` | 品种毛色图鉴、体型视觉缩放与年龄成长外观的零裁切与像素可区分测试。 | 299 |
| `cat/breed_tests/turning_and_fx_tests.rs` | 转身渲染保持毛色体型、极值夹紧、惊吓风火轮配色与腾空零影子残留测试。 | 200 |
| `cat/coat.rs` | 品种毛色花纹绘制：为 8 种猫咪品种提供多类花纹与老年猫眉吻银霜细节。 | 208 |
| `cat/coat/head.rs` | 品种头部额纹、面罩、斑块与老年猫眉吻银霜绘制。 | 137 |
| `cat/expression_tests.rs` | 连续眉眼通道（`brow_press` / `brow_tilt` / `lower_lid`）渲染与零回归测试。 | 140 |
| `cat/fx.rs` | 默认猫的地面扬尘、项圈、晕眩漩涡眼/星环、连续张嘴、激光红点/扑击尘土、氛围情绪粒子、桌面微天气、晒太阳/抓板、肉垫爪印与暖绒猫窝微特效绘制。 | 208 |
| `cat/fx/ambient.rs` | 克制氛围情绪粒子原语：打盹漂浮 `Zzz`、开心小爱心与音符、深夜月牙星点与清晨暖金微光。 | 344 |
| `cat/fx/breeze_leaf.rs` | 午间微风飘叶矢量原语（ID-81）：以随正弦微风漂移旋转的橄榄鼠尾草色小叶、叶脉细线与轻盈淡风弧线呈现惬意午后微风。 | 217 |
| `cat/fx/celebration.rs` | 纪念日/里程碑轻庆祝彩屑特效原语（ID-88）：预乘 Alpha 安全、高 DPI 矢量绘制四色小彩屑与四角微星抛物弧线绽放效果。 | 219 |
| `cat/fx/dew_drop.rs` | 晨光叶尖晨露微光矢量原语（ID-81）：以柔嫩薄荷叶尖小弧、晶莹浅蓝白水滴、高光点与闪烁十字晨光微芒呈现清晨小憩气息。 | 228 |
| `cat/fx/dizzy.rs` | 默认猫晕眩状态的漩涡眼与头顶星环特效绘制。 | 176 |
| `cat/fx/dusk_cloud.rs` | 黄昏晚霞小云朵矢量原语（ID-81）：以柔杏桃粉与淡薰衣草双层叠云朵、顶部暖金晚霞边高光与轻缓水平漂移呼吸感营造傍晚陪伴氛围。 | 247 |
| `cat/fx/idle_theater.rs` | 趣味闲置微剧场视觉原语（ID-87）：预乘 Alpha 安全、高 DPI 矢量绘制打呼噜吹泡泡与盘旋小飞虫两款轻喜剧特效。 | 282 |
| `cat/fx/laser_dust.rs` | 激光红点光晕拖尾与扑击落地尘土的纯净矢量渲染原语（带防 NaN 守卫与离线单测）。 | 292 |
| `cat/fx/milestone_badge.rs` | 陪伴里程碑五档迷你徽章矢量原语（ID-78/ID-88）：纯几何与预乘 Alpha 安全，为初见至长久陪伴提供轮廓与配色均可区分的暖色徽章与微星点缀。 | 401 |
| `cat/fx/mood_spark.rs` | 四情绪拟猫声谱伴随微光原语（ID-89）：为问候、依恋、轻哼与俏皮四类声谱提供克制、预乘 Alpha 安全的几何微光动画。 | 385 |
| `cat/fx/morning_sun.rs` | 晨光早安小太阳微芒矢量原语（ID-81）：以地平线柔雾小弧、暖桃金半圆日轮与五道律动短光芒传递轻柔晨间问候。 | 205 |
| `cat/fx/mouth.rs` | 默认猫连续张嘴与卷舌绘制：柔和猫唇上沿、口腔、小虎牙与大哈欠卷舌。 | 167 |
| `cat/fx/nest.rs` | 桌面「暖绒猫窝小基地」分层视觉原语（ID-57）：暖燕麦奶油针织外圈后壁、内凹软垫与前缘包裹弧边、小鱼骨织唛，支持空窝与猫蜷睡压陷态。 | 356 |
| `cat/fx/night_lamp.rs` | 睡前晚安小台灯暖光矢量原语（ID-81）：以暖木底座、细灯杆、柔和奶黄灯罩与呼吸感暖橙光晕呈现安静的晚安灯火。 | 227 |
| `cat/fx/pawprints.rs` | 桌面「踩踩肉垫印」半透明淡出微特效原语（ID-59）：2–3 枚错落小猫肉垫爪印（圆润掌垫 + 4 枚小趾垫），支持暖粉/暖棕配色与错拍渐隐。 | 260 |
| `cat/fx/rest_cup.rs` | 休息提醒温水杯热气微图标矢量原语（ID-87）：以奶油白圆润陶瓷杯体、小杯柄、温茶水面高光与飘动热气曲线传递轻柔喝水休息提示。 | 222 |
| `cat/fx/ritual_fx.rs` | 照顾仪式感与馋嘴特效渲染原语（ID-88）：预乘 Alpha 安全、高 DPI 矢量绘制抖水甩毛水珠、擦身柔云与馋嘴微星三款轻盈微特效。 | 275 |
| `cat/fx/stretch_arc.rs` | 久坐舒展弧光微特效矢量原语（ID-87）：以左右对称的柔和薄荷奶油双弧线与两颗轻盈舒展微星随相位温和舒展并渐隐。 | 232 |
| `cat/fx/sunbath.rs` | 午后晒太阳暖光斑与猫抓板木屑微特效原语（ID-54）：地面/窗台椭圆暖金光斑、斜向微光尘与抓挠飞屑动线。 | 299 |
| `cat/fx/weather.rs` | 桌面微天气视觉层原语（ID-51）：斜角暖金光束 `Sunbeam`、纤细斜雨丝与水花涟漪 `Rain`、轻柔飘雪 `Snow` 与旋落秋叶 `Leaves`。 | 350 |
| `cat/fx/wind_down_glow.rs` | 午间小憩与晚安仪式柔光原语（ID-81）：以预乘 Alpha 安全的几何斜阳柔弧、奶白弯月与轻闪烁微星营造安静的歇息氛围。 | 316 |
| `cat/head.rs` | 默认猫的头部轮廓、双耳、捂眼肉垫、抹脸前爪与睡着符号绘制。 | 229 |
| `cat/head/face.rs` | 默认猫的面部五官与表情绘制：三层猫眼、鼻头、情绪嘴型、粉色小舌头、腮红与胡须。 | 264 |
| `cat/head/face/lids.rs` | 连续眉眼通道渲染：毛色上眼睑压眉/倾斜遮盖、好奇挑眉弧线与毛色下眼睑上推。 | 110 |
| `cat/head/paws.rs` | 默认猫的捂眼双前爪与坐姿抹脸舔爪前臂绘制。 | 150 |
| `cat/look.rs` | 默认猫的逻辑画布常量、基础配色结构体 `Look` 与颜色辅助函数。 | 89 |
| `cat/panic.rs` | 惊恐炸毛剪影的背/腹/头顶毛刺、狂奔风火轮残影与惊呼面部特效绘制。 | 274 |
| `cat/sanitize.rs` | 骨骼姿态有限值与合理区间收拢，防止非有限值或越界参数污染绘制路径。 | 85 |
| `cat/tests.rs` | 默认猫画法的单元测试。 | 6 |
| `cat/tests/pose.rs` | 默认猫基础姿态、左右镜像、视线跟随与非有限数兜底单元测试。 | 222 |
| `cat/tests/pose/turn.rs` | 默认猫错峰转身连续性与跨零视线锁定单元测试。 | 115 |
| `cat/tests/scenes.rs` | 默认猫晕眩特效、坐姿动作、惊吓剪影、退场主题与互动道具边界单元测试。 | 253 |
| `cat/turn.rs` | 连续 2.5D 错峰转身渲染：在头/躯干/尾偏航过渡期间以正面饱满轮廓衔接左右镜像稳态，避免过零瞬切。 | 244 |
| `cat/turn/geom.rs` | 2.5D 错峰转身渲染的状态计算、躯干与四肢投影、耳廓对齐及几何插值辅助。 | 228 |
| `cat/turn/geom/ear.rs` | 2.5D 转身耳廓四边形表示：支持由耳廓规格构造、镜像、插值、枢轴与路径生成。 | 92 |
| `cat/turn/head.rs` | 转身过渡期间的头部、双耳、花纹与五官连续投影绘制。 | 114 |
| `frame.rs` | Frame：一块预乘 alpha 的 RGBA 像素，内核与平台层之间搬运画面的唯一格式。 | 193 |
| `frame/tests.rs` | Frame 单元测试：BGRA 交换、命中测试、包围盒、裁切诊断与预乘 PNG 往返编码。 | 166 |
| `look.rs` | 配色包：把 mod 用 `voocat.look` 交来的一张表合进猫的配色。 | 273 |
| `look/breeds.rs` | 按 `Breed` 品种提供专属手绘毛色预设与花纹模式表。 | 105 |
| `props.rs` | 开箱道具的画法：包裹与寄出便签、铭牌、天线星芒与信号波纹。 | 239 |
| `props/details.rs` | 开箱包裹的落地扬尘、红色爪印与猫星寄出便签细节绘制。 | 99 |
| `props/helpers.rs` | 开箱道具共用基础几何、颜色混合辅助与包裹状态参数。 | 102 |
| `props/signal.rs` | 第四幕呼叫喵星的天线发光四角星与同心圆信号波纹画法。 | 125 |
| `props/tag.rs` | 鱼形铭牌直接刻字、落字砸入金色碎屑、退格金属屑与可闪动输入光标绘制（确定性参数驱动，无 OS 依赖）。 | 233 |
| `props/tag/fx.rs` | 鱼形铭牌的输入光标、落字金色火花碎屑与退格金属屑特效绘制。 | 98 |
| `props/tag/tests.rs` | 鱼形铭牌光标闪动、凹槽定位与混合字符边界单元测试。 | 83 |
| `props/tests.rs` | 开箱道具画法的单元测试，覆盖包裹、寄出便签、铭牌、天线星芒与信号波纹。 | 184 |
| `props/tests/edges_and_act3.rs` | 道具非有限坐标回退、铭牌退格/压暗态与第三幕背景纸箱边界单元测试。 | 101 |
| `scene.rs` | 整窗合成：上面 96 给气泡，下面 192 是猫。窗口的像素就是这里画出来的。 | 515 |
| `scene/breathing_aura.rs` | 专注呼吸引导柔和光环原语（ID-76）：低饱和薄荷青/柔天蓝同心光晕与吸停呼停四阶段缓动。 | 181 |
| `scene/bubble.rs` | 整窗合成中的气泡排版、字号自适应、顶边定位与画布贴片辅助函数。 | 115 |
| `scene/christmas_tree.rs` | 平安夜迷你圣诞树场景叠层：三层叠翠树冠、暖木底座、树顶奶油金五角星、呼吸闪烁彩灯与系丝带小礼物盒。 | 442 |
| `scene/compose.rs` | 整窗合成核心绘制与安全区辅助：承载全量叠加槽位、外观风格与扩展前端叠层 `SceneOverlays` 的合成实现。 | 265 |
| `scene/desk_plant.rs` | 桌面绿植盆栽五阶段成长视觉原语（ID-79）：暖陶圆盆、深色花土、猫草嫩叶至盛开小花及浇水微光水珠。 | 583 |
| `scene/focus_guard.rs` | 专注站岗「小盾牌」角标渲染原语（ID-87）：预乘 Alpha 安全、高 DPI 矢量圆角盾牌、呼吸微光与极简对勾微纹。 | 232 |
| `scene/focus_ring.rs` | 番茄钟极简进度光环角标原语（ID-80）：低干扰安全角落细圆环底轨、圆头进度弧与极简中心微点。 | 167 |
| `scene/highlight_card.rs` | 今日陪伴高光贴纸卡原语（ID-82）：输出 384×416 透明圆角暖杏奶白留念卡，上方居中展示猫咪与配饰，底部展示脱敏专注/猫步/心情徽章。 | 570 |
| `scene/layers.rs` | 整窗合成的序列帧替换叠加层与窗口局部遮挡（隐藏、暗影）应用辅助。 | 72 |
| `scene/overlays.rs` | 整窗合成叠加层参数定义：序列帧、激光、氛围、毛线球、微天气、肉垫爪印、暖绒猫窝、小水碗与外观风格。 | 137 |
| `scene/pomodoro_capsule.rs` | 番茄钟「极简读数胶囊」渲染原语：圆角半透明毛玻璃感胶囊、阶段弧点指示、零字体依赖向量 `MM:SS` 数字与底部进度微条。 | 528 |
| `scene/tests.rs` | 整窗合成与遮挡阴影的单元测试。 | 314 |
| `scene/tests/bubble.rs` | 整窗场景下三档气泡与确认/延后双按钮命中区的单元测试。 | 157 |
| `scene/tests/occluder.rs` | 窗口遮挡（隐藏、暗影与中性轮廓晕）与气泡层合成顺序的单元测试。 | 100 |
| `scene/water_bowl.rs` | 桌面小水碗视觉原语（ID-68）：陶瓷碗身、清透水面同心涟漪、舔水轻溅水珠与称赞星光微粒。 | 370 |
| `sprite_pack.rs` | PNG 序列帧形象包渲染：按行为键映射横向条带，支持帧率驱动相位、DPI 最近邻放大、脚底贴地对齐、水平镜像与安全预乘合成。 | 244 |
| `sprite_pack/blit.rs` | 序列帧条带的最近邻缩放、水平镜像、脚底基线对齐与预乘 alpha 合成。 | 94 |
| `sprite_pack/pack.rs` | 按行为键索引的序列帧形象包容器及其相位查询、合成入口。 | 92 |
| `sprite_pack/png.rs` | 序列帧形象包 PNG 文件头预检与像素尺寸、内存边界校验。 | 52 |
| `sprite_pack/tests.rs` | PNG 序列帧形象包的单元测试（切片、镜像、缩放基线与场景回退）。 | 202 |
| `sprite_pack/tests/asset_v2.rs` | `pixel-cat-v2` 样例资产渲染回归：验证 16×16 序列帧按 DPI 放大、贴地对齐与 4fps 切换。 | 99 |
| `sprite_pack/tests/png_bounds.rs` | PNG 序列帧 IHDR 预检、非有限相位与极端尺寸边界回归测试。 | 227 |
| `stage_prop.rs` | 统一舞台道具渲染器：按 `BehindCat` / `Mid` / `InFrontOfCat` 三层绘制日常道具、互动道具与开箱道具。 | 231 |
| `stage_prop/blanket.rs` | 踩奶软垫毛毯道具渲染：柔软折叠格纹毛毯、滚边缝线与随双爪按压实时下陷的凹痕。 | 110 |
| `stage_prop/depart_themes.rs` | 退出演出可选主题（猫窝 `DepartBed`、瓦楞纸箱 `DepartBox`）的分层手绘渲染。 | 230 |
| `stage_prop/door.rs` | 退出演出小木门道具渲染：外框与暖色门内景画在 `BehindCat`，门扇与右门框压在 `InFrontOfCat` 遮住裁切缝。 | 168 |
| `stage_prop/interactive.rs` | 互动道具扩展包（饭碗 `FoodBowl`、水碗 `WaterBowl`、毛线球 `YarnBall`、猫抓板 `ScratchPost`）的分层手绘渲染。 | 144 |
| `stage_prop/interactive/toys.rs` | 互动玩具道具（毛线球 `YarnBall`、猫抓板 `ScratchPost`）的分层手绘渲染。 | 157 |
| `stage_prop/keyboard.rs` | 敲键盘舞台道具：倾斜透视木质小桌沿与 4 排错位键帽机械键盘渲染。 | 152 |
| `stage_prop/keyboard/layout.rs` | 机械键盘透视四边形、键位布局表与拍击高亮配色辅助。 | 153 |
| `stage_prop/peek_box.rs` | 钻纸箱躲猫猫舞台道具（`PeekBox`）的双层手绘渲染：内腔后盖、前箱壁遮挡、箱口探爪与惊喜蹦出晃动。 | 332 |
| `stage_prop/treat.rs` | 零食投喂舞台道具（小鱼干 `TreatFish`、猫条 `TreatTube`）的双层手绘渲染。 | 211 |
| `stage_prop/yarn_roll.rs` | 可拨动滚动毛线球动态视觉原语（ID-49）：旋转毛线纹路、起伏拖尾、落地弹跳微压扁与拨动运动弧线。 | 361 |
| `sticker.rs` | 透明 PNG 萌态贴纸高清渲染器（ID-55）：以 2× 默认清晰度（384×384）、纯透明背景、柔和落地影与零气泡输出可直接分享的贴纸帧。 | 85 |
| `text.rs` | 文字：用系统字体把一段话排成行再栅格化。逐字符排版，中文够用，不做连写与复杂断词。 | 253 |
| `text/draw.rs` | 文字栅格化绘制：常规与合成加粗文本绘制、变换绘制及逐字形覆盖率采样。 | 196 |
| `text/tests.rs` | 文字排版、折行与栅格化边界的单元测试。 | 233 |
| `text/tests/wrap.rs` | 文本折行逻辑的单元测试：以假字宽验证中英文断行、标点避头与显式换行。 | 55 |
| `ui.rs` | Windows 专属 macOS 15 Sequoia 风格 UI 主题令牌与基础几何类型（仅 Windows 与单测编译，不随 macOS 产物链接）。 | 198 |
| `ui/controls.rs` | macOS 15 风格控件外观渲染：按钮、开关、紧凑复选框、分段控件、面板背景与 Sheet 对话框底板。 | 248 |
| `ui/controls/dropdown.rs` | macOS 15 风格自绘下拉选择框（Pop-Up Button）底板与右侧双箭头徽章渲染。 | 122 |
| `ui/controls/panel.rs` | 面板与磨砂浮窗底板渲染：窗口分组卡片背景、模糊背板合成与现代输入浮窗底板。 | 210 |
| `ui/controls/segmented.rs` | macOS 15 风格分段控件底板渲染：凹槽轨道、悬浮选中胶囊与细竖分隔线。 | 110 |
| `ui/controls/slider.rs` | macOS 15 风格自定义滑块控件（`VooCatSlider`）矢量底板渲染：圆角轨道、已选高亮填充、可选默认刻度线与悬浮圆形把手。 | 184 |
| `ui/controls/toggles.rs` | macOS 15 风格开关与紧凑复选框控件底板渲染。 | 127 |
| `ui/geometry.rs` | Sequoia UI 基础几何描述类型、颜色转换与像素缩放辅助。 | 111 |
| `ui/menu.rs` | macOS 15 风格自绘弹出菜单：排版、命中测试、屏幕工作区防溢出定位与逐像素 alpha 渲染。 | 308 |
| `ui/menu/backdrop.rs` | 弹出菜单高斯模糊背板：两趟可分离高斯模糊与降采样/双线性上采样。 | 143 |
| `ui/menu/render.rs` | macOS 15 风格弹出菜单逐像素渲染：镂空投影、磨砂背板、分隔线、胶囊选中态与文本绘制。 | 183 |
| `ui/menu/text_fit.rs` | 弹出菜单单行标签清洗与省略号二分裁切辅助。 | 51 |
| `ui/menu/types.rs` | 弹出菜单外观参数 `MenuStyle`、菜单项结构 `MenuItem`、一级列表解析 `parse_items` 与二级树解析 `parse_menu_tree`。 | 157 |
| `ui/presets.rs` | 全局 UI 主题预设枚举与内置扩展配色表（跟随系统、纯净浅色、炭灰深色、暖纸奶油、深夜柔蓝）。 | 563 |
| `ui/primitives.rs` | macOS 15 风格 UI 基础矢量图元：柔和多层投影、外扩镂空投影、分组卡片、细分隔线、输入框描边与勾选符号。 | 251 |
| `ui/tests.rs` | Windows 专属 UI 主题、控件渲染与弹出菜单排版单元测试（可在 macOS 离线执行）。 | 6 |
| `ui/tests/controls.rs` | UI 主题配色、控件尺寸渲染、字体加载隔离与投影基元边界单元测试。 | 232 |
| `ui/tests/menu.rs` | 弹出菜单排版、命中测试、工作区定位与高斯模糊背板单元测试。 | 268 |
| `ui/tests/menu/render.rs` | 弹出菜单高斯模糊背板裁剪、禁用项绘制与超长标签截断回归测试。 | 161 |

### xtask（22 个文件，3731 行）

> 路径前缀：`crates/xtask/src/`

| 文件 | 职责 | 行数 |
|---|---|---:|
| `main.rs` | 仓库工具：生成并校验 `docs/FILE_INDEX.md` 索引、执行架构红线静态校验与渲染视觉回归快照对比。 | 133 |
| `index.rs` | 文件索引生成与校验：扫描 `crates/*/src` 与内置资源目录，原子更新或比对 `docs/FILE_INDEX.md`。 | 217 |
| `index/helpers.rs` | 文件索引参数解析、首行文档校验、表格转义与模块树排序键辅助。 | 80 |
| `lint.rs` | 架构红线与文档引用静态校验：检查零外部依赖、内核纯度、分层方向、文档路径、子模块导航与路线图状态词。 | 175 |
| `lint/deps.rs` | Cargo.toml 依赖节解析、零外部依赖红线与 voocat 禁用 tiny-skia 校验。 | 113 |
| `lint/docs.rs` | 文档引用完整性校验：检查 Markdown 行内反引号中的路径、花括号展开与 `.rs::symbol` 符号存在性。 | 237 |
| `lint/layout.rs` | 静态校验：非测试源码子模块导航注释完整性与 `docs/ROADMAP.md` 状态词白名单检查。 | 141 |
| `lint/scan.rs` | Rust 源码轻量词法裁剪：去除注释与字符串内容、跳过 `#[cfg(test)]` 项并提取 `crate::` 顶层引用。 | 220 |
| `lint/scan/crate_refs.rs` | 从非测试 Rust 代码行中提取 `crate::` 顶层模块引用的辅助解析器。 | 100 |
| `lint/tests.rs` | `xtask lint` 静态红线校验单元测试：覆盖全部 7 项规则的通过/拦截分支与词法边界。 | 254 |
| `render.rs` | `docs/FILE_INDEX.md` Markdown 索引渲染（内置资源采集与摘要提取见 `render/assets.rs`）。 | 99 |
| `render/assets.rs` | 内置资源文件（Lua / TOML / JSON）采集与一句话摘要提取。 | 190 |
| `snapshots.rs` | 渲染视觉回归快照：批量调用 `voocat render` 生成代表性姿态帧，与基线 PNG 逐像素对比并输出差异掩码。 | 220 |
| `snapshots/cases.rs` | 渲染视觉回归快照清单：覆盖基础站/坐/卧、R9e、R9f、头晕、气泡与探头裁剪等代表性帧。 | 398 |
| `snapshots/compare.rs` | 视觉回归快照逐张对比与差异掩码输出。 | 128 |
| `snapshots/diff.rs` | 渲染快照逐像素差异统计、阈值判定与高亮差异掩码图生成。 | 110 |
| `snapshots/png.rs` | 纯标准库 8 位 PNG 解码器（支持 RFC 1951 DEFLATE 解压与多种色彩类型还原）。 | 160 |
| `snapshots/png/codec.rs` | PNG 无损存储块编码、行滤波还原与 CRC32 校验辅助。 | 126 |
| `snapshots/png/deflate.rs` | 纯标准库 RFC 1951 DEFLATE 解压、zlib 解包与 Adler32 校验辅助。 | 181 |
| `snapshots/png/deflate/huffman.rs` | RFC 1951 Huffman 树构建、解码以及固定与动态码表读取。 | 114 |
| `snapshots/tests.rs` | `xtask snapshots` 离线确定性单元测试：覆盖 PNG 编解码、像素差异判定、掩码生成与 CLI 参数校验。 | 152 |
| `tests.rs` | 仓库工具 `xtask` 单元测试：首行校验、模块树排序、资源摘要提取、转义、CRLF 拼接、符号链接跳过与参数解析。 | 183 |

## 内置资源与样例（16 个文件，410 行）

| 文件 | 说明 | 行数 |
|---|---|---:|
| `crates/voocat/builtin/default-lines/init.lua` | 默认台词。内核只说“现在想说什么类的话”，名字在 info.reason 里，话从这里挑。 | 208 |
| `crates/voocat/builtin/default-lines/mod.toml` | 猫的默认台词。内核决定什么时候想说话、想说的是哪一类，这里决定具体说哪一句 | 6 |
| `examples/mods/cozy-lines-v2/mod.toml` | 零 Lua 脚本的声明式 v2 示例扩展包，为常见互动与风味插曲叠加温暖克制的猫味台词 | 8 |
| `examples/mods/cozy-lines-v2/pools.toml` | TOML 配置 | 37 |
| `examples/mods/night-owl/init.lua` | 夜猫子：过了 23 点，每半小时催一次主人去睡。 | 15 |
| `examples/mods/night-owl/mod.toml` | 深夜每半小时催主人去睡，顺便自己伸个懒腰 | 10 |
| `examples/mods/pixel-cat-v2/mod.toml` | 零 Lua 脚本的声明式 PNG 序列帧示例包，演示 idle 2 帧横向条带与未覆盖行为自动回落矢量骨架 | 7 |
| `examples/mods/pixel-cat-v2/sprites.toml` | TOML 配置 | 8 |
| `examples/mods/polite-cat/init.lua` | 客气猫：三个常见用法。speech 钩子改写规则版的话，voocat.tool 给大模型加一项本事，voocat.persona 往人设里加一句。 | 24 |
| `examples/mods/polite-cat/mod.toml` | 把喝水提醒换成客客气气的说法，另给猫一个夸主人的本事 | 10 |
| `examples/mods/shadow-cat/init.lua` | 影子猫：一个配色包。只能改这八个颜色，形状还是那只猫。 | 13 |
| `examples/mods/shadow-cat/mod.toml` | 把橘猫换成一只蓝灰色的猫 | 6 |
| `examples/mods/summer-soda/init.lua` | 夏日橘汽水：鲜橘与苏打蓝绿眼配色包，顺带把早安、喝水与久坐提醒换成夏日语气。 | 23 |
| `examples/mods/summer-soda/mod.toml` | 把猫换成冰爽橘子汽水配色，并附上几句清爽的夏日提醒 | 6 |
| `examples/mods/winter-snow/init.lua` | 冬日雪猫：雪白冰蓝配色包，顺带把早安、喝水与久坐提醒换成冬日语气。 | 23 |
| `examples/mods/winter-snow/mod.toml` | 把猫换成冰蓝雪白配色，并附上几句暖乎乎的冬日问候 | 6 |
<!-- index:end -->
