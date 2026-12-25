#!/bin/bash
# 打包成 dist/扫尾.app。需要 Rust 和苹果命令行工具，不需要 Xcode。
set -euo pipefail
cd "$(dirname "$0")/.."
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
target=${CARGO_TARGET_DIR:-target}
cargo build --release
work=$(mktemp -d); trap 'rm -rf "$work"' EXIT
swiftc -O scripts/render-icon.swift -o "$work/render"
set="$work/icon.iconset"; mkdir "$set"
for s in 16 32 128 256 512; do
  "$work/render" assets/icon.svg "$set/icon_${s}x${s}.png" "$s"
  "$work/render" assets/icon.svg "$set/icon_${s}x${s}@2x.png" $((s * 2))
done
app="dist/扫尾.app"
rm -rf "$app"; mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
iconutil -c icns "$set" -o "$app/Contents/Resources/icon.icns"
cp "$target/release/saowei-app" "$target/release/saowei" "$app/Contents/MacOS/"
cat > "$app/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
  <key>CFBundleName</key><string>Saowei</string>
  <key>CFBundleDisplayName</key><string>Saowei</string>
  <key>CFBundleIdentifier</key><string>app.saowei.mac</string>
  <key>CFBundleExecutable</key><string>saowei-app</string>
  <key>CFBundleIconFile</key><string>icon</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleShortVersionString</key><string>$version</string>
  <key>CFBundleVersion</key><string>$version</string>
  <key>CFBundleDevelopmentRegion</key><string>en</string>
  <key>CFBundleLocalizations</key><array><string>en</string><string>zh-Hans</string></array>
  <key>LSHasLocalizedDisplayName</key><true/>
  <key>LSMinimumSystemVersion</key><string>14.0</string>
  <key>LSApplicationCategoryType</key><string>public.app-category.utilities</string>
  <key>NSHighResolutionCapable</key><true/>
  <key>NSDocumentsFolderUsageDescription</key><string>To see the workspaces that Codex and other agents created in Documents.</string>
  <key>NSDesktopFolderUsageDescription</key><string>To see the projects that agents worked in on your Desktop.</string>
  <key>NSDownloadsFolderUsageDescription</key><string>To see the projects that agents worked in under Downloads.</string>
</dict></plist>
PLIST
# 应用名和权限说明的中英文
mkdir -p "$app/Contents/Resources/en.lproj" "$app/Contents/Resources/zh-Hans.lproj"
cat > "$app/Contents/Resources/en.lproj/InfoPlist.strings" <<'STR'
"CFBundleName" = "Saowei";
"CFBundleDisplayName" = "Saowei";
STR
cat > "$app/Contents/Resources/zh-Hans.lproj/InfoPlist.strings" <<'STR'
"CFBundleName" = "扫尾";
"CFBundleDisplayName" = "扫尾";
"NSDocumentsFolderUsageDescription" = "查看 Codex 等 Agent 在“文稿”里自动建的工作区。";
"NSDesktopFolderUsageDescription" = "查看 Agent 在“桌面”上用过的项目。";
"NSDownloadsFolderUsageDescription" = "查看 Agent 在“下载”里用过的项目。";
STR
plutil -lint -s "$app/Contents/Info.plist"
codesign --force --deep --sign - "$app"
du -sh "$app"
