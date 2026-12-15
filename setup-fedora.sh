#!/usr/bin/env bash
set -euo pipefail

DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"

echo "==> 1. Cài đặt gói hệ thống cần thiết trên Fedora (cần sudo)..."
sudo dnf install -y rust cargo hidapi-devel protobuf-compiler libusb1-devel gcc

echo "==> 2. Cài đặt udev rule cho chuột Lingbao M5PRO MAX (3151:4026 / 3151:402d)..."
sudo rm -f /etc/udev/rules.d/99-lingbao-m5promax.rules
sudo cp "$DIR/70-lingbao-m5promax.rules" /etc/udev/rules.d/70-lingbao-m5promax.rules
sudo udevadm control --reload-rules
sudo udevadm trigger --subsystem-match=hidraw --subsystem-match=usb

echo "==> 3. Biên dịch Rust backend (iot_driver)..."
cd "$DIR/iot_driver"
cargo build --release
cp "$DIR/iot_driver/target/release/iot_driver" "$DIR/app/iot_driver.exe"

echo "==> 4. Cài đặt Electron cho Linux..."
cd "$DIR"
if [ ! -f package.json ]; then
  npm init -y >/dev/null
fi
npm install --no-save electron

echo "==> 5. Tạo Desktop Launcher..."
mkdir -p "$HOME/.local/share/applications"
cat > "$HOME/.local/share/applications/lb-m5pro-max.desktop" <<EOF
[Desktop Entry]
Name=LB-M5PRO Max Driver
Comment=Lingbao M5PRO MAX Mouse Configuration
Exec=$DIR/run.sh
Icon=$DIR/app/company/company_LBM5PROMax/APP.png
Terminal=false
Type=Application
Categories=Utility;Settings;HardwareSettings;
EOF
chmod +x "$DIR/run.sh"

echo "Hoàn tất! Bạn có thể chạy: $DIR/run.sh hoặc mở 'LB-M5PRO Max Driver' từ menu ứng dụng."
