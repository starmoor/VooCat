#!/usr/bin/env bash
# VooCat 开发回路：Mac 交叉编译，推到 Windows，经 SSH 执行。所有远程操作走这里，不手拼 ssh。
#
# 用法: scripts/dev.sh <命令>
#   check              格式、clippy、测试、索引一致性与架构/文档红线，只动 Mac
#   sync-icon          从 docs/assets/logo.png 重新生成 crates/voocat/voocat.ico
#   build [--debug]    交叉编译 Windows exe 到 dist/voocat.exe（logo 更新时自动同步图标）
#   package            打便携发布包 dist/voocat-<版本>-windows-x86_64.zip 与 .sha256
#   push               停掉远端所有 voocat 进程（先礼貌停止再强杀兜底）并推送 dist/voocat.exe
#   deploy [--debug] [--launch [id]]
#                      一键交叉编译并推送到 Windows（加 --launch 会顺手拉起实例，默认 cat-1）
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
# 环境变量: FORCE=1 忽略 ps 脚本校验失败。SSH_TIMEOUT=秒 单次远程调用的上限，默认 60，只收正整数。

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

# 秒数写错时 perl 的 alarm 静默失效，限时等于没设：实测 abc、0、空串都让命令跑满才退，负数被当成 perl 的开关。
case "$SSH_TIMEOUT" in
  *[!0-9]*|'') die "SSH_TIMEOUT 要是正整数秒，现在是 '$SSH_TIMEOUT'" ;;
esac
[ "$SSH_TIMEOUT" -gt 0 ] || die "SSH_TIMEOUT 要是正整数秒，现在是 '$SSH_TIMEOUT'"

# 限时跑一条命令，超时把它杀掉并返回 124，否则原样返回它的退出码。
# Windows 的 sshd 偶发在远端命令跑完后不收尾：那边的进程都没了，Mac 这边的 ssh 还在等。
# 2026-12-15 一天遇到两次，根因没查，所以每条远程调用都限时。
# 子进程继承 stdin，send_script 靠重定向喂脚本；被信号杀死的按 shell 的惯例报 128 加信号编号。
# stdin 是终端时换成 /dev/null，原因见下面子进程那一段。
# 超时在 stderr 上说一声：124 本身分不清是 ssh 没收尾还是别的，而根因还没查。
# 杀的是整个进程组，不只直接子进程：scp 会再拉一个 ssh 跑 sftp，只杀 scp 的话那个 ssh 成了孤儿继续挂着，
# 手里还攥着管道的写端，外面接在后面的 tail 就永远等不到结束。
bounded() {
  local secs="$1"; shift
  perl -e '
    use POSIX qw(setpgid WNOHANG);
    my ($secs, @cmd) = @ARGV;
    my $pid = fork;
    exit 127 unless defined $pid;
    if ($pid == 0) {
      setpgid(0, 0) or exit 127;
      # 自成一组后是终端的后台组，一读终端就被 SIGTTIN 停住，要到超时才被掐掉，2026-12-15 在 Mac 上实测。
      # stdin 是终端时就换成 /dev/null：远端命令不读它，重定向进来的脚本与管道不是终端，照常透传。
      open(STDIN, "<", "/dev/null") or exit 127 if -t STDIN;
      exec @cmd or exit 127;
    }
    # 子进程还没跑到 setpgid 就被掐的话 -$pid 这一组还不存在，掐的是空气。父进程这边也设一次，失败不要紧。
    setpgid($pid, $pid);
    my $what = $cmd[0] . ($cmd[0] eq "ssh" && @cmd > 1 ? " $cmd[1]" : "");
    my $finish = sub { exit(($? & 127) ? 128 + ($? & 127) : $? >> 8) };
    # 子进程自成一组后收不到终端的 Ctrl-C，由这里代为转达。
    my $stop = sub {
      my ($note, $code) = @_;
      # 先看子进程自己退了没。中途 Ctrl-Z 停过这里，闹钟会在它早就退了之后才响，再按超时报就是假话，
      # 退出码也不对：只读命令会被白重试一遍，改状态的命令其实做成了却报失败。退了就按它的退出状态走。
      my $before = $?;
      my $reaped = waitpid($pid, WNOHANG);
      $? = $before if $reaped != $pid;
      my $exited = $reaped == $pid || $reaped == -1;
      print STDERR $note if $note && !$exited;
      # 组还在就整组掐掉，孙子进程攥着管道。组没了时 kill 安静地返回 0。
      kill "KILL", -$pid;
      waitpid($pid, 0) if $reaped == 0;
      $finish->() if $exited;
      exit $code;
    };
    $SIG{ALRM} = sub { $stop->("dev: $what 超过 $secs 秒没结束，已掐掉\n", 124) };
    $SIG{INT}  = sub { $stop->("", 130) };
    $SIG{TERM} = sub { $stop->("", 143) };
    alarm $secs;
    waitpid $pid, 0;
    $finish->();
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

# 与 voocat 的 is_safe_id 同一套规矩：实例 id 会被拼进计划任务名、日志路径与脚本里的字面量，
# 不在脚本这边先拦下的话，任务已经注册、脚本已经送出去，实例才报 id 不合法。
# 字符要逐个列出来，不能写 [a-z]：范围按 locale 的排序规则匹配，UTF-8 locale 下 Cat 也算小写。
safe_id() {
  case "$1" in
    *[!abcdefghijklmnopqrstuvwxyz0123456789-]*) return 1 ;;
  esac
  [ "${#1}" -ge 1 ] && [ "${#1}" -le 40 ]
}

