#!/bin/bash
# 造一套假数据，用来演示和试清理流程，不碰真实文件。
# 用法：scripts/demo-data.sh <空目录>，然后
#   SAOWEI_ROOT=<目录> SAOWEI_DAYS=40 dist/扫尾.app/Contents/MacOS/saowei-app
set -euo pipefail
root=${1:?要指定一个目录}
[ -e "$root" ] && { echo "目录已存在，换一个：$root"; exit 1; }
h="$root/home"; s="$root/tmp/claude-$(id -u)/s"; as="$h/Library/Application Support"
blob() { mkdir -p "$(dirname "$1")"; dd if=/dev/urandom of="$1" bs=1048576 count="$2" 2>/dev/null; }
blob "$s/100000000001/scratchpad/round1/预览.html" 6
blob "$s/100000000002/scratchpad/shots/1.bin" 4
blob "$s/100000000003/scratchpad/复核/报告.md" 1
blob "$s/100000000003/scratchpad/成片.mp4" 3
blob "$h/.claude/projects/-demo/aaaa.jsonl" 8
blob "$h/.claude/projects/-demo/memory/MEMORY.md" 1
blob "$h/.local/share/claude/versions/2.1.9" 5
blob "$h/.local/share/claude/versions/2.1.10" 5
mkdir -p "$h/.local/bin"; ln -s ../share/claude/versions/2.1.10 "$h/.local/bin/claude"
blob "$h/.codex/plugins/.marketplace-plugin-source-staging/source-a/x" 9
blob "$h/.codex/generated_images/img-1/1.png" 4
blob "$as/Claude/vm_bundles/x" 7
blob "$as/Doubao/update/update_download/pkg" 6
blob "$as/Doubao/client_local_file/recorded_audio/1.wav" 2
blob "$h/Applications/Claude.app/x" 6; blob "$h/Applications/ChatGPT.app/x" 12; blob "$h/.codex/其他/x" 3
p="$h/work/demo-site"
blob "$p/node_modules/x/lib.js" 5; blob "$p/.playwright-mcp/1.png" 2; echo '{}' > "$p/package.json"
blob "$h/Documents/Codex/2026-09-01/new-chat/方案.docx" 2
echo "{\"projects\":{\"$p\":{}}}" > "$h/.claude.json"
# 几个假应用，用来试卸载
app() {
  blob "$h/Applications/$1.app/Contents/MacOS/$1" "$3"
  cat > "$h/Applications/$1.app/Contents/Info.plist" <<PLIST
<?xml version="1.0"?><plist version="1.0"><dict><key>CFBundleIdentifier</key><string>$2</string><key>CFBundleName</key><string>$1</string></dict></plist>
PLIST
  blob "$h/Library/Caches/$2/x" 2
  echo 设置 > "$(mkdir -p "$h/Library/Preferences" && echo "$h/Library/Preferences/$2.plist")"
}
app PhotoLab com.example.photolab 12; blob "$as/PhotoLab/照片.db" 6
app MindBoard com.example.mindboard 7; blob "$h/Library/Logs/MindBoard/run.log" 1
app QuickZip com.example.quickzip 3
echo "造好了：$root"
