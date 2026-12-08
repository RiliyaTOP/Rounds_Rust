#!/usr/bin/env bash
# Сборка: сервер (native), нативный клиент (macroquad) и браузерный клиент (wasm).
set -euo pipefail
cd "$(dirname "$0")"

echo "==> Сервер (native)"
cargo build --release -p rounds_server

echo "==> Нативный клиент (Linux)"
cargo build --release -p rounds_native

# Кросс-компиляция под Windows (x86_64): cargo-zigbuild + zig в PATH или ZIG_DIR.
if [ -n "${ZIG_DIR:-}" ]; then
  PATH="$ZIG_DIR:$PATH"
fi
if command -v zig >/dev/null 2>&1 || [ -x "$HOME/tools/zig-linux-x86_64-0.13.0/zig" ]; then
  [ -x "$HOME/tools/zig-linux-x86_64-0.13.0/zig" ] && PATH="$HOME/tools/zig-linux-x86_64-0.13.0:$PATH"
  echo "==> Нативный клиент (Windows x86_64)"
  cargo zigbuild --release -p rounds_native --target x86_64-pc-windows-gnu
else
  echo "    (zig/cargo-zigbuild не найдены — пропускаю сборку Windows)"
fi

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

echo "==> Клиент (wasm32)"
cargo build --release -p rounds_client --target wasm32-unknown-unknown

echo "==> wasm-bindgen"
mkdir -p www
"$WB" --target web --out-dir www target/wasm32-unknown-unknown/release/rounds_client.wasm

echo
echo "Готово. Запуск:"
echo "  сервер + браузер:  ./run.sh [адрес:порт]  (по умолчанию 0.0.0.0:8790)"
echo "  нативный клиент:   ./target/release/rounds_native  (офлайн с ботами или online <адрес>)"
echo "  Windows:           target/x86_64-pc-windows-gnu/release/rounds_native.exe"