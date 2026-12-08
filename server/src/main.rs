//! Точка входа сервера: `rounds_server [адрес:порт]`.

#[tokio::main]
async fn main() {
    let args: Vec<String> = std::env::args().collect();
    let addr = args.get(1).map(|s| s.as_str()).unwrap_or("0.0.0.0:8790");
    if let Err(e) = rounds_server::run(addr).await {
        eprintln!("ошибка сервера: {}", e);
        std::process::exit(1);
    }
}