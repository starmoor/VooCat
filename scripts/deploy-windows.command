#!/usr/bin/env bash
# macOS Finder 双击一键交叉编译并部署到 Windows，随后拉起 cat-1。
set -euo pipefail

export PATH="$HOME/.cargo/bin:/opt/homebrew/bin:/usr/local/bin:$PATH"
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-/tmp/voocat-target/main}"

echo "正在交叉编译并部署 VooCat 到 Windows..."
echo "项目目录: $ROOT"
echo ""

code=0
(cd "$ROOT" && "$ROOT/scripts/dev.sh" deploy --launch cat-1) || code=$?

echo ""
if [ "$code" -eq 0 ]; then
  echo "部署完成，cat-1 已在 Windows 上启动。"
else
  echo "部署失败（退出码 $code），请查看上方日志。"
fi

read -r -p "按回车键关闭窗口..." _
exit "$code"
