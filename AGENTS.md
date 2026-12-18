# VooCat 项目入口，给 AI 读

> 动手前先读本文件并用下方路由表定位，再按需跳读 `ARCHITECTURE.md` 对应章节（不必每次通读；完整源文件与内置资源/样例索引见 `docs/FILE_INDEX.md`）。认领轮次看 `docs/ROADMAP.md`（历史已复审轮次归档在 `docs/ROADMAP_ARCHIVE.md`），未排期创意与候选任务队列见 `docs/IDEAS.md`；操作 Windows 目标机先读 `~/MyProjects/WINDOWS.md`。

## 项目目的

常驻桌面的宠物引擎，第一个形象是猫。感知电脑、记得主人、有自己的数值与行为，大模型让它超出脚本，mod 让用户扩展。完整定义在 `docs/PRODUCT.md`，技术选型的理由在 `docs/DECISIONS.md`。

## 改什么去哪找（任务路由）

| 要改或查什么 | 先看哪些文件 | 最快定向验证 |
|---|---|---|
| 猫的外观、耳朵、脸、特效、变换 | `crates/whisker-render/src/cat.rs`、`canvas.rs`、`scene.rs`、`look.rs` | `cargo test -p whisker-render` |
| 2D 骨骼、IK、弹簧惯性、姿态字段 | `crates/whisker-core/src/rig.rs`、`rig/{ik,blender}.rs`、`pose.rs` | `cargo test -p whisker-core` |
| 行为状态机（18 种：含 `Held`/`Drop`/`Jump`/`Groom`/`Yawn`/`Peek`/`Knead`、`ChaseCursor`/`ChasePeer`） | `crates/whisker-core/src/behavior.rs`、`behavior/{types,spec,state,select,enter,step,gaze,physical,drop,jump,jump_exec,jump_arc,obstacle,pass,peek,poses,micro,micro_specs,micro_poses,modulate,wander,weights,geom,tests,spec_tests,micro_tests}.rs` | `cargo test -p whisker-core behavior` |
| 动作系统设计（R9b：`Held`/`Drop`/`MicroAction`） | `docs/ACTION_SYSTEM.md` | R9b 已实现（见 `behavior/` 与 `default-lines`） |
| 跳跃与窗口地形设计（R9c/R9d） | `docs/TERRAIN_AND_JUMP.md` | R9c 已实现、R9d 推进中（见 `terrain.rs`、`terrain/*.rs`、`behavior/{jump,jump_exec,jump_arc,obstacle,pass,peek}.rs`、`world/{terrain,support}.rs`） |
| 创意与候选任务队列 | `docs/IDEAS.md` | 纯文档（按需追加，不代表已排期） |
| 主状态机、帧率、地形与拖拽下落调度 | `crates/whisker-core/src/world.rs`、`world/{debug,events,helpers,pose,support,terrain,tick}.rs`、`terrain.rs`、`terrain/{arc,obstacle,path,query,types,tests}.rs`、`world/tests/{action,action_flavor,debug_edit,jump_route,ragdoll,terrain_jump,terrain_jump_edge,terrain_review,window_obstacle,window_pass,window_pass_dead_end}.rs`、`event.rs`、`effect.rs` | `cargo test -p whisker-core world` |
| 分段视线、输密码捂眼与偷瞄 | `crates/whisker-core/src/gaze.rs`、`gaze/{action,cover,tests}.rs` | `cargo test -p whisker-core gaze` |
| 数值、心思、提醒、感知与软件分类 | `crates/whisker-core/src/stats.rs`、`mind.rs`、`perceive.rs`、`apps.rs` | `cargo test -p whisker-core` |
| 首次开箱五幕、道具与输入浮窗 | `crates/whisker-core/src/onboard.rs`、`whisker-render/src/props.rs`、`voocat/src/onboard.rs`、`whisker-platform-win/src/onboard_input.rs`、`onboard_input/controls.rs` | `cargo test -p whisker-core onboard` |
| 大模型对话、工具、失败文案、记忆 | `crates/voocat/src/runtime/brain.rs`、`context.rs`、`llm_config.rs`、`llm_fail.rs`、`whisker-llm/src/` | `cargo test -p voocat --bin voocat brain` |
| mod 沙箱、钩子、打包、内置台词 | `crates/whisker-mod/src/`、`voocat/src/runtime/mods.rs`、`voocat/src/runtime/tests/flavor.rs`、`voocat/builtin/default-lines/` | `cargo test -p whisker-mod && cargo test -p voocat --bin voocat runtime::tests::flavor` |
| 运行时主循环、事件驱动与后台线程 | `crates/voocat/src/runtime/mod.rs`、`init.rs`、`driver.rs`、`driver/{brain_io,debug,layout,onboard,settings}.rs`、`helpers.rs`、`menu.rs`、`sensors.rs`、`status.rs`、`worker.rs`、`peers.rs`、`runtime/tests/{terrain,terrain_control,terrain_recheck}.rs` | `cargo test -p voocat --bin voocat runtime` |
| 控制管道与 `sim-*` 测试注入命令（含 `sim-windows`/`sim-jump`） | `crates/voocat/src/commands/control.rs`、`runtime/control.rs`、`control/{capture,parse}.rs`、`runtime/tests/terrain_control.rs`、`whisker-platform/src/framing.rs`、`whisker-platform-win/src/pipe.rs` | `cargo test -p whisker-platform && cargo test -p voocat --bin voocat cli::tests` |
| 命令行子命令与 headless 出图/压测 | `crates/voocat/src/cli.rs`、`cli/tests.rs`、`crates/voocat/src/commands/` | `cargo test -p voocat --bin voocat` |
| Windows 窗口、DPI/多屏、托盘、钩子 | `crates/whisker-platform-win/src/window.rs`、`window/{pump,surface}.rs`、`desktop.rs`、`monitors.rs`、`tray.rs`、`hooks.rs`、`platform.rs` | `cargo check --target x86_64-pc-windows-gnu -p voocat` |
| Win32 原生辅助窗（Per-Monitor DPI / `WM_DPICHANGED`） | `crates/whisker-platform-win/src/settings_dialog.rs`、`settings_dialog/{controls,handlers}.rs`、`debug_window.rs`、`debug_window/{handlers,layout,scroll}.rs`、`onboard_input.rs`、`onboard_input/controls.rs`、`chat_input.rs`、`chat_input/{create,layout,view}.rs` | `cargo check --target x86_64-pc-windows-gnu -p voocat` |
| 文件索引与架构红线校验 | `crates/xtask/src/{main,render,lint}.rs`、`lint/{docs,scan,tests}.rs`、`docs/FILE_INDEX.md` | `cargo run -p xtask -- index --check && cargo run -p xtask -- lint` |

