#!/usr/bin/env bash
# Сборка сервера (нативный) и клиента (wasm) + генерация JS-обвязки.
set -euo pipefail
cd "$(dirname "$0")"

echo "==> Сервер (native)"
cargo build --release -p rounds_server

echo "==> Клиент (wasm32)"
cargo build --release -p rounds_client --target wasm32-unknown-unknown

WB="${WASM_BINDGEN:-}"
if [ -z "$WB" ]; then
  if command -v wasm-bindgen >/dev/null 2>&1; then
    WB=wasm-bindgen
  elif [ -x /tmp/opencode/wasm-bindgen-0.2.130-x86_64-unknown-linux-musl/wasm-bindgen ]; then
    WB=/tmp/opencode/wasm-bindgen-0.2.130-x86_64-unknown-linux-musl/wasm-bindgen
  fi
fi
if [ -z "$WB" ]; then
  echo "wasm-bindgen не найден: установи CLI или задай WASM_BINDGEN=/путь/к/wasm-bindgen" >&2
  exit 1
fi

echo "==> wasm-bindgen"
mkdir -p www
"$WB" --target web --out-dir www target/wasm32-unknown-unknown/release/rounds_client.wasm

echo
echo "Готово. Запуск: ./run.sh [адрес:порт]  (по умолчанию 0.0.0.0:8790)"