//! Rounds 3D сервер: WebSocket-матчмейкинг и авторитарная симуляция.
//! Используется и как отдельный бинарник, и встраивается в нативный клиент (оффлайн-режим).

mod room;

use std::sync::Arc;
use std::sync::Mutex;
use std::time::Duration;

use base64::Engine as _;
use sha1::{Digest, Sha1};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::mpsc;

use rounds_common::{ClientMsg, ServerMsg, TICK};
pub use room::Room;

const WS_GUID: &str = "258EAFA5-E914-47DA-95CA-C5AB0DC85B11";
const MAX_MSG: usize = 1 << 20;

/// Захват мьютекса комнаты, устойчивый к отравлению: если один поток
/// паникнул во время блокировки, остальные всё равно могут работать
/// (иначе паника одного обработчика роняла бы всех клиентов).
fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// Поднимает сервер на указанном адресе и работает, пока слушатель жив.
/// Возвращает забинченный адрес (полезно при порте 0).
pub async fn run(addr: &str) -> std::io::Result<()> {
    let listener = TcpListener::bind(addr).await?;
    let bound = listener.local_addr()?;
    println!("Rounds 3D сервер: {}", bound);
    serve(listener).await
}

/// Сервер на уже забинченном слушателе.
pub async fn serve(listener: TcpListener) -> std::io::Result<()> {
    let room: Arc<Mutex<Room>> = Arc::new(Mutex::new(Room::new(
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos() as u64)
            .unwrap_or(42),
    )));

    // цикл симуляции 30 Гц
    {
        let room = room.clone();
        tokio::spawn(async move {
            let mut acc = 0f64;
            let mut last = tokio::time::Instant::now();
            loop {
                tokio::time::sleep(Duration::from_millis(8)).await;
                let now = tokio::time::Instant::now();
                acc += last.elapsed().as_secs_f64();
                last = now;
                let mut r = lock(&room);
                while acc >= TICK as f64 {
                    acc -= TICK as f64;
                    r.tick(TICK);
                }
                if r.phase != room::Phase::Lobby {
                    r.send_state();
                }
            }
        });
    }

    loop {
        let (stream, peer) = match listener.accept().await {
            Ok(x) => x,
            Err(e) => {
                eprintln!("accept: {}", e);
                continue;
            }
        };
        let room = room.clone();
        tokio::spawn(async move {
            if let Err(e) = handle_conn(stream, peer, room).await {
                eprintln!("{}: {}", peer, e);
            }
        });
    }
}

async fn handle_conn(
    mut stream: TcpStream,
    _peer: std::net::SocketAddr,
    room: Arc<Mutex<Room>>,
) -> Result<(), String> {
    // --- читаем HTTP-запрос ---
    let mut buf = Vec::with_capacity(4096);
    let mut tmp = [0u8; 1024];
    let head_end = loop {
        let n = stream.read(&mut tmp).await.map_err(|e| e.to_string())?;
        if n == 0 {
            return Ok(());
        }
        buf.extend_from_slice(&tmp[..n]);
        if let Some(pos) = find(&buf, b"\r\n\r\n") {
            break pos + 4;
        }
        if buf.len() > 65536 {
            return Err("запрос слишком большой".into());
        }
    };
    let head = String::from_utf8_lossy(&buf[..head_end]).to_string();
    let rest = buf[head_end..].to_vec();

    let mut lines = head.lines();
    let request = lines.next().unwrap_or("");
    let mut parts = request.split(' ');
    let method = parts.next().unwrap_or("");
    let path = parts.next().unwrap_or("/");
    let mut ws_key = String::new();
    for l in lines {
        if let Some((k, v)) = l.split_once(':') {
            if k.trim().eq_ignore_ascii_case("sec-websocket-key") {
                ws_key = v.trim().to_string();
            }
        }
    }

    if path == "/ws" && method == "GET" && !ws_key.is_empty() {
        // --- WebSocket handshake ---
        let mut h = Sha1::new();
        h.update(ws_key.as_bytes());
        h.update(WS_GUID.as_bytes());
        let accept = base64::engine::general_purpose::STANDARD.encode(h.finalize());
        let resp = format!(
            "HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Accept: {}\r\n\r\n",
            accept
        );
        stream.write_all(resp.as_bytes()).await.map_err(|e| e.to_string())?;
        return ws_session(stream, rest, room).await;
    }

    // --- статика ---
    serve_static(&mut stream, path).await
}