## 改 A 必改 B（隐式耦合）

| 改动点 | 必须同步检查/更新 |
|---|---|
| `Behavior` 枚举 | `BEHAVIOR_COUNT`、`Behavior::ALL`、`Behavior::index`、`behavior/spec.rs` 的 `SPECS`、`behavior/{enter,step}.rs`、`behavior/poses.rs`、`behavior/gaze.rs::action_gaze_hint`、`voocat/src/runtime/context.rs::behavior_text` |
| `MicroId` 枚举 | `MICRO_COUNT`、`MicroId::ALL`、`MicroId::index`、`behavior/micro_specs.rs`、`behavior/micro_poses.rs` |
| `FlavorReason` 枚举 | `FLAVOR_COUNT`、`FlavorReason::ALL`、`FlavorReason::index`（含 `const _` 断言）、`voocat/builtin/default-lines/init.lua`、`context.rs::situation`、`mods.rs::reason_detail`（含单测列表）、`runtime/tests/flavor.rs`、`docs/MODS.md` |
| `Pose` 姿态角度与视线 | 旋转角一律用**度**（仅相位字段用弧度）；局部 `gaze_x` 须经 `behavior/geom.rs::local_to_pose_gaze_x` 对齐 `RigPose::from_pose` 镜像；新增落地材质/特效字段（如 `LandingSurface`）须同步 `pose.rs`、`rig.rs`、`rig/blender.rs`、`whisker-render/src/cat/fx.rs` 与 `commands/render.rs` |
| `PasswordFocus` 隐私门控 | `suppresses_password_cover`、`cover.set_password_focus`、`sync_password_cover`、`world/events.rs`（`Observe`/`PasswordFocus`/`Menu`/`Perform`）、`world/terrain.rs::request_jump`、`world/helpers.rs`（`step_actions`/`try_emit_flavor`）、`world/tick.rs`（朝向/注视/骨骼清零）、`world/pose.rs`、`driver.rs`（`can_show_flavor` 与 `Effect::Speak`） |
| 同 `mono` 事件顺序 | 先调 `World::note_mono(mono)` 同步单调时钟；入队顺序必须为 `Event::PasswordFocus` → `Event::WindowTracked` → `Event::Focus` → `Event::Windows` → `Event::Observe` → `Event::Tick`，确保隐私门控先于 `Speak`/`Flavor`、全屏与支撑判定先于 `mind.observe` 且不双倍步进 |
| `AppSettings` 新增字段 | `voocat/src/settings.rs::apply_patch` 必须先 `load(dirs)`（失败时沿用内存 `current`，`InvalidData` 先 `quarantine_broken`）保留 `SettingsPatch` 未覆盖的字段（如 `window_terrain`、`do_not_disturb`、`gaze_mode`），并在 `whisker-platform/src/settings.rs`、`whisker-platform-win/src/settings_dialog.rs`、`settings_dialog/{controls,handlers}.rs`、`cli.rs`（含全局 `--json` 防冲突）、`commands/settings.rs`、`runtime/init.rs`（启动初始化，注意 `do_not_disturb` 须在 `load_saved` 之后应用以锚定恢复位置）、`runtime/menu.rs`、`runtime/driver/settings.rs::apply_world_settings`、`runtime/status.rs`、`runtime/control.rs`（`ReloadSettings`）同步暴露 |
| 控制命令 / `sim-*` 增改 | `cli.rs`（`USAGE` 与 `dispatch`，避开全局 `--json`）↔ `commands/control.rs` ↔ `runtime/control/parse.rs` ↔ `runtime/control.rs` ↔ `cli/tests.rs` |
| 新增 `Platform` 实现（如 R10 macOS） | 凡 `visible_windows` 可能返回非空都必须覆写 `window_rect`，否则猫站窗顶 240ms 后会被误判窗口关闭掉落（见 `whisker-platform/src/platform.rs`） |

