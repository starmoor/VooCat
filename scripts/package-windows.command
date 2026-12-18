#!/usr/bin/env bash
# macOS Finder 双击一键打包 Windows 便携版（dist/voocat-<版本>-windows-x86_64.zip 与 .sha256）。
set -euo pipefail

export PATH="$HOME/.cargo/bin:/opt/homebrew/bin:/usr/local/bin:$PATH"
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-/tmp/voocat-target/main}"

echo "正在打包 VooCat Windows 便携版..."
echo "项目目录: $ROOT"
echo "编译目录: $CARGO_TARGET_DIR"
echo ""

code=0
(cd "$ROOT" && "$ROOT/scripts/dev.sh" package) || code=$?

echo ""
if [ "$code" -eq 0 ]; then
  echo "打包完成，正在打开 dist 目录（解压后直接双击 voocat.exe 即可运行）。"
  open "$ROOT/dist" >/dev/null 2>&1 || true
else
  echo "打包失败（退出码 $code），请查看上方日志。"
fi

read -r -p "按回车键关闭窗口..." _
exit "$code"
