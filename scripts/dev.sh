#!/usr/bin/env bash
# VooCat 开发回路：Mac 交叉编译，推到 Windows，经 SSH 执行。所有远程操作走这里，不手拼 ssh。
#
# 用法: scripts/dev.sh <命令>
#   check              格式、clippy、测试、索引一致性，只动 Mac
#   build [--debug]    交叉编译 Windows exe 到 dist/voocat.exe
#   push               停掉远端实例并推送 dist/voocat.exe
#   run <args...>      在 Windows 上执行 voocat.exe <args>
#   verify             build + push + selftest --json
#   ps <file.ps1>      校验本地 PowerShell 脚本后经 stdin 送到 Windows 执行
#   pull <remote> <local>   取回文件
#   ssh <cmd...>       在 Windows 的 pwsh 里直接执行一行命令，不经校验，应急用
#
# 环境变量: FORCE=1 忽略 ps 脚本校验失败。

set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"

TARGET="x86_64-pc-windows-gnu"
HOST="win"
WIN_DIR_PS='C:\dev\VooCat'
WIN_DIR_SCP="C:/dev/VooCat"
EXE="dist/voocat.exe"

die() { echo "dev: $*" >&2; exit 1; }

# 给 pwsh 的单引号字面量：内部的 ' 写成 ''。
pw_quote() {
  local s="$1"
  s="${s//\'/\'\'}"
  printf "'%s'" "$s"
}

cmd_build() {
  local profile="release"
  if [ "${1:-}" = "--debug" ]; then profile="dev"; fi
  cargo build -q --profile "$profile" --target "$TARGET" -p voocat
  mkdir -p dist
  cp "target/$TARGET/$profile/voocat.exe" "$EXE"
  echo "dev: built $EXE $(stat -f '%z' "$EXE") bytes"
}

cmd_push() {
  [ -f "$EXE" ] || cmd_build
  # 正在运行的 exe 不能被覆盖，先停实例；没有实例在跑时 stop 报错是正常的。
  cmd_run stop --all >/dev/null 2>&1 || true
  ssh "$HOST" "New-Item -ItemType Directory -Force $(pw_quote "$WIN_DIR_PS") | Out-Null" >/dev/null
  scp -q "$EXE" "$HOST:$WIN_DIR_SCP/voocat.exe"
  echo "dev: pushed to $WIN_DIR_PS"
}

cmd_run() {
  local quoted=()
  local a
  for a in "$@"; do quoted+=("$(pw_quote "$a")"); done
  # shellcheck disable=SC2086
  ssh "$HOST" "& $(pw_quote "$WIN_DIR_PS\\voocat.exe") ${quoted[*]:-}"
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
  if rg -n 'Remove-Item.*-Recurse|Stop-Computer|Restart-Computer|Format-Volume|Set-ExecutionPolicy|Clear-Disk|Remove-Partition' "$f" >/dev/null 2>&1; then
    echo "dev: 含高风险命令：" >&2
    rg -n 'Remove-Item.*-Recurse|Stop-Computer|Restart-Computer|Format-Volume|Set-ExecutionPolicy|Clear-Disk|Remove-Partition' "$f" >&2
    bad=1
  fi
  # 粗配平：去掉注释与单引号字符串后，花括号与圆括号数量要相等。
  local stripped
  stripped="$(sed -e "s/'[^']*'//g" -e 's/#.*$//' "$f")"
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

cmd_ps() {
  local f="${1:-}"
  [ -n "$f" ] && [ -f "$f" ] || die "用法: dev.sh ps <file.ps1>"
  if ! ps_lint "$f"; then
    die "脚本未通过校验，修好再发；确认无害用 FORCE=1"
  fi
  ssh "$HOST" 'pwsh -NoProfile -Command -' < "$f"
}

cmd_check() {
  cargo fmt --all -- --check
  cargo clippy -q --workspace --all-targets -- -D warnings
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
  ps) cmd_ps "${2:-}" ;;
  pull) [ $# -eq 3 ] || die "用法: dev.sh pull <remote> <local>"; scp -q "$HOST:$2" "$3" ;;
  ssh) shift; ssh "$HOST" "$@" ;;
  *) sed -n '2,16p' "$0" | sed 's/^# \{0,1\}//' ;;
esac