fn find(hay: &[u8], needle: &[u8]) -> Option<usize> {
    hay.windows(needle.len()).position(|w| w == needle)
}

async fn serve_static(stream: &mut TcpStream, path: &str) -> Result<(), String> {
    let path = path.split('?').next().unwrap_or("/");
    let path = if path == "/" { "/index.html" } else { path };
    if path.contains("..") || path.contains('\0') {
        let _ = stream
            .write_all(b"HTTP/1.1 403 Forbidden\r\nContent-Length: 0\r\n\r\n")
            .await;
        return Ok(());
    }
    let full = format!("www{}", path);
    match std::fs::read(&full) {
        Ok(data) => {
            let ct = match path.rsplit_once('.') {
                Some((_, ext)) => match ext {
                    "html" => "text/html; charset=utf-8",
                    "js" => "text/javascript; charset=utf-8",
                    "wasm" => "application/wasm",
                    "css" => "text/css; charset=utf-8",
                    "json" => "application/json",
                    "png" => "image/png",
                    "ico" => "image/x-icon",
                    "mp3" => "audio/mpeg",
                    "ogg" => "audio/ogg",
                    _ => "application/octet-stream",
                },
                None => "application/octet-stream",
            };
            let head = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: {}\r\nContent-Length: {}\r\nCache-Control: no-cache\r\n\r\n",
                ct,
                data.len()
            );
            stream.write_all(head.as_bytes()).await.map_err(|e| e.to_string())?;
            stream.write_all(&data).await.map_err(|e| e.to_string())?;
        }
        Err(_) => {
            let _ = stream
                .write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\n\r\n")
                .await;
        }
    }
    Ok(())
}

// ============================ WebSocket ============================

/// Сессия одного клиента: чтение фреймов, отправка через канал.
async fn ws_session(
    mut stream: TcpStream,
    mut initial: Vec<u8>,
    room: Arc<Mutex<Room>>,
) -> Result<(), String> {
    // первое сообщение обязательно Join
    let first = read_message(&mut stream, &mut initial).await?.ok_or("закрыто до Join")?;
    let msg: ClientMsg = serde_json::from_slice(&first).map_err(|e| e.to_string())?;
    let (tx, mut rx) = mpsc::unbounded_channel::<String>();
    let id = match msg {
        ClientMsg::Join { name } => lock(&room).add_client(name, tx),
        _ => return Err("ожидался Join".into()),
    };

    // сказать клиенту его id и разослать лобби
    let tx = lock(&room).clients.get(&id).and_then(|c| c.tx.clone()).unwrap();
    let joined = serde_json::to_string(&ServerMsg::Joined { id }).unwrap();
    let _ = tx.send(joined);
    {
        let mut r = lock(&room);
        let s = r.lobby_json(id);
        let _ = tx.send(s);
        r.broadcast_lobby();
    }

    let mut empty = Vec::new();
    let result = loop {
        tokio::select! {
            // исходящие от комнаты
            out = rx.recv() => {
                match out {
                    Some(s) => {
                        if ws_write(&mut stream, s.as_bytes()).await.is_err() {
                            break Ok(());
                        }
                    }
                    None => break Ok(()),
                }
            }
            // входящие от клиента
            m = read_message(&mut stream, &mut empty) => {
                match m {
                    Ok(Some(data)) => {
                        if let Ok(msg) = serde_json::from_slice::<ClientMsg>(&data) {
                            let lobby_dirty = lock(&room).handle(id, msg);
                            if lobby_dirty {
                                lock(&room).broadcast_lobby();
                            }
                        }
                    }
                    Ok(None) => break Ok(()),
                    Err(e) => break Err(e),
                }
            }
        }
    };

    lock(&room).remove_client(id);
    lock(&room).broadcast_lobby();
    let _ = stream.shutdown().await;
    result
}

