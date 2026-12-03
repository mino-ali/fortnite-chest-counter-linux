#!/usr/bin/env bash
set -euo pipefail

ROOT="$(cd "$(dirname "$0")" && pwd)"
rm -rf "$ROOT/AppDir"
mkdir -p "$ROOT/AppDir/usr/bin"

dotnet publish "$ROOT/src/ChestCounterLinux/ChestCounterLinux.csproj" -c Release -o "$ROOT/AppDir/usr/bin"
(cd "$ROOT/rust" && cargo build --release)
cp "$ROOT/rust/target/release/fortnite-chest-overlay" "$ROOT/AppDir/usr/bin/fortnite-chest-overlay"

cat > "$ROOT/AppDir/AppRun" <<'EOF'
#!/bin/sh
HERE="$(dirname "$(readlink -f "$0")")"
export PATH="$HERE/usr/bin:$PATH"
exec "$HERE/usr/bin/fortnite-chest-overlay" "$@"
EOF
chmod +x "$ROOT/AppDir/AppRun"

cat > "$ROOT/AppDir/fortnite-chest-counter.desktop" <<'EOF'
[Desktop Entry]
Name=Fortnite Chest Counter
Exec=fortnite-chest-overlay
Icon=fortnite-chest-counter
Type=Application
Categories=Game;
EOF

chmod -R a+rX "$ROOT/AppDir"
ARCH=x86_64 appimagetool "$ROOT/AppDir" "$ROOT/FortniteChestCounter-x86_64.AppImage"
