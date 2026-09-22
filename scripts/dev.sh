#!/usr/bin/env bash
# VooCat 开发回路：Mac 交叉编译，推到 Windows，经 SSH 执行。所有远程操作走这里，不手拼 ssh。
#
# 用法: scripts/dev.sh <命令>
#   check              格式、clippy、测试、索引一致性，只动 Mac
#   build [--debug]    交叉编译 Windows exe 到 dist/voocat.exe
#   push               停掉远端实例并推送 dist/voocat.exe
#   run <args...>      在 Windows 上执行 voocat.exe <args>
#   verify             build + push + selftest --json
#   launch <id> [-- run 参数...]
#                      经计划任务把实例投到交互会话。SSH 在 session 0，看不见桌面
#   kill <id>          让实例退出并注销计划任务
#   out <id>           取回实例的标准输出，是 JSON 行日志
#   shot <id> <本地路径> [边距]
#                      让交互会话里的实例截一张自己周围的屏幕并取回
#   probe move <x> <y> | probe drag <x> <y> <dx> <dy>
#                      往交互会话注入光标移动或一次左键拖动，配合 run status 验证交互
#   ps <file.ps1>      校验本地 PowerShell 脚本后经 stdin 送到 Windows 执行
#   pull <remote> <local>   取回文件
#   put <local> <remote>   把单个文件送到 Windows，比如配置与 mod 包
#   ssh <cmd...>       在 Windows 的 pwsh 里直接执行一行命令，不经校验，应急用
#
# 环境变量: FORCE=1 忽略 ps 脚本校验失败。SSH_TIMEOUT=秒 单次远程调用的上限，默认 60。

set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"

TARGET="x86_64-pc-windows-gnu"
HOST="win"
SSH_TIMEOUT="${SSH_TIMEOUT:-60}"
WIN_DIR_PS='C:\dev\VooCat'
WIN_DIR_SCP="C:/dev/VooCat"
EXE="dist/voocat.exe"
SHOT_DIR="$ROOT/dist/shots"

die() { echo "dev: $*" >&2; exit 1; }

# 限时跑一条命令，超时把它杀掉并返回 124，否则原样返回它的退出码。
# Windows 的 sshd 偶发在远端命令跑完后不收尾：那边的进程都没了，Mac 这边的 ssh 还在等。
# 2026-12-15 一天遇到两次，根因没查，所以每条远程调用都限时。
bounded() {
  local secs="$1"; shift
  perl -e '
    my ($secs, @cmd) = @ARGV;
    my $pid = fork;
    exit 127 unless defined $pid;
    if ($pid == 0) { exec @cmd or exit 127 }
    $SIG{ALRM} = sub { kill "KILL", $pid; exit 124 };
    alarm $secs;
    waitpid $pid, 0;
    exit(($? & 127) ? 128 + ($? & 127) : $? >> 8);
  ' "$secs" "$@"
}

remote() { bounded "$SSH_TIMEOUT" ssh "$HOST" "$@"; }
remote_copy() { bounded "$SSH_TIMEOUT" scp -q "$@"; }

# 给 pwsh 的单引号字面量：内部的 ' 写成 ''。
pw_quote() {
  local s="$1"
  s="${s//\'/\'\'}"
  printf "'%s'" "$s"
}

cmd_build() {
  local profile="release" out="release"
  # 内置 dev profile 的产物目录叫 debug，不叫 dev。
  if [ "${1:-}" = "--debug" ]; then profile="dev"; out="debug"; fi
  cargo build -q --profile "$profile" --target "$TARGET" -p voocat
  mkdir -p dist
  cp "target/$TARGET/$out/voocat.exe" "$EXE"
  echo "dev: built $EXE $(stat -f '%z' "$EXE") bytes"
}

cmd_push() {
  [ -f "$EXE" ] || cmd_build
  # 正在运行的 exe 不能被覆盖，先停默认 id 的实例；没在跑时 stop 返回 4 是正常的。
  cmd_run stop --id cat-1 >/dev/null 2>&1 || true
  remote "New-Item -ItemType Directory -Force $(pw_quote "$WIN_DIR_PS") | Out-Null" >/dev/null
  remote_copy "$EXE" "$HOST:$WIN_DIR_SCP/voocat.exe"
  echo "dev: pushed to $WIN_DIR_PS"
}

