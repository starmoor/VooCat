# VooCat

会感知、有记忆、可扩展的轻量桌面宠物。纯 Rust 与原生 Win32 实现，不嵌入 WebView、不监听本地 TCP 端口，单文件便携运行。

## 核心能力

- **轻量桌面绘制**：分层置顶透明窗口、程序化矢量猫、逐像素点击穿透、分段视线跟随、输密码自动捂眼、窗口地形跳跃与窗后探头。
- **感知与记录**：前台应用分类、空闲与锁屏感知、多实例传感器中枢自动选举与每日使用汇总。
- **行为与记忆**：饥饿/口渴/疲劳/体重/开心/健康/肌肉量七项数值模型、本地档案持久化、手动定时提醒、可选大模型对话与工具调用。
- **安全 Mod 沙箱**：嵌入式 Lua 5.4 沙箱，支持配色包、台词钩子、自定义工具、定时任务与 zip 导入导出。
- **系统集成与加固**：原生 Win32 设置面板、系统托盘图标、开机自启、多实例同行互动、崩溃脱敏报告与启动自动清理过期日志。

## Windows 实测性能基线

以下数字于 2026-12-15 在 Windows 11 宿主机（16 逻辑核、x86_64、大模型未配置）上使用 release 构建产物 `voocat.exe` 实测得到：

| 指标 | 实测结果 | 说明 |
|---|---|---|
| 单文件体积 | `6.47 MiB`（`6,785,536` 字节） | `x86_64-pc-windows-gnu`，LTO thin + strip |
| 空闲 CPU（全机） | `0.117%`（单核 `1.87%`） | 交互会话实例 `cat-1`，10.025 秒采样累计 `0.1875 s` |
| 运行实例内存（含 4 个 Mod，1.5x DPI） | 工作集 `21.5 MiB` / 私有 `5.55 MiB` | `22,564,864` / `5,820,416` 字节，含窗口、UIA 与 Lua 沙箱 |
| 无 Mod 历史基线（1.0x DPI，字体内存映射） | 工作集 `9.2 MB` / 私有 `2.1 MB` | 2026-12-15 字体改内存映射后测得 |
| Headless 自检内存 | 工作集 `5.83 MiB` / 私有 `1.23 MiB` | `voocat selftest --json` |
| 单帧渲染耗时（192×288，1.0x，含中文字体） | 平均 `1.318 ms`，P50 `1.403 ms`，P95 `1.801 ms`，最大 `2.326 ms` | `voocat bench --frames 120 --json` |
| 24 小时模拟长跑压测 | 86,400 步耗时 `42 ms`，私有内存增量 `0` 字节 | `voocat bench --hours 24 --json`，无 panic、队列与数值均有界 |

注：真机桌面连续运行 24 小时的墙钟稳定性尚未实测，目前以 `voocat bench --hours 24` 确定性 24 小时事件回放与 10 秒实机采样替代验证。

## 快速开始

在 Windows 上直接运行单个可执行文件即可：

```powershell
# 启动默认实例 cat-1
.\voocat.exe run

# 查询运行状态 / 优雅退出
.\voocat.exe status --json
.\voocat.exe stop

# 查看或修改设置（音量、静音、开机自启、大模型）
.\voocat.exe settings show --json
.\voocat.exe settings set --volume 80 --muted off --autostart off

# 多实例管理
.\voocat.exe instance list --json
.\voocat.exe instance start
.\voocat.exe instance stop --id cat-2

# 手动定时提醒
.\voocat.exe reminder add --text "喝口水" --every 45m --from 9:00 --to 18:00
.\voocat.exe reminder list

# Mod 管理
.\voocat.exe mod list
.\voocat.exe mod import .\my-mod.zip

# 自检与性能基准
.\voocat.exe selftest --json
.\voocat.exe bench --hours 24 --frames 120 --json
```

数据默认存放在 `%APPDATA%\VooCat`，也可通过环境变量 `VOOCAT_HOME` 指定便携目录。发生未捕获崩溃时，脱敏报告会写入 `<数据根>/logs/crash-<时间戳>-<pid>-<序号>.log`；超过 30 天的日志与崩溃报告会在下次启动时自动清理。

## 开发、验证与打包

本项目在 macOS 上交叉编译为 Windows `x86_64-pc-windows-gnu` 目标，所有回路统一经 `scripts/dev.sh` 执行：

```bash
# 本地格式、双目标 clippy、单元测试、索引一致性与架构/文档红线检查
scripts/dev.sh check

# 交叉编译 Windows 发布版 dist/voocat.exe
scripts/dev.sh build

# 构建、推送到 Windows 测试机并跑 selftest
scripts/dev.sh verify

# 生成便携压缩包 dist/voocat-<版本>-windows-x86_64.zip 与 .sha256 校验文件
scripts/dev.sh package
```

## 文档导航

- [AGENTS.md](AGENTS.md)：项目入口、任务路由表、“改 A 必改 B”隐式耦合与开发/审查规范。
- [ARCHITECTURE.md](ARCHITECTURE.md)：分层架构、crate 边界、模块组织与关键运行契约。
- [docs/MODS.md](docs/MODS.md)：Lua 5.4 Mod 沙箱 API、配色包、台词钩子与打包规范。
- [docs/DECISIONS.md](docs/DECISIONS.md)：核心架构决策记录（ADR）。
