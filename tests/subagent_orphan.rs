//! A background subagent is its own process group, so only it can notice that its parent is gone.
#![cfg(unix)]
use rustix::process::{Pid, Signal, kill_process, test_kill_process};
use std::io::Read;
use std::process::{Command, Stdio};
use std::time::Duration;

#[test]
fn a_background_subagent_stops_when_the_process_that_started_it_exits() {
    let dir = std::env::temp_dir().join(format!("typo-orphan-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("agent")).unwrap();
    // An address nothing answers keeps the child retrying for about fourteen seconds.
    std::fs::write(
        dir.join("agent/models.json"),
        r#"{"providers":{"hang":{"baseUrl":"http://10.255.255.1:9/v1","api":"openai-completions","apiKey":"not-a-key","models":[{"id":"m"}]}}}"#,
    )
    .unwrap();
    // A shell plays the parent's part: it starts the real child with a background child's
    // environment, gives it work and exits, as /quit does.
    let script = r#"{ printf '%s\n' '{"id":"1","type":"prompt","message":"hi"}'; sleep 1; } | "$TYPO" --mode rpc --no-session --model hang/m >"$OUT" 2>&1 &
echo $!
sleep 2"#;
    let mut parent = Command::new("sh")
        .args(["-c", script])
        .current_dir(&dir)
        .env("TYPO", env!("CARGO_BIN_EXE_typo"))
        .env("OUT", dir.join("child.out"))
        .env("HOME", &dir)
        .env("TYPO_AGENT_DIR", dir.join("agent"))
        .env("TYPO_OFFLINE", "1")
        .env("TYPO_SUBAGENT_DEPTH", "1")
        .env("TYPO_SUBAGENT_DETACHED", "1")
        .env("TYPO_SUBAGENT_RESULT_FILE", dir.join("result.json"))
        .env_remove("HTTP_PROXY")
        .env_remove("HTTPS_PROXY")
        .env_remove("ALL_PROXY")
        .env_remove("http_proxy")
        .env_remove("https_proxy")
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut line = String::new();
    let mut stdout = parent.stdout.take().unwrap();
    let mut byte = [0];
    while stdout.read(&mut byte).unwrap() == 1 && byte[0] != b'\n' {
        line.push(byte[0] as char);
    }
    let child = Pid::from_raw(line.trim().parse().unwrap()).unwrap();
    std::thread::sleep(Duration::from_millis(500));
    assert!(test_kill_process(child).is_ok(), "the child is running: {:?}", std::fs::read_to_string(dir.join("child.out")));
    assert!(parent.wait().unwrap().success());
    let gone = (0..50).any(|_| {
        let zombie = std::fs::read_to_string(format!("/proc/{}/stat", child.as_raw_nonzero())).is_ok_and(|s| s.contains(") Z "));
        zombie || test_kill_process(child).is_err() || { std::thread::sleep(Duration::from_millis(100)); false }
    });
    let _ = kill_process(child, Signal::KILL);
    assert!(gone, "the child outlived its parent: {:?}", std::fs::read_to_string(dir.join("child.out")));
    let _ = std::fs::remove_dir_all(&dir);
}
