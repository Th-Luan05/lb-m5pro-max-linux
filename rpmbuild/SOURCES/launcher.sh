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
