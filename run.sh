#!/usr/bin/env bash
set -euo pipefail

DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
BACKEND_BIN="$DIR/iot_driver/target/release/iot_driver"
ELECTRON_BIN="$DIR/node_modules/.bin/electron"

if [ ! -x "$BACKEND_BIN" ]; then
  echo "Chưa tìm thấy $BACKEND_BIN. Hãy chạy ./setup-fedora.sh trước."
  exit 1
fi

if [ ! -x "$ELECTRON_BIN" ]; then
  echo "Chưa tìm thấy Electron tại $ELECTRON_BIN. Hãy chạy ./setup-fedora.sh trước."
  exit 1
fi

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

exec "$ELECTRON_BIN" "$DIR/app" --no-sandbox "$@"
