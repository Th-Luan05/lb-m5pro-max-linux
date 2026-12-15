#!/usr/bin/env bash
set -euo pipefail

DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
RPM_TOP="$DIR/rpmbuild"

echo "==> 1. Biên dịch bản release mới nhất của iot_driver..."
cd "$DIR/iot_driver"
cargo build --release
cp "$DIR/iot_driver/target/release/iot_driver" "$DIR/app/iot_driver.exe"

echo "==> 2. Chuẩn bị thư mục nguồn cho rpmbuild..."
rm -rf "$RPM_TOP"
mkdir -p "$RPM_TOP"/{BUILD,RPMS,SOURCES,SPECS,SRPMS}

cp "$DIR/iot_driver/target/release/iot_driver" "$RPM_TOP/SOURCES/iot_driver"
cp -a "$DIR/node_modules/electron/dist" "$RPM_TOP/SOURCES/electron"
cp -a "$DIR/app" "$RPM_TOP/SOURCES/app"
cp "$DIR/70-lingbao-m5promax.rules" "$RPM_TOP/SOURCES/70-lingbao-m5promax.rules"

cat > "$RPM_TOP/SOURCES/launcher.sh" <<'EOF'
#!/usr/bin/env bash
set -euo pipefail

APP_DIR="/opt/lb-m5pro-max-driver"
BACKEND_BIN="$APP_DIR/bin/iot_driver"
ELECTRON_BIN="$APP_DIR/electron/electron"

BACKEND_PID=""
cleanup() {
  if [ -n "$BACKEND_PID" ] && kill -0 "$BACKEND_PID" 2>/dev/null; then
    kill "$BACKEND_PID" 2>/dev/null || true
  fi
}
trap cleanup EXIT

if ! ss -ltn | grep -q ':3814 '; then
  "$BACKEND_BIN" &
  BACKEND_PID=$!
  sleep 0.5
fi

exec "$ELECTRON_BIN" "$APP_DIR/app" --no-sandbox "$@"
EOF
chmod +x "$RPM_TOP/SOURCES/launcher.sh"

cat > "$RPM_TOP/SOURCES/lb-m5pro-max-driver.desktop" <<'EOF'
[Desktop Entry]
Name=LB-M5PRO Max Driver
Comment=Lingbao M5PRO MAX Mouse Configuration
Exec=/usr/bin/lb-m5pro-max-driver
Icon=lb-m5pro-max-driver
Terminal=false
Type=Application
Categories=Utility;Settings;HardwareSettings;
EOF

echo "==> 3. Đóng gói RPM..."
rpmbuild --define "_topdir $RPM_TOP" -bb "$DIR/lb-m5pro-max-driver.spec"

mkdir -p "$DIR/dist-rpm"
cp "$RPM_TOP/RPMS/"*/*.rpm "$DIR/dist-rpm/"
echo "==> Hoàn tất! File RPM đã được tạo tại:"
ls -lh "$DIR/dist-rpm/"*.rpm
