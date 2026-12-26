#![windows_subsystem = "windows"]

#[cfg(windows)]
fn main() {
    winime::win::run();
}

#[cfg(not(windows))]
fn main() {
    eprintln!("WinIME runs on Windows");
    std::process::exit(2);
}
