#!/usr/bin/env bash
# Renders every icon file from crates/app/assets/icon.svg, the one source:
#   icon.png     1024 px, for the macOS bundle and the web
#   icon-64.png  the window icon (built into the app)
#   icon.ico     Windows: .exe, installer, shortcuts (PNG entries, 16 to 256 px)
#   dist/icon.icns  macOS bundle, made by scripts/package-macos.sh's call to this
# Needs rsvg-convert (brew install librsvg); icns needs macOS's iconutil.
set -euo pipefail
cd "$(dirname "$0")/.."
A=crates/app/assets
rsvg-convert -w 1024 -h 1024 "$A/icon.svg" -o "$A/icon.png"
rsvg-convert -w 64 -h 64 "$A/icon.svg" -o "$A/icon-64.png"
python3 - "$A" <<'PY'
import struct, subprocess, sys, pathlib
a = sys.argv[1]
sizes = [16, 24, 32, 48, 64, 128, 256]
pngs = [subprocess.run(["rsvg-convert", "-w", str(z), "-h", str(z), f"{a}/icon.svg"],
                       capture_output=True, check=True).stdout for z in sizes]
head = struct.pack("<HHH", 0, 1, len(sizes))
off, data = 6 + 16 * len(sizes), b""
for z, p in zip(sizes, pngs):
    head += struct.pack("<BBBBHHII", z % 256, z % 256, 0, 0, 1, 32, len(p), off + len(data))
    data += p
pathlib.Path(f"{a}/icon.ico").write_bytes(head + data)
PY
if command -v iconutil >/dev/null; then
  SET=$(mktemp -d)/icon.iconset
  mkdir -p "$SET" dist
  for z in 16 32 128 256 512; do
    rsvg-convert -w $z -h $z "$A/icon.svg" -o "$SET/icon_${z}x${z}.png"
    rsvg-convert -w $((z * 2)) -h $((z * 2)) "$A/icon.svg" -o "$SET/icon_${z}x${z}@2x.png"
  done
  iconutil -c icns "$SET" -o dist/icon.icns
fi
echo "icons written"