## 命令

所有远程操作只走 `scripts/dev.sh`，不要手拼 ssh 或 scp：

```sh
scripts/dev.sh check                          # 格式、双平台 clippy、全量测试、索引一致性与架构/文档红线，只动 Mac
scripts/dev.sh build [--debug]                # 交叉编译 Windows exe 到 dist/voocat.exe
scripts/dev.sh push                           # 先优雅停掉远端所有 voocat（强杀兜底并等解锁），再推送 exe
scripts/dev.sh deploy [--debug] [--launch [id]] # 一键 build + push（可选拉起实例，默认 cat-1）
scripts/dev.sh verify                         # build + push + 在 Windows 上跑 selftest
scripts/dev.sh package                        # 打便携发布包 dist/voocat-<版本>-windows-x86_64.zip 与 .sha256
scripts/dev.sh run <args>                     # 在 Windows 上执行 voocat.exe <args>
scripts/dev.sh launch <id> [-- run 参数...]   # 经计划任务把实例投到交互会话
scripts/dev.sh kill <id>                      # 让实例退出并注销计划任务
scripts/dev.sh out <id>                       # 取回实例的 JSON 行日志
scripts/dev.sh shot <id> <本地路径> [边距]     # 取回实例周围的屏幕截图
scripts/dev.sh probe move|drag ...            # 往交互会话注入光标移动或拖动
scripts/dev.sh ps <file.ps1>                  # 校验后把 PowerShell 脚本送到 Windows 执行
scripts/dev.sh pull <remote> <local>
scripts/dev.sh put <local> <remote>
```