# 把反引号续行接成一行：行尾是反引号，后面只许跟空白，就算这条命令没写完。
join_continuations() {
  awk '{
    line = $0
    sub(/\r$/, "", line)
    while (line ~ /`[ \t]*$/) {
      sub(/`[ \t]*$/, "", line)
      if ((getline nxt) <= 0) break
      sub(/\r$/, "", nxt)
      sub(/^[ \t]+/, "", nxt)
      line = line " " nxt
    }
    print line
  }' "$1"
}

cmd_sync_icon() {
  python3 "$ROOT/scripts/sync-icon.py"
}

cmd_build() {
  local profile="release" out="release"
  # 内置 dev profile 的产物目录叫 debug，不叫 dev。
  if [ "${1:-}" = "--debug" ]; then profile="dev"; out="debug"; fi
  if [ -f "$ROOT/docs/assets/logo.png" ] && { [ ! -f "$ROOT/crates/voocat/voocat.ico" ] || [ "$ROOT/docs/assets/logo.png" -nt "$ROOT/crates/voocat/voocat.ico" ]; }; then
    cmd_sync_icon
  fi
  cargo build -q --profile "$profile" --target "$TARGET" -p voocat
  mkdir -p dist
  cp "${CARGO_TARGET_DIR:-target}/$TARGET/$out/voocat.exe" "$EXE"
  echo "dev: built $EXE $(stat -f '%z' "$EXE") bytes"
}

