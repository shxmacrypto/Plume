// A stand-in for PlumeSetup.exe, for test_apps_page.py only (built there with rustc): it notes its arguments in
// fake-calls.txt, then, a second and a half later, writes (--install) or deletes (--uninstall) an empty "program" next to
// itself. With a file fake-fails.txt that names the app, it fails (code 2). While there is a file fake-asks.txt, a removal
// waits, as the real one does for an answer to its question. The programs it writes cannot run.
use std::{fs, io::Write, time::Duration};

fn main() {
    let dir = std::env::current_exe().unwrap().parent().unwrap().to_path_buf();
    let args: Vec<String> = std::env::args().skip(1).collect();
    if let Ok(mut f) = fs::OpenOptions::new().create(true).append(true).open(dir.join("fake-calls.txt")) {
        let _ = writeln!(f, "{}", args.join(" "));
    }
    let [what, key] = &args[..] else { std::process::exit(1) };
    std::thread::sleep(Duration::from_millis(1500));
    while what == "--uninstall" && dir.join("fake-asks.txt").is_file() {
        std::thread::sleep(Duration::from_millis(100));
    }
    if fs::read_to_string(dir.join("fake-fails.txt")).is_ok_and(|t| t.trim() == key) {
        std::process::exit(2);
    }
    let program = dir.join(if key == "web" { "plume.exe".to_string() } else { format!("plume-{key}.exe") });
    let done = match what.as_str() {
        "--install" => fs::write(program, b"not a program").is_ok(),
        "--uninstall" => fs::remove_file(program).is_ok(),
        _ => false,
    };
    std::process::exit(if done { 0 } else { 1 });
}