`cargo run -p xtask -- index` 重新生成 `docs/FILE_INDEX.md`。**增删源文件、改首行职责或增减行数**，以及改动 `crates/voocat/builtin/`、`examples/` 下的 `.lua`/`.toml`/`.json` 后都要跑，否则 `check` 会红。`cargo run -p xtask -- lint` 执行 7 项静态红线校验（`whisker-core`/`xtask` 零外部依赖、`voocat` 禁用 `tiny-skia`、内核非测试 OS 白名单、内核分层方向、文档路径与 `<path>.rs::<symbol>` 存在性、多子模块 `//! 子模块导航` 同步、`docs/ROADMAP.md` 状态词白名单），已接入 `scripts/dev.sh check`。

### 本地与沙箱速查

- `voocat` 是纯二进制 crate，单跑测试写 `cargo test -p voocat --bin voocat`，不要写 `--lib`。
- 有 13 个默认测试绑定 `127.0.0.1:0` 本地回环端口：`voocat` 的 `runtime::tests::onboard::*`（4 项）、`runtime::tests::settings_dialog::instance_and_fetcher::*`（1 项）与 `whisker-llm` 的 `client::tests::loopback::*`（8 项；同文件另含 2 项 `#[ignore]` 远端联调测试）。离线沙箱里会报 `PermissionDenied`，需在允许本地网络时补跑确认。
- 搜索代码时限定 `crates/`、`docs/`、`scripts/`，不要全仓递归扫描 `target/`。
- Mac 交叉编译的 `x86_64-w64-mingw32-gcc` 与 `rg`（`dev.sh ps` 依赖）在 `/opt/homebrew/bin`。若运行在重置了 `HOME` 的沙箱里，需显式传入 `HOME`、`RUSTUP_HOME`、`CARGO_HOME` 与 `PATH`，避免 `cargo`、`git commit` 或 `ssh win` 找不到配置。

## 每轮流程

1. 读状态表和要改的模块，认领一轮。状态只能是未开始、进行中、完成、已复审。
2. 开发。一个逻辑改动一次 commit。
3. 改动涉及源文件、行数变化或 `crates/voocat/builtin/`、`examples/` 下的 `.lua`/`.toml`/`.json` 就跑 `cargo run -p xtask -- index`，`scripts/dev.sh check` 必须绿，没绿不要 commit。
4. 起子代理做代码审查，协议见下节。修完再 commit。
5. 在 `docs/ROADMAP.md` 写状态与验收记录。验收记录只写实测到的，没实测的写未实测。

累计三到四轮后追加一次全量复审，把已完成代码当陌生代码重读。

## 并行会话、Git 与构建纪律

- 多会话并行时，优先在主仓库同级的持久化 worktree（如 `~/MyProjects/VooCat-wt/<name>`）切分支作业，避免放在 `/tmp`（macOS 重启或清理临时目录可能丢失未提交改动），也不要整份复制仓库。通过 `CARGO_TARGET_DIR` 共享主仓库 `target/` 可省磁盘并免重复编依赖；若两会话需同时高频编译且不想等 Cargo 锁，再给该 worktree 留独立 `target/`。
- 未确认前不在共享工作区执行 `git add -A`、`git checkout`、`git stash` 或 `git reset`。提交一律按显式文件列表暂存。
- 每个 commit 必须可独立编译并通过对应校验，切勿只提交改动了一半的跨文件依赖（例如只提交引用了 `rig.rs` 的 `cat.rs`）。
- 耗时的构建任务（如 `scripts/dev.sh build`）交给后台子进程或子代理执行，主流程不阻塞空等。

## 审查协议

把这一节原样交给审查子代理（默认**只读审查**，不得修改文件，也不得执行提交、合并或切换分支；仅当调用方在单窗口模式下显式授权时才直接修复）。