cmd_run() {
  local quoted=()
  local a
  for a in "$@"; do quoted+=("$(pw_quote "$a")"); done
  # pwsh 自己的退出码不跟原生命令走，必须显式 exit $LASTEXITCODE，否则 3、4 都到不了 Mac。
  local line="& $(pw_quote "$WIN_DIR_PS\\voocat.exe") ${quoted[*]:-}; exit \$LASTEXITCODE"
  # 只读命令在 ssh 没收尾时重试一次，无害。会改状态的命令不重试，免得做两遍。
  case "${1:-}" in
    status|selftest|usage|version|help|list|frame|shot)
      remote "$line" && return 0
      echo "dev: ssh 没在 ${SSH_TIMEOUT} 秒内收尾，重试一次只读命令 ${1:-}" >&2
      ;;
  esac
  remote "$line"
}

cmd_verify() {
  cmd_build
  cmd_push
  cmd_run selftest --json
}

# PowerShell 脚本发送前校验。已知坑来自 ~/MyProjects/WINDOWS.md。
ps_lint() {
  local f="$1" bad=0
  if rg -n '[^\x00-\x7F]' "$f" >/dev/null 2>&1; then
    echo "dev: 含非 ASCII 字符，stdin 脚本按 GBK 读会乱码。位置：" >&2
    rg -n '[^\x00-\x7F]' "$f" | head -5 >&2
    bad=1
  fi
  if [ "$(tail -c1 "$f" | od -An -tx1 | tr -d ' ')" != "0a" ]; then
    echo "dev: 文件末尾缺换行" >&2
    bad=1
  fi
  if ! head -1 "$f" | rg -q 'OutputEncoding'; then
    echo "dev: 首行应是 [Console]::OutputEncoding = [Text.Encoding]::UTF8，否则中文输出乱码" >&2
    bad=1
  fi
  # PowerShell 不分大小写，-Recurse 可以只写前几个字母，Remove-Item 还有 rm、ri、del、erase、rd、rmdir 这些别名。
  local danger='remove-item.*\s-(r|re|rec|recu|recur|recurse)\b|(^|[\s|;({}])(rm|ri|del|erase|rmdir|rd)\s[^|\r\n]*\s-(r|re|rec|recu|recur|recurse)\b|stop-computer|restart-computer|format-volume|set-executionpolicy|clear-disk|remove-partition'
  if rg -n -i "$danger" "$f" >/dev/null 2>&1; then
    echo "dev: 含高风险命令：" >&2
    rg -n -i "$danger" "$f" >&2
    bad=1
  fi
  # 粗配平：去掉 here-string、字符串字面量与注释后，花括号与圆括号数量要相等。
  # 字符串从左往右配对，碰到哪种引号就按哪种收尾，双引号串里的撇号才不会拆坏后面的单引号串。
  local strip="s/'[^']*'|\"[^\"]*\"//g"
  local stripped
  stripped="$(sed -E -e "/[^A-Za-z0-9_']@'[[:space:]]*\$/,/^'@/d" -e '/[^A-Za-z0-9_"]@"[[:space:]]*$/,/^"@/d' -e "$strip" -e 's/#.*$//' "$f")"
  local o c
  for pair in '{ }' '( )'; do
    set -- $pair
    o="$(printf '%s' "$stripped" | tr -cd "$1" | wc -c | tr -d ' ')"
    c="$(printf '%s' "$stripped" | tr -cd "$2" | wc -c | tr -d ' ')"
    if [ "$o" != "$c" ]; then
      echo "dev: $1 与 $2 数量不等，$o 对 $c" >&2
      bad=1
    fi
  done
  if [ "$bad" = 1 ] && [ "${FORCE:-0}" = 1 ]; then
    echo "dev: FORCE=1，忽略校验继续" >&2
    return 0
  fi
  return "$bad"
}

# stdin 模式下多行块后面要空一行，否则从那里起整段被静默丢弃且退出码为 0。自动补上再发。
ps_stdin_fix() {
  local fixed
  fixed="$(mktemp -t voocat-ps)"
  awk -f "$(dirname "$0")/ps_stdin_fix.awk" "$1" "$1" > "$fixed"
  printf '%s\n' "$fixed"
}

# 把本地脚本校验后送去执行。
send_script() {
  local f="$1"
  if ! ps_lint "$f"; then
    die "脚本未通过校验，修好再发；确认无害用 FORCE=1"
  fi
  f="$(ps_stdin_fix "$f")"
  remote 'pwsh -NoProfile -Command -' < "$f"
  local code=$?
  rm -f "$f"
  return "$code"
}

# 计划任务脚本只能写 ASCII，所以里面没有中文。
# RunLevel Limited 是普通桌面程序的权限。ExecutionTimeLimit 为零表示不限时。
# USERDOMAIN 在 SSH 会话里不可用，用户要写成 COMPUTERNAME\USERNAME。
launch_script() {
  local id="$1"
  local run_args="$2"
  printf '%s\n' \
    '[Console]::OutputEncoding = [Text.Encoding]::UTF8' \
    "\$ErrorActionPreference = 'Stop'" \
    "\$id = '$id'" \
    "\$exe = '$WIN_DIR_PS\\voocat.exe'" \
    "\$log = \"$WIN_DIR_PS\\logs\\\$id.out\"" \
    "New-Item -ItemType Directory -Force '$WIN_DIR_PS\\logs' | Out-Null" \
    "\$cmdArgs = \"run --id \$id $run_args\".Trim()" \
    "\$argument = '/c \"\"{0}\" {1} > \"{2}\" 2>&1\"' -f \$exe, \$cmdArgs, \$log" \
    "\$action = New-ScheduledTaskAction -Execute 'cmd.exe' -Argument \$argument" \
    "\$principal = New-ScheduledTaskPrincipal -UserId \"\$env:COMPUTERNAME\\\$env:USERNAME\" -LogonType Interactive -RunLevel Limited" \
    "\$settings = New-ScheduledTaskSettingsSet -AllowStartIfOnBatteries -DontStopIfGoingOnBatteries -ExecutionTimeLimit ([TimeSpan]::Zero) -MultipleInstances IgnoreNew" \
    "Register-ScheduledTask -TaskName \"VooCat-\$id\" -Action \$action -Principal \$principal -Settings \$settings -Force | Out-Null" \
    "Start-ScheduledTask -TaskName \"VooCat-\$id\"" \
    'Start-Sleep -Seconds 2' \
    "\"task: \" + (Get-ScheduledTask -TaskName \"VooCat-\$id\").State" \
    '& $exe status --id $id --json'
}

kill_script() {
  local id="$1"
  printf '%s\n' \
    '[Console]::OutputEncoding = [Text.Encoding]::UTF8' \
    "\$ErrorActionPreference = 'Continue'" \
    "\$exe = '$WIN_DIR_PS\\voocat.exe'" \
    "\$id = '$id'" \
    '& $exe stop --id $id --json' \
    'Start-Sleep -Seconds 1' \
    'Stop-ScheduledTask -TaskName "VooCat-$id" -ErrorAction SilentlyContinue' \
    'Unregister-ScheduledTask -TaskName "VooCat-$id" -Confirm:$false -ErrorAction SilentlyContinue' \
    '"task removed"'
}

cmd_launch() {
  local id="${2:-}"
  [ -n "$id" ] || die "用法: dev.sh launch <id> [-- run 参数...]"
  shift 2
  [ "${1:-}" = "--" ] && shift
  local script
  script="$(mktemp -t voocat-launch).ps1"
  # mktemp 的空壳与正本在退出时一起删，否则每跑一次留两个文件。路径要现在就展开：
  # trap 到脚本退出才跑，那时函数里的 local 已经没了。
  trap "rm -f '$script' '${script%.ps1}'" EXIT
  launch_script "$id" "$*" > "$script"
  send_script "$script"
}

cmd_kill() {
  local id="${2:-}"
  [ -n "$id" ] || die "用法: dev.sh kill <id>"
  local script
  script="$(mktemp -t voocat-kill).ps1"
  trap "rm -f '$script' '${script%.ps1}'" EXIT
  kill_script "$id" > "$script"
  send_script "$script"
}

cmd_out() {
  local id="${2:-}"
  [ -n "$id" ] || die "用法: dev.sh out <id>"
  # 明确用 UTF-8 读再原样输出，默认按系统代码页读会把中文搅乱。
  remote "[Console]::OutputEncoding = [Text.Encoding]::UTF8; Get-Content -Encoding utf8 -Tail 300 '$WIN_DIR_PS\\logs\\$id.out' -ErrorAction SilentlyContinue"
}

cmd_shot() {
  local id="${2:-}" dest="${3:-}" padding="${4:-120}"
  [ -n "$id" ] && [ -n "$dest" ] || die "用法: dev.sh shot <id> <本地路径> [边距]"
  mkdir -p "$SHOT_DIR"
  local remote="$WIN_DIR_SCP/shots/$id.png"
  cmd_run shot --id "$id" --out "$remote" --padding "$padding" --json
  remote_copy "$HOST:$remote" "$dest"
  echo "dev: shot saved to $dest"
}

# 把输入探针投到交互会话执行。探针脚本随命令一并推过去。
cmd_probe() {
  local mode="${2:-}" x="${3:-0}" y="${4:-0}" dx="${5:-0}" dy="${6:-0}"
  case "$mode" in
    move|drag) ;;
    *) die "用法: dev.sh probe move <x> <y>，或 probe drag <x> <y> <dx> <dy>" ;;
  esac
  remote_copy scripts/win/probe-input.ps1 "$HOST:$WIN_DIR_SCP/probe-input.ps1"
  local script
  script="$(mktemp -t voocat-probe).ps1"
  trap "rm -f '$script' '${script%.ps1}'" EXIT
  printf '%s\n' \
    '[Console]::OutputEncoding = [Text.Encoding]::UTF8' \
    "\$ErrorActionPreference = 'Stop'" \
    "\$action = New-ScheduledTaskAction -Execute 'C:\Program Files\PowerShell\7\pwsh.exe' -Argument '-NoProfile -ExecutionPolicy Bypass -File $WIN_DIR_PS\probe-input.ps1 -Mode $mode -X $x -Y $y -Dx $dx -Dy $dy'" \
    "\$principal = New-ScheduledTaskPrincipal -UserId \"\$env:COMPUTERNAME\\\$env:USERNAME\" -LogonType Interactive -RunLevel Limited" \
    "Register-ScheduledTask -TaskName 'VooCatProbe' -Action \$action -Principal \$principal -Force | Out-Null" \
    "Start-ScheduledTask -TaskName 'VooCatProbe'" \
    'Start-Sleep -Milliseconds 2500' \
    "'probe task: ' + (Get-ScheduledTask -TaskName 'VooCatProbe').State" \
    "Unregister-ScheduledTask -TaskName 'VooCatProbe' -Confirm:\$false" > "$script"
  send_script "$script"
}

