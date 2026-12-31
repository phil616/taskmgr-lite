#!/usr/bin/env bash
# Stage the standalone executables and package them with docs and licenses.
set -euo pipefail

cd "$(dirname "$0")/.."
platform=${1:?usage: scripts/package.sh linux-x64|windows-x64|macos-arm64|macos-x64 [release-directory]}
bin=${2:-target/release}
version=$(awk -F '"' '/^version = / {print $2; exit}' Cargo.toml)
name=taskmgr-lite-$version-$platform
out=dist/$name
mkdir -p dist
stage=$(mktemp -d dist/package.XXXXXX)
trap 'find "$stage" -depth -delete' EXIT
cp LICENSE README.md CHANGELOG.md "$stage/"
mkdir -p "$stage/docs" "$stage/assets"
cp docs/dashboard.png docs/todos.png docs/todo-detail.png "$stage/docs/"
cp assets/LICENSE-LUCIDE "$stage/assets/"

case "$platform" in
  linux-x64)
    install -m755 "$bin/taskmgr-lite" "$out"
    install -Dm755 "$out" "$stage/bin/taskmgr-lite"
    install -Dm644 packaging/io.github.phil616.TaskmgrLite.desktop "$stage/share/applications/io.github.phil616.TaskmgrLite.desktop"
    install -Dm644 assets/icon.svg "$stage/share/icons/hicolor/scalable/apps/io.github.phil616.TaskmgrLite.svg"
    tar -czf "$out.tar.gz" -C "$stage" bin share README.md CHANGELOG.md LICENSE docs assets
    tar -tzf "$out.tar.gz"
    ;;
  windows-x64)
    cp "$bin/taskmgr-lite.exe" "$out.exe"
    cp "$out.exe" "$stage/TaskmgrLite.exe"
    if command -v pwsh >/dev/null; then
      pwsh -NoProfile -NonInteractive -Command "Compress-Archive -Path '$stage/*' -DestinationPath '$out.zip' -Force -ErrorAction Stop"
    else
      (cd "$stage" && zip -qr "$name.zip" TaskmgrLite.exe README.md CHANGELOG.md LICENSE docs assets)
      mv "$stage/$name.zip" "$out.zip"
      unzip -t "$out.zip"
    fi
    ;;
  macos-arm64|macos-x64)
    contents="$stage/Taskmgr Lite.app/Contents"
    mkdir -p "$contents/MacOS" "$contents/Resources"
    install -m755 "$bin/taskmgr-lite" "$contents/MacOS/taskmgr-lite"
    cp assets/icon.icns "$contents/Resources/"
    sed "s/@VERSION@/$version/g" packaging/Info.plist > "$contents/Info.plist"
    plutil -lint "$contents/Info.plist"
    codesign --force --sign - --timestamp=none "$stage/Taskmgr Lite.app"
    codesign --verify --strict "$stage/Taskmgr Lite.app"
    ditto -c -k --sequesterRsrc "$stage" "$out.zip"
    ;;
  *) echo "Unknown platform $platform" >&2; exit 2 ;;
esac