cmd_package() {
  [ -f "$ROOT/README.md" ] || die "缺少 README.md，先补齐再打包"
  [ -f "$ROOT/LICENSE" ] || die "缺少 LICENSE，先补齐再打包"
  command -v zip >/dev/null 2>&1 || die "找不到 zip 命令"
  local sha_cmd=""
  if command -v shasum >/dev/null 2>&1; then
    sha_cmd="shasum -a 256"
  elif command -v sha256sum >/dev/null 2>&1; then
    sha_cmd="sha256sum"
  else
    die "找不到 shasum 或 sha256sum"
  fi
  local ver
  ver="$(awk '
    /^\[workspace\.package\]/ { in_pkg=1; next }
    /^\[/ { in_pkg=0 }
    in_pkg && /^[[:space:]]*version[[:space:]]*=/ {
      if (match($0, /"[^"]+"/)) { print substr($0, RSTART+1, RLENGTH-2); exit }
    }
  ' "$ROOT/Cargo.toml")"
  [ -n "$ver" ] || die "从 Cargo.toml 的 [workspace.package] 读不到版本号"
  cmd_build
  [ -f "$ROOT/$EXE" ] || die "构建产物缺失：$ROOT/$EXE"
  local name="voocat-${ver}-windows-x86_64"
  local zip_path="$ROOT/dist/${name}.zip"
  local sha_path="$ROOT/dist/${name}.sha256"
  mkdir -p "$ROOT/dist"
  local stage
  stage="$(mktemp -d "${TMPDIR:-/tmp}/voocat-pkg.XXXXXX")"
  _pkg_stage="$stage"
  trap 'rm -rf -- "$_pkg_stage"' EXIT
  mkdir -p "$stage/$name"
  cp "$ROOT/$EXE" "$stage/$name/voocat.exe"
  cp "$ROOT/README.md" "$stage/$name/README.md"
  cp "$ROOT/LICENSE" "$stage/$name/LICENSE"
  rm -f "$zip_path" "$sha_path"
  (cd "$stage" && zip -q -r "$zip_path" "$name")
  (cd "$ROOT/dist" && $sha_cmd "${name}.zip" voocat.exe > "${name}.sha256")
  rm -rf -- "$stage"
  _pkg_stage=""
  trap - EXIT
  local bytes
  bytes="$(wc -c < "$zip_path" | tr -d ' ')"
  echo "dev: packaged dist/${name}.zip ${bytes} bytes"
  cat "$sha_path"
}

# 推送前在 Windows 上准备目标目录并解除 voocat.exe 占用（仅 ASCII，供 send_script 校验执行）。
push_prep_script() {
  printf '%s\n' \
    '[Console]::OutputEncoding = [Text.Encoding]::UTF8' \
    "\$ErrorActionPreference = 'Continue'" \
    "\$dir = '$WIN_DIR_PS'" \
    "\$exe = Join-Path \$dir 'voocat.exe'" \
    'New-Item -ItemType Directory -Force $dir -ErrorAction Stop | Out-Null' \
    '$procs = @(Get-Process -Name voocat -ErrorAction SilentlyContinue)' \
    'if ($procs.Count -gt 0) {' \
    '  if (Test-Path $exe) {' \
    "    \$ids = @('cat-1')" \
    '    $raw = (& $exe instance list --json 2>$null) -join ""' \
    '    if ($LASTEXITCODE -eq 0 -and $raw) {' \
    '      $parsed = $raw | ConvertFrom-Json -ErrorAction SilentlyContinue' \
    '      $items = if ($parsed -is [System.Array]) { $parsed } elseif ($parsed.instances) { $parsed.instances } else { @() }' \
    '      foreach ($it in $items) {' \
    '        if ($it.running -and $it.id -and ($ids -notcontains $it.id)) {' \
    '          $ids += $it.id' \
    '        }' \
    '      }' \
    '    }' \
    '    foreach ($id in $ids) {' \
    '      & $exe stop --id $id 2>$null | Out-Null' \
    '    }' \
    '  }' \
    '  $deadline = (Get-Date).AddMilliseconds(2000)' \
    '  while (@(Get-Process -Name voocat -ErrorAction SilentlyContinue).Count -gt 0 -and (Get-Date) -lt $deadline) {' \
    '    Start-Sleep -Milliseconds 150' \
    '  }' \
    '  $left = @(Get-Process -Name voocat -ErrorAction SilentlyContinue)' \
    '  if ($left.Count -gt 0) {' \
    '    $pids = ($left | ForEach-Object { $_.Id }) -join ","' \
    '    $left | Stop-Process -Force -ErrorAction SilentlyContinue' \
    "    Get-ScheduledTask -TaskName 'VooCat-*' -ErrorAction SilentlyContinue | Stop-ScheduledTask -ErrorAction SilentlyContinue" \
    '    $deadline2 = (Get-Date).AddMilliseconds(4000)' \
    '    while (@(Get-Process -Name voocat -ErrorAction SilentlyContinue).Count -gt 0 -and (Get-Date) -lt $deadline2) {' \
    '      Start-Sleep -Milliseconds 150' \
    '    }' \
    '    Write-Output "dev: force-stopped voocat pid=$pids"' \
    '  } else {' \
    '    Write-Output "dev: stopped running voocat gracefully"' \
    '  }' \
    '}' \
    '' \
    'if (Test-Path $exe) {' \
    '  $deadline3 = (Get-Date).AddMilliseconds(3000)' \
    '  $unlocked = $false' \
    '  while (-not $unlocked -and (Get-Date) -lt $deadline3) {' \
    '    try {' \
    '      $fs = [System.IO.File]::Open($exe, [System.IO.FileMode]::Open, [System.IO.FileAccess]::ReadWrite, [System.IO.FileShare]::None)' \
    '      $fs.Close()' \
    '      $unlocked = $true' \
    '    } catch {' \
    '      Start-Sleep -Milliseconds 150' \
    '    }' \
    '  }' \
    '  if (-not $unlocked) {' \
    '    [Console]::Error.WriteLine("dev: target voocat.exe is still locked; close it before pushing")' \
    '    exit 1' \
    '  }' \
    '}' \
    '' \
    'exit 0'
}

cmd_push() {
  [ -f "$EXE" ] || cmd_build
  # Windows 会独占锁住正在运行的 exe：先礼貌停掉所有已知实例让档案落盘，
  # 超时未退再强杀残留的 voocat 进程与计划任务，并确认文件锁已释放后再 scp。
  local base script code=0
  base="$(mktemp -t voocat-push)"
  script="${base}.ps1"
  push_prep_script > "$script"
  send_script "$script" || code=$?
  rm -f "$script" "$base"
  [ "$code" -eq 0 ] || return "$code"
  remote_copy "$EXE" "$HOST:$WIN_DIR_SCP/voocat.exe"
  echo "dev: pushed to $WIN_DIR_PS"
}

cmd_run() {
  local quoted=()
  local a
  for a in "$@"; do quoted+=("$(pw_quote "$a")"); done
  # windows_subsystem=windows 在 pwsh 下直接调用不会阻塞；经管道透传既可等待退出并保留 $LASTEXITCODE，也不混入 stderr。
  local line="[Console]::OutputEncoding = [Text.Encoding]::UTF8; \$OutputEncoding = [Text.Encoding]::UTF8; & $(pw_quote "$WIN_DIR_PS\\voocat.exe") ${quoted[*]:-} | Write-Output; exit \$LASTEXITCODE"
  # 只读命令在 ssh 没收尾时重试一次，无害。会改状态的命令不重试，免得做两遍。
  # 只认 124：实例没在跑是 4，连不上是 255，这些重试一遍还是同一个结果，白等一轮还报一句不实的“没收尾”。
  # mod list 只发一条查询；reload、disable 这些会改状态，不在此列。
  local readonly=0
  case "${1:-}" in
    status|selftest|bench|usage|version|help|list|frame|shot) readonly=1 ;;
    mod) if [ "${2:-}" = list ]; then readonly=1; fi ;;
  esac
  if [ "$readonly" = 1 ]; then
    local code=0
    remote "$line" || code=$?
    [ "$code" = 124 ] || return "$code"
    echo "dev: ssh 没在 ${SSH_TIMEOUT} 秒内收尾，重试一次只读命令 ${1:-} ${2:-}" >&2
  fi
  remote "$line"
}