/// Читает одно полное текстовое сообщение (сборка continuation-фрагментов).
async fn read_message(stream: &mut TcpStream, initial: &mut Vec<u8>) -> Result<Option<Vec<u8>>, String> {
    let mut pending: Vec<u8> = std::mem::take(initial);
    loop {
        let (fin, op, payload) = read_frame(stream, &mut pending).await?;
        if op == 0x8 {
            // close
            let _ = ws_write(stream, &[0x88, 0x00]).await;
            return Ok(None);
        }
        if op == 0x9 {
            // ping -> pong
            let mut h = vec![0x8A, payload.len() as u8];
            h.extend_from_slice(&payload);
            let _ = stream.write_all(&h).await;
            continue;
        }
        if op == 0xA {
            continue; // pong
        }
        pending.extend_from_slice(&payload);
        if pending.len() > MAX_MSG {
            return Err("сообщение слишком большое".into());
        }
        if fin {
            let data = std::mem::take(&mut pending);
            return Ok(Some(data));
        }
    }
}

/// Читает один фрейм из потока (буфер недопрочитанных байтов в `buf`).
async fn read_frame(stream: &mut TcpStream, buf: &mut Vec<u8>) -> Result<(bool, u8, Vec<u8>), String> {
    loop {
        if buf.len() >= 2 {
            let b0 = buf[0];
            let b1 = buf[1];
            let fin = b0 & 0x80 != 0;
            let op = b0 & 0x0f;
            let masked = b1 & 0x80 != 0;
            let mut len = (b1 & 0x7f) as u64;
            let mut off = 2usize;
            if len == 126 {
                if buf.len() < 4 {
                    pull(stream, buf).await?;
                    continue;
                }
                len = u16::from_be_bytes([buf[2], buf[3]]) as u64;
                off = 4;
            } else if len == 127 {
                if buf.len() < 10 {
                    pull(stream, buf).await?;
                    continue;
                }
                len = u64::from_be_bytes([
                    buf[2], buf[3], buf[4], buf[5], buf[6], buf[7], buf[8], buf[9],
                ]);
                off = 10;
            }
            let mut mask = [0u8; 4];
            if masked {
                if buf.len() < off + 4 {
                    pull(stream, buf).await?;
                    continue;
                }
                mask.copy_from_slice(&buf[off..off + 4]);
                off += 4;
            }
            if len > MAX_MSG as u64 {
                return Err("фрейм слишком большой".into());
            }
            if buf.len() < off + len as usize {
                pull(stream, buf).await?;
                continue;
            }
            let mut payload = buf[off..off + len as usize].to_vec();
            if masked {
                for (i, b) in payload.iter_mut().enumerate() {
                    *b ^= mask[i & 3];
                }
            }
            buf.drain(..off + len as usize);
            return Ok((fin, op, payload));
        }
        pull(stream, buf).await?;
    }
}

async fn pull(stream: &mut TcpStream, buf: &mut Vec<u8>) -> Result<(), String> {
    let mut tmp = [0u8; 4096];
    let n = stream.read(&mut tmp).await.map_err(|e| e.to_string())?;
    if n == 0 {
        return Err("соединение закрыто".into());
    }
    buf.extend_from_slice(&tmp[..n]);
    Ok(())
}

/// Отправка одного текстового фрейма (без маски, серверная сторона).
async fn ws_write(stream: &mut TcpStream, data: &[u8]) -> Result<(), String> {
    let mut head: Vec<u8> = vec![0x81];
    let n = data.len();
    if n < 126 {
        head.push(n as u8);
    } else if n < 65536 {
        head.push(126);
        head.extend_from_slice(&(n as u16).to_be_bytes());
    } else {
        head.push(127);
        head.extend_from_slice(&(n as u64).to_be_bytes());
    }
    let mut out = Vec::with_capacity(head.len() + n);
    out.extend_from_slice(&head);
    out.extend_from_slice(data);
    stream.write_all(&out).await.map_err(|e| e.to_string())
}