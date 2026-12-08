#!/usr/bin/env bash
# Запуск сервера Rounds 3D: раздача клиента + WebSocket-матчмейкинг.
cd "$(dirname "$0")"
exec ./target/release/rounds_server "${1:-0.0.0.0:8790}"