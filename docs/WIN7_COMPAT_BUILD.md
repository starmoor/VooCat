# Windows 7 兼容性构建、TLS 根证书核查与 PE 导入表验收指南

> **适用范围**：VooCat 主线（`edition = "2024"`、`rust-version = "1.94"`，`rustc 1.94.1`）  
> **配套脚本**：`scripts/check-win7-imports.py`（零第三方依赖，直接解析 PE32/PE32+ 静态导入表）  
> **关联设计**：平台兼容路线图 §2.1(H1)、§2.2(S5)、§5

## 1. TLS 根证书核查结论（§2.2 S5）

对当前仓库 `Cargo.toml`、`Cargo.lock` 以及 `cargo tree -p ureq --target x86_64-pc-windows-gnu -e features --depth 2` 进行只读核查，结果如下：

| 核查项 | 当前仓库实际状态 | Win7 兼容性评估 |
| :--- | :--- | :--- |
| HTTP 客户端配置 | `Cargo.toml`：`ureq = { version = "3", features = ["rustls", "json"] }`（`whisker-llm` 与 `voocat` 共用） | 已绕开 Win7 过时的系统 Schannel（无需额外开启系统 TLS 1.2 注册表项） |
| 实际解析版本 | `ureq 3.6.0` → `rustls 0.23.49` + `rustls-webpki 0.103.17` + `rustls-pki-types 1.16.0` | 原生支持 TLS 1.2 / TLS 1.3 |
| 根证书来源 | **`webpki-roots 1.0.12`**（已直接编译内置 Mozilla CA 根证书包） | **不依赖** Windows 系统证书存储，不会因 Win7 系统根证书过期导致 HTTPS 握手失败 |
| 系统证书依赖 | `rustls-native-certs`、`rustls-platform-verifier`、`native-tls`、`schannel` **均未引入** | 零系统根证书依赖，无需在 `Cargo.toml` 额外切换 |
| 加密后端（`Cargo.lock`） | `rustls` 默认启用 `ring 0.17.14` / `aws-lc-rs 1.20.0`（纯用户态加密，不调用 Win10+ CNG 专属扩展） | 兼容 Win7（最终行为以真机 HTTPS 请求校验为准，待 Windows 真机复测） |

**结论与后续维护建议**：
- 当前 `ureq` 配置**无需修改 `Cargo.toml`**，已天然满足 Win7 免系统根证书更新要求；
- 若未来升级 `ureq` 或调整 features 时需要显式锁定内置根证书（防止默认 features 变更引入 `platform-verifier`），可在根 `Cargo.toml` 使用：
  ```toml
  ureq = { version = "3", default-features = false, features = ["rustls", "gzip", "json"] }
  ```
  并通过 `cargo tree -p ureq --target x86_64-pc-windows-gnu` 复核依赖树中仍为 `webpki-roots` 且无 `rustls-native-certs` / `rustls-platform-verifier`。
- 如需企业内网私有 CA 支持，应作为可选设置项按需引入，不可替换默认 `webpki-roots`。

## 2. 当前 PE 导入表实测扫描基线

使用 `python3 scripts/check-win7-imports.py <voocat.exe> --strict-std` 对当前 `x86_64-pc-windows-gnu` 构建产物（`PE32+`，共导入 `31` 个 DLL、`485` 个符号）实测扫描，精准识别出以下三类 Win7 阻塞项：

### 2.1 应用层阻塞项（`whisker-platform-win` 控制，Wave 1B 改造目标）

| 导入来源 | 符号 | 最低 OS | 改造方向 |
| :--- | :--- | :--- | :--- |
| `api-ms-win-shcore-scaling-l1-1-1.dll`（`shcore.dll` API Set） | `GetDpiForMonitor` | Win8.1 | 改为 `LoadLibraryW`/`GetProcAddress` 延迟解析，Win7 回退 `GetDeviceCaps` |
| `USER32.dll` | `AdjustWindowRectExForDpi` | Win10 1607 | 延迟解析，Win7 回退 `AdjustWindowRectEx` |
| `USER32.dll` | `GetDpiForWindow` | Win10 1607 | 延迟解析，Win7 回退 `GetDeviceCaps` |
| `USER32.dll` | `SetProcessDpiAwarenessContext` | Win10 1703 | 延迟解析，降级链 `SetProcessDpiAwarenessContext` → `SetProcessDpiAwareness` → `SetProcessDPIAware` |

### 2.2 Rust 1.94 `std` 层 Win8/10+ 阻塞项（需 Thunk 链接适配）

| 导入来源 | 符号 | 最低 OS | 说明 |
| :--- | :--- | :--- | :--- |
| `api-ms-win-core-synch-l1-2-0.dll` | `WaitOnAddress`、`WakeByAddressSingle`、`WakeByAddressAll` | Win8 | Rust `std::sync`（futex/parking）静态导入 |
| `bcryptprimitives.dll` | `ProcessPrng` | Win10 | Rust `std` 随机种子初始化静态导入 |
| `KERNEL32.dll` | `GetSystemTimePreciseAsFileTime` | Win8 | Rust `std::time::SystemTime` 静态导入 |

### 2.3 附带发现的运行时 / 绑定层注意点

