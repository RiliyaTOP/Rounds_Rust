//! Сетевой слой нативного клиента: WebSocket-поток в отдельном треде
//! + возможность поднять локальный сервер для оффлайн-игры с ботами.

use std::sync::mpsc as std_mpsc;
use std::sync::{Arc, Mutex};

use rounds_common::{ClientMsg, ServerMsg};

/// Статус соединения.
#[derive(Clone, Debug, PartialEq)]
pub enum NetStatus {
    Connecting,
    Online,
    Down(String),
}

/// Удобная обёртка над соединением: отправляем команды, читаем ответы.
pub struct Net {
    pub to_server: tokio::sync::mpsc::UnboundedSender<ClientMsg>,
    pub inbox: Arc<Mutex<Vec<ServerMsg>>>,
    pub status: Arc<Mutex<NetStatus>>,
}

impl Net {
    /// Отправить сообщение серверу (без блокировки).
    pub fn send(&self, msg: ClientMsg) {
        let _ = self.to_server.send(msg);
    }

    /// Забрать все накопленные сообщения сервера.
    pub fn drain(&self) -> Vec<ServerMsg> {
        let mut g = self.inbox.lock().unwrap();
        std::mem::take(&mut *g)
    }

    pub fn status(&self) -> NetStatus {
        self.status.lock().unwrap().clone()
    }
}

/// Поднимает локальный сервер Rounds на случайном свободном порту
/// (для оффлайн-режима с ботами). Возвращает номер порта.
pub fn start_local_server() -> u16 {
    let (tx, rx) = std_mpsc::channel();
    std::thread::Builder::new()
        .name("local-server".into())
        .spawn(move || {
            let rt = match tokio::runtime::Runtime::new() {
                Ok(rt) => rt,
                Err(e) => {
                    eprintln!("локальный сервер: рантайм: {}", e);
                    return;
                }
            };
            rt.block_on(async move {
                let lis = match tokio::net::TcpListener::bind("127.0.0.1:0").await {
                    Ok(l) => l,
                    Err(e) => {
                        eprintln!("локальный сервер: bind: {}", e);
                        return;
                    }
                };
                let port = lis.local_addr().map(|a| a.port()).unwrap_or(0);
                let _ = tx.send(port);
                if let Err(e) = rounds_server::serve(lis).await {
                    eprintln!("локальный сервер: {}", e);
                }
            });
        })
        .expect("не удалось запустить тред локального сервера");
    rx.recv().expect("локальный сервер не поднялся")
}

/// Подключается к серверу `host:port` и входит под именем `name`.
/// Работает в фоновом треде; результат — через каналы `Net`.
pub fn connect(host: String, name: String) -> Net {
    let (to_server, rx) = tokio::sync::mpsc::unbounded_channel::<ClientMsg>();
    let inbox: Arc<Mutex<Vec<ServerMsg>>> = Arc::new(Mutex::new(Vec::new()));
    let status: Arc<Mutex<NetStatus>> = Arc::new(Mutex::new(NetStatus::Connecting));

    let inbox2 = inbox.clone();
    let status2 = status.clone();

    std::thread::Builder::new()
        .name("net".into())
        .spawn(move || {
            let rt = match tokio::runtime::Runtime::new() {
                Ok(rt) => rt,
                Err(e) => {
                    *status2.lock().unwrap() = NetStatus::Down(format!("рантайм: {}", e));
                    return;
                }
            };
            rt.block_on(net_loop(host, name, rx, inbox2, status2));
        })
        .expect("не удалось запустить сетевой тред");

    Net { to_server, inbox, status }
}

async fn net_loop(
    host: String,
    name: String,
    mut rx: tokio::sync::mpsc::UnboundedReceiver<ClientMsg>,
    inbox: Arc<Mutex<Vec<ServerMsg>>>,
    status: Arc<Mutex<NetStatus>>,
) {
    use futures_util::{SinkExt, StreamExt};
    use tokio_tungstenite::tungstenite::Message;

    let url = format!("ws://{}/ws", host);
    let (mut ws, _) = match tokio_tungstenite::connect_async(&url).await {
        Ok(x) => x,
        Err(e) => {
            *status.lock().unwrap() = NetStatus::Down(format!("не удалось подключиться: {}", e));
            return;
        }
    };

    // первое сообщение — Join
    let join = serde_json::to_string(&ClientMsg::Join { name }).unwrap();
    if ws.send(Message::Text(join)).await.is_err() {
        *status.lock().unwrap() = NetStatus::Down("сервер закрыл соединение при входе".into());
        return;
    }
    *status.lock().unwrap() = NetStatus::Online;

    loop {
        tokio::select! {
            // команды от игры
            cmd = rx.recv() => {
                match cmd {
                    Some(c) => {
                        let s = match serde_json::to_string(&c) {
                            Ok(s) => s,
                            Err(_) => continue,
                        };
                        if ws.send(Message::Text(s)).await.is_err() {
                            break;
                        }
                    }
                    // отправитель dropped — игра закрылась
                    None => break,
                }
            }
            // сообщения от сервера
            msg = ws.next() => {
                match msg {
                    Some(Ok(Message::Text(t))) => {
                        if let Ok(m) = serde_json::from_str::<ServerMsg>(&t) {
                            inbox.lock().unwrap().push(m);
                        }
                    }
                    Some(Ok(Message::Close(_))) | None => break,
                    Some(Ok(_)) => {} // binary/ping/pong игнорируем
                    Some(Err(_)) => break,
                }
            }
        }
    }

    *status.lock().unwrap() = NetStatus::Down("соединение закрыто".into());
}