cmd_deploy() {
  local build_flag="" do_launch=0 launch_id="cat-1"
  shift || true
  while [ $# -gt 0 ]; do
    case "$1" in
      --debug) build_flag="--debug" ;;
      --launch)
        do_launch=1
        if [ $# -ge 2 ] && [[ "$2" != --* ]]; then
          launch_id="$2"
          shift
        fi
        ;;
      *) die "用法: dev.sh deploy [--debug] [--launch [id]]" ;;
    esac
    shift
  done
  if [ "$do_launch" = 1 ]; then
    safe_id "$launch_id" || die "实例 id 只能含小写字母、数字与连字符，最多 40 个：$launch_id"
  fi
  cmd_build "$build_flag"
  cmd_push
  if [ "$do_launch" = 1 ]; then
    cmd_launch launch "$launch_id"
  fi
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
  # 长命令常写成反引号续行，命令与 -Recurse 分在两行，按行匹配会漏：实测 Remove-Item $x 反引号换行再写
  # -Recurse -Force，直接查是放行的。所以先接回去再查，报出来的行号按接完之后的算。
  # cmd 里的 rd /s、del /s 与 .NET 的递归删除不经 Remove-Item，一并拦。
  local danger='remove-item.*\s-(r|re|rec|recu|recur|recurse)\b|(^|[\s|;({}])(rm|ri|del|erase|rmdir|rd)\s[^|\r\n]*\s-(r|re|rec|recu|recur|recurse)\b|cmd(\.exe)?["\x27]?\s+/(c|k)\b[^|\r\n]*\b(rd|rmdir|del|erase)\b[^|\r\n]*/s\b|\[([a-z]+\.)*io\.directory\]::delete\([^)\r\n]*,\s*\$true|stop-computer|restart-computer|format-volume|set-executionpolicy|clear-disk|remove-partition'
  local joined
  joined="$(join_continuations "$f")"
  if printf '%s\n' "$joined" | rg -n -i "$danger" >/dev/null 2>&1; then
    echo "dev: 含高风险命令（行号按续行接回去之后算）：" >&2
    printf '%s\n' "$joined" | rg -n -i "$danger" >&2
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
  # 远端失败或超时也要删掉这份副本。直接写 remote 再 rm 的话，set -e 在 remote 那一行就退出，
  # 每失败一次在临时目录里留一份完整的脚本。
  local code=0
  remote 'pwsh -NoProfile -Command -' < "$f" || code=$?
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
    '& $exe status --id $id --json | Write-Output'
}