- **`combase.dll!CoTaskMemFree`**：由 `windows 0.101` 的 `Win32_System_Com::CoTaskMemFree` 引入（在 `ui/file_dialog.rs` 与 `settings_dialog/handlers/data_dir.rs` 调用）。`combase.dll` 始于 Win8，Win7 中 `CoTaskMemFree` 位于 `ole32.dll`（已链接）。可通过 `YY-Thunks` 自动转发，或在应用层改为绑定 `ole32.dll!CoTaskMemFree`。
- **`api-ms-win-crt-*.dll`（UCRT）**：`x86_64-pc-windows-gnu`（MinGW-w64 UCRT）与动态 CRT MSVC 构建均依赖 Universal C Runtime。Win7 SP1 需已安装 **KB2999226** 补丁；MSVC 发布变体可通过 `-C target-feature=+crt-static` 将 CRT 静态链接进可执行文件以彻底消除 UCRT 依赖。

## 3. Rust 1.94 的 Win7 发布链接方案（§2.1 H1）

主线保持 Rust 1.94（`edition = "2024"`）不降级，日常 Win10/11 主力包维持现有构建链路不变；Win7 发布变体采用 **Thunk 静态链接** 补齐 `std` 与绑定层的 Win8/10+ 符号，不修改主线源码。

### 3.1 两条目标工具链路径对比

| 维度 | 方案 A：`x86_64-pc-windows-msvc` + `YY-Thunks`（推荐用于正式 Win7 发布） | 方案 B：`x86_64-pc-windows-gnu` + `win7-thunk` / 自定义 `.lib`（macOS 交叉编译验证） |
| :--- | :--- | :--- |
| 运行环境 | Windows 构建机 / GitHub Actions `windows-latest` | macOS / Linux 交叉编译机（当前 `scripts/dev.sh package` 路径） |
| Thunk 覆盖度 | **最完整**：官方 `YY-Thunks_for_Win7.obj` 一次性覆盖 `WaitOnAddress`、`WakeByAddress*`、`GetSystemTimePreciseAsFileTime`、`ProcessPrng`、`combase!CoTaskMemFree` 等全部符号 | 需维护 MinGW 兼容的 COFF thunk 静态库（或 `thunk-rs` / `yy-thunks-rs` 包装），并额外注意 UCRT 依赖（Win7 需 KB2999226） |
| CRT 静态链接 | 原生支持 `-C target-feature=+crt-static`，零 `api-ms-win-crt-*.dll` 外部依赖 | MinGW UCRT 难以完全去 UCRT，建议发布说明注明需 Win7 SP1 + KB2999226 |
| 子系统版本 | 链接器显式指定 `/SUBSYSTEM:WINDOWS,6.01` | 链接器指定 `-Wl,--subsystem,windows:6.01` |
| 维护成本 | 低（CI 单步注入 `RUSTFLAGS`，不污染 `Cargo.toml`） | 中（需随 Rust 版本升级复核 MinGW import library 符号） |

### 3.2 推荐发布构建命令（MSVC + `YY-Thunks`）

在 Windows 构建机或 CI（`windows-latest`）准备好 `YY-Thunks`（`objs/x64/YY_Thunks_for_Win7.obj`）后，通过环境变量注入链接参数，无需改动 `Cargo.toml`：

```powershell
$env:RUSTFLAGS = @(
  "-C target-feature=+crt-static"
  "-C link-arg=C:\tools\YY-Thunks\objs\x64\YY_Thunks_for_Win7.obj"
  "-C link-arg=/SUBSYSTEM:WINDOWS,6.01"
) -join " "

cargo build --release --target x86_64-pc-windows-msvc -p voocat
python3 scripts/check-win7-imports.py target/x86_64-pc-windows-msvc/release/voocat.exe --strict-std
```

> 若采用 `x86_64-pc-windows-gnu` 交叉构建做 Win7 实验包，可通过 `build.rs` 或 `RUSTFLAGS="-C link-arg=<path-to-win7-thunk.a> -C link-arg=-Wl,--subsystem,windows:6.01"` 注入兼容符号，并同样用 `--strict-std` 验收。

## 4. 本地与 CI 自动化验收方式

`scripts/check-win7-imports.py` 仅使用 Python 3 标准库，直接解析 PE32/PE32+ Import Directory Table，无需安装 `dumpbin` 或 `objdump`：

1. **常规 PR / 主线门禁（应用层禁令验收）**：
   ```bash
   python3 scripts/check-win7-imports.py dist/voocat.exe
   ```
   - 校验应用层不再静态导入 `shcore.dll`、`api-ms-win-shcore-scaling-l1-1-1.dll`，以及 `SetProcessDpiAwarenessContext`、`SetProcessDpiAwareness`、`AdjustWindowRectExForDpi`、`GetDpiForWindow`、`GetDpiForMonitor`；
   - Wave 1B 合入后，该命令应返回退出码 `0`。
2. **Win7 发布变体门禁（含 `std` 与 Win8+ 运行时严格验收）**：
   ```bash
   python3 scripts/check-win7-imports.py <win7-voocat.exe> --strict-std
   ```
   - 在应用层禁令基础上，额外拦截 `bcryptprimitives.dll`、`api-ms-win-core-synch-l1-2-0.dll`、`combase.dll` 以及 `ProcessPrng`、`GetSystemTimePreciseAsFileTime`、`WaitOnAddress`、`WakeByAddressSingle`、`WakeByAddressAll`；
   - 仅当应用层与 `std` 层均零命中时返回退出码 `0`。

## 5. 真机验证状态

- PE 静态导入表解析、`ureq`/`webpki-roots` 依赖树核查与 `--strict-std` 检出逻辑已完成本地实测；
- Windows 7 SP1（含 Aero 开启与 Classic 主题关闭 Aero 两种环境）上的实际启动、TLS 1.2/1.3 HTTPS 连通性、托盘交互与自绘主题卡片渲染：**待 Windows 真机复测**。
