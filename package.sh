#!/bin/sh
# Build Shizi.app from the Cargo binary, with the drawn icon baked in.
# Run with --install to also replace /Applications/Shizi.app.
set -eu
cd "$(dirname "$0")"

VERSION=$(sed -n 's/^version = "\([^"]*\)".*/\1/p' Cargo.toml | head -n 1)
if [ -z "$VERSION" ]; then
    echo "could not read the version from Cargo.toml" >&2
    exit 1
fi

# A prebuilt binary (for example a universal one from CI) can be supplied with
# POPBAR_BINARY; otherwise the script builds the host architecture itself.
if [ -n "${POPBAR_BINARY:-}" ]; then
    BIN="$POPBAR_BINARY"
else
    cargo build --release
    BIN="target/release/popbar"
fi

APP="dist/Shizi.app"
rm -rf "$APP"
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources"
cp "$BIN" "$APP/Contents/MacOS/Shizi"

ICONSET="dist/AppIcon.iconset"
rm -rf "$ICONSET"
mkdir -p "$ICONSET"
"$BIN" --export-iconset "$ICONSET"
if command -v iconutil >/dev/null 2>&1; then
    iconutil -c icns "$ICONSET" -o "$APP/Contents/Resources/AppIcon.icns"
fi
rm -rf "$ICONSET"

cat > "$APP/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>CFBundleName</key>
    <string>Shizi</string>
    <key>CFBundleDisplayName</key>
    <string>Shizi</string>
    <!-- Finder and the Dock show the name from the .lproj folders below. -->
    <key>LSHasLocalizedDisplayName</key>
    <true/>
    <key>CFBundleDevelopmentRegion</key>
    <string>en</string>
    <!-- Unchanged from when the app was called PopBar: permissions, the login item and the
         keychain go by it. -->
    <key>CFBundleIdentifier</key>
    <string>com.popbar.app</string>
    <key>CFBundleExecutable</key>
    <string>Shizi</string>
    <key>CFBundleIconFile</key>
    <string>AppIcon</string>
    <key>CFBundlePackageType</key>
    <string>APPL</string>
    <key>CFBundleShortVersionString</key>
    <string>${VERSION}</string>
    <key>CFBundleVersion</key>
    <string>23</string>
    <key>LSMinimumSystemVersion</key>
    <string>11.0</string>
    <key>LSApplicationCategoryType</key>
    <string>public.app-category.productivity</string>
    <key>NSHighResolutionCapable</key>
    <true/>
    <!-- Word's Accessibility selection can stop at a page break, so the
         translate action asks Word for the complete current selection. -->
    <key>NSAppleEventsUsageDescription</key>
    <string>拾字需要读取 Microsoft Word 中当前选中的文字，才能把完整选区交给翻译扩展。</string>
    <!-- Plain HTTP only reaches this Mac and its own network (Magpie, Ollama,
         LM Studio); net.rs refuses it for any other address. -->
    <key>NSAppTransportSecurity</key>
    <dict>
        <key>NSAllowsLocalNetworking</key>
        <true/>
    </dict>
    <key>NSLocalNetworkUsageDescription</key>
    <string>拾字只在你把 AI 接口设为局域网里的服务时连接它。</string>
    <!-- Keep the clipboard watcher responsive while the window is minimized:
         App Nap would otherwise coalesce its timer in the background. -->
    <key>NSAppSleepDisabled</key>
    <true/>
</dict>
</plist>
PLIST

for LANGUAGE in en:Shizi zh-Hans:拾字 zh-Hant:拾字; do
    LPROJ="$APP/Contents/Resources/${LANGUAGE%%:*}.lproj"
    mkdir -p "$LPROJ"
    printf '"CFBundleDisplayName" = "%s";\n"CFBundleName" = "%s";\n' \
        "${LANGUAGE#*:}" "${LANGUAGE#*:}" > "$LPROJ/InfoPlist.strings"
done