- 从事件入口顺着数据流走一遍。不信注释，信代码；发现注释与代码不符时记录为问题（仅在获授权修复时直接改注释）。
- **正确性与健壮性**：重点找被吞掉的错误、线程间共享状态没同步、缺超时、可能死循环或无界增长、`MonoMs` 与 `UnixMs` 混用、路径拼接没校验、Windows API 返回值没检查、资源没释放。
- **结构与约束**：对照 `AGENTS.md` 的 `## 改 A 必改 B` 与 `## 编码规范` 检查隐式耦合是否遗漏、首行 `//! 职责描述` 与多子模块 `//! 子模块导航` 是否齐全、内核是否触碰 OS、是否残留开发期无需保留的旧兼容层，以及新增或改动的 `.rs` 文件是否超过 600 行（601–700 行记为拆分建议，超 700 行原则上须按职责拆）。
- **边界**：不改行为语义，不删未实测标注，不做范围外的重构；结构超标仅提出最小拆分建议，不顺手重排无关文件。
- **修复授权**：仅当调用方显式授权直接修复时才改代码，修完须跑通对应校验（全量用 `scripts/dev.sh check`），并附带改过的文件列表。
- **回报格式**：按 `P0`（阻断：崩溃、死循环、数据丢失、资源泄漏、并发竞争、隐私绕过、越界改动）、`P1`（原则上合前修：边界漏判、吞错、缺返回值检查、明显逻辑缺陷、缺关键单测、耦合遗漏、超 700 行）、`P2`（不阻断：命名润色、小幅重构、注释微调、601–700 行拆分建议）分级列出，每条包含 `文件路径:行号`、`触发场景/根因`、`最小修复建议`；末尾列出没修或未覆盖的留观项及原因。

## 编码规范

- 每个源文件首行是完整的一句话 `//! 职责描述`（不要以 `，`、`、`、`：`、`（` 结尾，免得索引表里截断成半句）；声明 `>= 2` 个非测试子模块的非 `lib.rs` 文件需在头部维护覆盖全部子模块的 `//! 子模块导航`（由 `xtask lint` 校验）。
- 文件控制在 300 到 600 行，超过 600 行按职责拆（`xtask index` 会对 601–700 行与超 700 行文件打印非阻断提醒；601–700 行在审查中记为建议拆分，超 700 行原则上须拆分，新增逻辑不要继续往超长单文件里堆砌）。
- 注释写为什么和不显然的约束，不写代码自己说得出的事。
- 角度与变换：旋转角一律用**度**（仅相位字段用弧度）；`tiny-skia` 的 `post_concat` 从左往右执行，子部位局部变换须先于 `base` 镜像（细节见 `ARCHITECTURE.md` §10）。
- 错误不吞。要么向上传，要么记日志后明确降级。7 个产物 crate 根部已启用 `#![cfg_attr(not(test), deny(clippy::unwrap_used))]`，生产代码禁止 `.unwrap()`（单元测试与 `xtask` 不受限）。
- 退出码：0 成功，1 运行失败，2 用法错误，3 同 id 的实例已在跑，4 找不到运行中的实例。机器可读输出用 `--json`，此时 stdout 只有一行 JSON。
- 内核不碰 OS。新增能力先想它属于 Event 还是 Effect，再想放哪个 crate。
- crate 前缀 `whisker-`，产品名 `voocat` 只出现在可执行文件、展示名和数据目录。
- **开发期不保留旧存档与旧 mod 兼容**：当前处于 1.0 前快速迭代期，调整配置、档案、状态存档或 mod 协议时直接采用最干净的新结构，不编写历史版本迁移垫片或废弃字段兼容层。
- **不向历史包袱与现有边界妥协**：模块边界与底层能力仍在演进中。若实现功能需要更强的底层原语或重构接口，直接升级底层并清理旧绕路，不要为了少改文件而在上层打补丁；多窗口并行时的越界登记与冲突协调遵循对应协作说明。
- **动作设计以真实猫行为写生为本**：避免把猫当成人做生硬拟人动作，新增姿态与微动作优先观察并提炼真实猫咪习性，再结合大头卡通比例做克制化表达。

## 远程操作红线

- 只碰已知端口，不扫端口。
- PowerShell 脚本只能写 ASCII，首行设 UTF-8 输出编码，每个顶层多行块后留空行，走 `scripts/dev.sh ps`。
- SSH 落在 session 0，带窗口的实例用 `scripts/dev.sh launch` 投到交互会话，再用 `run status`、`run frame`、`run sim-*` 从 SSH 这边验证。交互会话可能是断开连接的 RDP 会话：真实鼠标输入验不了，光标查询报拒绝访问是这个原因，不是 bug。细节见 `ARCHITECTURE.md` 第 10 节。
- Mac 上取回的输出含中文时，管道里的 `sed` 要加 `LC_ALL=C`，否则报非法字节序列。
- 用户限定尝试次数时严格照做，不自行重试。
