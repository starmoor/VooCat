# VooCat 项目入口，给 AI 读

> 动手前按顺序读：本文件、`docs/ROADMAP.md` 的状态表、`ARCHITECTURE.md`。要操作 Windows 目标机，先读 `~/MyProjects/WINDOWS.md`。

## 项目目的

常驻桌面的宠物引擎，第一个形象是猫。感知电脑、记得主人、有自己的数值与行为，大模型让它超出脚本，mod 让用户扩展。完整定义在 `docs/PRODUCT.md`，技术选型的理由在 `docs/DECISIONS.md`。

## 命令

所有远程操作只走 `scripts/dev.sh`，不要手拼 ssh 或 scp：

```sh
scripts/dev.sh check                  # 格式、clippy、测试、索引一致性，只动 Mac
scripts/dev.sh verify                 # 交叉编译、推送、在 Windows 上跑 selftest
scripts/dev.sh run <args>             # 在 Windows 上执行 voocat.exe <args>
scripts/dev.sh launch <id> [-- run 参数...]   # 经计划任务把实例投到交互会话
scripts/dev.sh kill <id>              # 让实例退出并注销计划任务
scripts/dev.sh out <id>               # 取回实例的 JSON 行日志
scripts/dev.sh shot <id> <本地路径>    # 取回实例周围的屏幕截图
scripts/dev.sh probe move|drag ...    # 往交互会话注入光标移动或拖动
scripts/dev.sh ps <file.ps1>          # 校验后把 PowerShell 脚本送到 Windows 执行
scripts/dev.sh pull <remote> <local>
```

`cargo run -p xtask -- index` 重新生成 `ARCHITECTURE.md` 的文件索引。新增源文件或改首行职责后必须跑，否则 `check` 会红。

## 每轮流程

1. 读状态表和要改的模块，认领一轮。状态只能是未开始、进行中、完成、已复审。
2. 开发。一个逻辑改动一次 commit。
3. 改了文件结构就跑 `cargo run -p xtask -- index`，`scripts/dev.sh check` 必须绿。check 没绿不要 commit。
4. 起子代理做代码审查，协议见下节。修完再 commit。
5. 在 `docs/ROADMAP.md` 写状态与验收记录。验收记录只写实测到的，没实测的写未实测。

累计三到四轮后追加一次全量复审，把已完成代码当陌生代码重读。

## 审查协议

把这一节原样交给审查子代理。

- 从事件入口顺着数据流走一遍。不信注释，信代码；发现注释与代码不符就改注释。
- 重点找：被吞掉的错误、线程间共享状态没同步、缺超时、可能死循环或无界增长、`MonoMs` 与 `UnixMs` 混用、路径拼接没校验、Windows API 返回值没检查、资源没释放。
- 发现问题直接修。修完跑 `scripts/dev.sh check`，必须绿。
- 不改行为语义，不删未实测标注，不做范围外的重构。
- 回报三部分：按严重度列发现与修法；没修的留观项及原因；改过的文件列表。

## 编码规范

- 每个源文件首行是 `//! 一句话职责`。文件 300 到 700 行，超了按职责拆。
- 注释写为什么和不显然的约束，不写代码自己说得出的事。
- 错误不吞。要么向上传，要么记日志后明确降级。
- 退出码：0 成功，1 运行失败，2 用法错误，3 同 id 的实例已在跑，4 找不到运行中的实例。机器可读输出用 `--json`，此时 stdout 只有一行 JSON。
- 内核不碰 OS。新增能力先想它属于 Event 还是 Effect，再想放哪个 crate。
- crate 前缀 `whisker-`，产品名 `voocat` 只出现在可执行文件、展示名和数据目录。

## 远程操作红线

- 只碰已知端口，不扫端口。
- PowerShell 脚本只能写 ASCII，首行设 UTF-8 输出编码，走 `scripts/dev.sh ps`。
- SSH 落在 session 0，带窗口的实例用 `scripts/dev.sh launch` 投到交互会话，再用 `run status`、`run frame`、`run sim-*` 从 SSH 这边验证。交互会话可能是断开连接的 RDP 会话，真实鼠标输入验不了，看到光标查询报拒绝访问就是这个原因，不是 bug。细节见 `ARCHITECTURE.md` 第 6 节。
- Mac 上取回的输出含中文时，管道里的 `sed` 要加 `LC_ALL=C`，否则报非法字节序列。
- 用户限定尝试次数时严格照做，不自行重试。