# Resolve code-signing identity:
# 1. Explicit POPBAR_SIGN_IDENTITY ("-" forces ad-hoc)
# 2. Local persistent certificate "PopBar Local Code Signing" (if present)
# 3. Developer ID / Apple Development identity (when not in CI)
# 4. Ad-hoc "-" fallback (for CI / unsigned builds)
SIGN_ID="${POPBAR_SIGN_IDENTITY:-}"
if [ -z "$SIGN_ID" ] && [ -z "${CI:-}" ]; then
    KEYCHAIN="$HOME/Library/Keychains/login.keychain-db"
    if security find-identity -p codesigning "$KEYCHAIN" 2>/dev/null | grep -Fq '"PopBar Local Code Signing"'; then
        SIGN_ID="PopBar Local Code Signing"
    else
        SIGN_ID=$(security find-identity -v -p codesigning "$KEYCHAIN" 2>/dev/null \
            | sed -n 's/.*"\(Developer ID Application: [^"]*\|Apple Development: [^"]*\)".*/\1/p' \
            | head -n 1 || true)
    fi
fi
SIGN_ID="${SIGN_ID:--}"

if [ "$SIGN_ID" = "-" ]; then
    codesign --force --sign - "$APP"
    echo "signed $APP (ad-hoc)"
else
    # Pin designated requirement to Bundle ID + certificate CN so macOS TCC
    # permissions survive rebuilds and local upgrades instead of binding cdhash.
    REQ="=designated => identifier \"com.popbar.app\" and certificate leaf[subject.CN] = \"$SIGN_ID\""
    codesign --force --sign "$SIGN_ID" --requirements "$REQ" "$APP"
    echo "signed $APP with identity: $SIGN_ID"
fi
codesign --verify --deep --strict "$APP"
codesign -dr - "$APP" 2>&1 || true

echo "built $APP"

if [ "${1:-}" = "--install" ]; then
    DEST="/Applications/Shizi.app"
    # The name before 0.8. Two copies with one identifier would confuse macOS, so it goes too.
    FORMER="/Applications/PopBar.app"
    for OLD in "$DEST" "$FORMER"; do
        if [ -L "$OLD" ] || { [ -e "$OLD" ] && [ ! -d "$OLD" ]; }; then
            echo "refusing to replace $OLD: it is not an app bundle" >&2
            exit 1
        fi
        if [ -d "$OLD" ]; then
            OLD_ID=$(/usr/libexec/PlistBuddy -c 'Print :CFBundleIdentifier' \
                "$OLD/Contents/Info.plist" 2>/dev/null || true)
            if [ "$OLD_ID" != "com.popbar.app" ]; then
                echo "refusing to replace $OLD: it is another app" >&2
                exit 1
            fi
        fi
    done

    STAGE=$(mktemp -d dist/.install.XXXXXX)
    trap 'rm -rf "$STAGE"' EXIT
    NEXT="$STAGE/Shizi.app"
    ditto "$APP" "$NEXT"
    codesign --verify --deep --strict "$NEXT"

    # Keep the old app intact (including any still-running instance) and
    # restore it on failure rather than deleting it before copying.
    BACKUP=""
    put_back() {
        for OLD in "$DEST" "$FORMER"; do
            KEPT="$BACKUP/$(basename "$OLD").backup"
            if [ -d "$KEPT" ] && [ ! -e "$OLD" ] && [ ! -L "$OLD" ]; then
                mv "$KEPT" "$OLD"
            fi
        done
    }
    for OLD in "$DEST" "$FORMER"; do
        if [ -d "$OLD" ]; then
            [ -n "$BACKUP" ] || BACKUP=$(mktemp -d dist/previous.XXXXXX)
            KEPT="$BACKUP/$(basename "$OLD").backup"
            if ! mv "$OLD" "$KEPT"; then
                put_back
                echo "could not move $OLD away" >&2
                exit 1
            fi
            printf 'Previous build kept at %s/%s\n' "$PWD" "$KEPT"
        fi
    done
    if [ -e "$DEST" ] || [ -L "$DEST" ] || ! mv "$NEXT" "$DEST"; then
        [ -z "$BACKUP" ] || put_back
        echo "could not install $DEST" >&2
        exit 1
    fi
    # On macOS 11 and 12 launch at login is a file that holds the path of the app.
    AGENT="$HOME/Library/LaunchAgents/com.popbar.app.plist"
    if [ -f "$AGENT" ] && grep -Fq "<string>$FORMER</string>" "$AGENT"; then
        sed -i '' "s|<string>$FORMER</string>|<string>$DEST</string>|" "$AGENT"
    fi
    echo "installed $DEST"
fi
