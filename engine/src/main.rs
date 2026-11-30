fn main() {
    if let Err(error) = chess_engine::uci::run() {
        eprintln!("chess-engine: {error}");
        std::process::exit(1);
    }
}
