//! Opt-in acceptance test against the generated standalone file, not a dev server.
use std::{
    env, fs,
    io::{BufRead, BufReader},
    path::Path,
    process::{Command, Stdio},
    sync::mpsc,
    thread,
    time::Duration,
};

#[test]
#[ignore = "requires a built playground and PLAYGROUND_CHROME"]
fn offline_browser_replay() {
    let browser = env::var_os("PLAYGROUND_CHROME").expect("set PLAYGROUND_CHROME");
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let target =
        env::var_os("CARGO_TARGET_DIR").map_or_else(|| root.join("target"), |path| root.join(path));
    let page = fs::read_to_string(target.join("gewylang-playground/index.html")).unwrap();
    let check = page.replace("</body>", include_str!("interaction.html"));
    let dir = env::temp_dir().join(format!("gewylang-browser-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    let html = dir.join("check.html");
    fs::write(&html, check).unwrap();
    let mut browser = Command::new(browser)
        .args([
            "--headless",
            "--disable-background-networking",
            "--disable-component-update",
            "--disable-sync",
            "--no-first-run",
            "--disable-gpu",
            "--enable-logging=stderr",
        ])
        .arg(format!("--user-data-dir={}", dir.join("profile").display()))
        .arg(&html)
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    // A DOM dump can finish before even the first asynchronous Worker message.
    let stderr = browser.stderr.take().unwrap();
    let (tx, rx) = mpsc::channel();
    thread::spawn(move || {
        for line in BufReader::new(stderr).lines().map_while(Result::ok) {
            if line.contains("GEWYLANG_CHECK:") {
                let _ = tx.send(line);
            }
        }
    });
    let result = rx.recv_timeout(Duration::from_secs(20));
    let _ = browser.kill();
    let _ = browser.wait();
    let _ = fs::remove_dir_all(dir);
    let result = result.expect("browser did not finish the replay checks");
    assert!(result.contains("GEWYLANG_CHECK:passed"), "{result}");
}