cmd_ps() {
  local f="${2:-}"
  [ -n "$f" ] && [ -f "$f" ] || die "用法: dev.sh ps <file.ps1>"
  send_script "$f"
}

cmd_check() {
  cargo fmt --all -- --check
  cargo clippy -q --workspace --all-targets -- -D warnings
  # Windows 平台 crate 在 Mac 上是空的，必须对 Windows 目标再查一遍。
  cargo clippy -q --target "$TARGET" --workspace -- -D warnings
  cargo test -q --workspace
  cargo run -q -p xtask -- index --check
  echo "dev: check 通过"
}

case "${1:-}" in
  check) cmd_check ;;
  build) cmd_build "${2:-}" ;;
  push) cmd_push ;;
  run) shift; cmd_run "$@" ;;
  verify) cmd_verify ;;
  launch) cmd_launch "$@" ;;
  kill) cmd_kill "$@" ;;
  out) cmd_out "$@" ;;
  shot) cmd_shot "$@" ;;
  probe) cmd_probe "$@" ;;
  ps) cmd_ps "$@" ;;
  pull) [ $# -eq 3 ] || die "用法: dev.sh pull <remote> <local>"; remote_copy "$HOST:$2" "$3" ;;
  put) [ $# -eq 3 ] || die "用法: dev.sh put <local> <remote>"; remote_copy "$2" "$HOST:$3" ;;
  ssh) shift; remote "$@" ;;
  # 先去 # 再并空行：并进来的那一行还没去过 #，要再补一刀。
  *) sed -n '2,/^# 环境变量/p' "$0" \
       | sed -e 's/^# \{0,1\}//' -e '/^环境变量/d' -e '/^$/N;/^\n$/D' -e 's/\n# \{0,1\}//' ;;
esac