kill_script() {
  local id="$1"
  printf '%s\n' \
    '[Console]::OutputEncoding = [Text.Encoding]::UTF8' \
    "\$ErrorActionPreference = 'Continue'" \
    "\$exe = '$WIN_DIR_PS\\voocat.exe'" \
    "\$id = '$id'" \
    '& $exe stop --id $id --json | Write-Output' \
    'Start-Sleep -Seconds 1' \
    'Stop-ScheduledTask -TaskName "VooCat-$id" -ErrorAction SilentlyContinue' \
    'Unregister-ScheduledTask -TaskName "VooCat-$id" -Confirm:$false -ErrorAction SilentlyContinue' \
    '"task removed"'
}

cmd_launch() {
  local id="${2:-}"
  [ -n "$id" ] || die "用法: dev.sh launch <id> [-- run 参数...]"
  safe_id "$id" || die "实例 id 只能含小写字母、数字与连字符，最多 40 个：$id"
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
  safe_id "$id" || die "实例 id 只能含小写字母、数字与连字符，最多 40 个：$id"
  local script
  script="$(mktemp -t voocat-kill).ps1"
  trap "rm -f '$script' '${script%.ps1}'" EXIT
  kill_script "$id" > "$script"
  send_script "$script"
}

cmd_out() {
  local id="${2:-}"
  [ -n "$id" ] || die "用法: dev.sh out <id>"
  safe_id "$id" || die "实例 id 只能含小写字母、数字与连字符，最多 40 个：$id"
  # 明确用 UTF-8 读再原样输出，默认按系统代码页读会把中文搅乱。
  remote "[Console]::OutputEncoding = [Text.Encoding]::UTF8; Get-Content -Encoding utf8 -Tail 300 '$WIN_DIR_PS\\logs\\$id.out' -ErrorAction SilentlyContinue"
}

cmd_shot() {
  local id="${2:-}" dest="${3:-}" padding="${4:-120}"
  [ -n "$id" ] && [ -n "$dest" ] || die "用法: dev.sh shot <id> <本地路径> [边距]"
  safe_id "$id" || die "实例 id 只能含小写字母、数字与连字符，最多 40 个：$id"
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
  cargo clippy -q --target "$TARGET" --workspace --all-targets -- -D warnings
  cargo test -q --workspace
  cargo run -q -p xtask -- index --check
  cargo run -q -p xtask -- lint
  echo "dev: check 通过"
}

case "${1:-}" in
  check) cmd_check ;;
  sync-icon) cmd_sync_icon ;;
  build) cmd_build "${2:-}" ;;
  package) cmd_package ;;
  push) cmd_push ;;
  deploy) cmd_deploy "$@" ;;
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
  # 不带参数是在问用法；带了参数却不认识是用法错误，退出码 2，调用方才分得清。
  *)
    sed -n '2,/^# 环境变量/p' "$0" \
      | sed -e 's/^# \{0,1\}//' -e '/^环境变量/d' -e '/^$/N;/^\n$/D' -e 's/\n# \{0,1\}//'
    [ $# -eq 0 ] || exit 2 ;;
esac
