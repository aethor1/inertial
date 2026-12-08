#!/usr/bin/env bash
set -euo pipefail

root="$(cd "$(dirname "$0")/.." && pwd)"
cd "$root"
version="$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)"
arch="$(uname -m)"
target="${CARGO_TARGET_DIR:-$root/target}"
identifier="dev.inertial.browser"

cargo build --release --locked -p inertial -p inertial-cli

framework="$(find "${CEF_PATH:-$target/release/build}" -maxdepth 5 -type d -name 'Chromium Embedded Framework.framework' -path '*macos*' | head -1)"
if [ -z "$framework" ]; then
    echo "Chromium Embedded Framework.framework not found: set CEF_PATH to the CEF download directory" >&2
    exit 1
fi

plist() {
    local file="$1" executable="$2" id="$3" helper="$4"
    cat > "$file" <<EOF
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>CFBundleDevelopmentRegion</key><string>en</string>
    <key>CFBundleDisplayName</key><string>$executable</string>
    <key>CFBundleExecutable</key><string>$executable</string>
    <key>CFBundleIdentifier</key><string>$id</string>
    <key>CFBundleInfoDictionaryVersion</key><string>6.0</string>
    <key>CFBundleName</key><string>$executable</string>
    <key>CFBundlePackageType</key><string>APPL</string>
    <key>CFBundleShortVersionString</key><string>$version</string>
    <key>CFBundleVersion</key><string>$version</string>
    <key>LSMinimumSystemVersion</key><string>12.0</string>
    <key>LSEnvironment</key><dict><key>MallocNanoZone</key><string>0</string></dict>
    <key>NSHighResolutionCapable</key><true/>
    <key>NSSupportsAutomaticGraphicsSwitching</key><true/>
    <key>NSCameraUsageDescription</key><string>Websites you visit can ask to use the camera.</string>
    <key>NSMicrophoneUsageDescription</key><string>Websites you visit can ask to use the microphone.</string>
$( [ "$helper" = yes ] && echo '    <key>LSUIElement</key><string>1</string>' )
$( [ "$helper" = no ] && cat <<'TYPES'
    <key>CFBundleIconFile</key><string>Inertial</string>
    <key>CFBundleURLTypes</key>
    <array><dict>
        <key>CFBundleURLName</key><string>Web site URL</string>
        <key>CFBundleURLSchemes</key><array><string>http</string><string>https</string></array>
    </dict></array>
    <key>CFBundleDocumentTypes</key>
    <array><dict>
        <key>CFBundleTypeName</key><string>HTML document</string>
        <key>CFBundleTypeRole</key><string>Viewer</string>
        <key>LSItemContentTypes</key><array><string>public.html</string><string>public.xhtml</string></array>
    </dict></array>
TYPES
)
</dict>
</plist>
EOF
}

dist="$root/dist"
stage="$(mktemp -d)"
trap 'rm -rf "$stage"' EXIT
app="$stage/Inertial.app"
mkdir -p "$dist"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Frameworks" "$app/Contents/Resources" "$app/Contents/Helpers"
cp "$target/release/inertial-browser" "$app/Contents/MacOS/Inertial"
cp "$target/release/inertial" "$app/Contents/Helpers/inertial"
plist "$app/Contents/Info.plist" Inertial "$identifier" no
ditto "$framework" "$app/Contents/Frameworks/Chromium Embedded Framework.framework"
ditto "$root/ui" "$app/Contents/Resources/ui"
cp "$root/assets/Inertial.icns" "$app/Contents/Resources/Inertial.icns"
for kind in "" GPU Renderer Plugin Alerts Aperitif "Aperitif Alerts" "Aperitif GPU" "Aperitif Renderer"; do
    name="Inertial Helper${kind:+ ($kind)}"
    suffix="$(echo "${kind:+.$kind}" | tr '[:upper:] ' '[:lower:]-')"
    contents="$app/Contents/Frameworks/$name.app/Contents"
    mkdir -p "$contents/MacOS"
    cp "$target/release/inertial-browser" "$contents/MacOS/$name"
    plist "$contents/Info.plist" "$name" "$identifier.helper$suffix" yes
done

ln -s /Applications "$stage/Applications"
dmg="$dist/Inertial-$version-$arch.dmg"
rm -f "$dmg"
hdiutil create -quiet -volname Inertial -srcfolder "$stage" -ov -format UDZO "$dmg"
echo "$dmg"
