#[cfg(windows)]
fn main() {
    let words: Vec<String> = std::env::args().skip(1).collect();
    std::process::exit(winime::win::command(&words));
}

#[cfg(not(windows))]
fn main() {
    eprintln!("winimectl runs on Windows");
    std::process::exit(2);
}
