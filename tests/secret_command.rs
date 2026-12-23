//! `typo secret` end to end through the real binary, with a private config directory.
use std::io::Write;
use std::process::{Command, Output, Stdio};

fn typo(folder: &std::path::Path, args: &[&str], input: Option<&str>) -> Output {
    let mut child = Command::new(env!("CARGO_BIN_EXE_typo"))
        .args(args)
        .env("TYPO_AGENT_DIR", folder.join("agent"))
        .env("HOME", folder)
        .env("TYPO_OFFLINE", "1")
        .env_remove("DEMO_SECRET_KEY")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    if let Some(input) = input {
        // A command that rejects its arguments can exit before reading; callers check its output.
        if let Err(error) = child.stdin.take().unwrap().write_all(input.as_bytes()) {
            assert_eq!(error.kind(), std::io::ErrorKind::BrokenPipe);
        }
    } else {
        drop(child.stdin.take());
    }
    child.wait_with_output().unwrap()
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

fn scratch(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("typo-secret-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn values_go_in_by_stdin_and_never_come_back_out_in_listings() {
    let dir = scratch("list");
    let stored = typo(&dir, &["secret", "set", "DOCS_TOKEN", "--stdin"], Some("tok-abc-123\n"));
    assert!(stored.status.success(), "{}", text(&stored.stderr));
    let message = text(&stored.stdout);
    assert!(message.contains("Stored DOCS_TOKEN (11 characters)"), "{message}");
    assert!(!message.contains("tok-abc-123"));

    let listing = typo(&dir, &["secret", "list"], None);
    let listing = text(&listing.stdout);
    assert!(listing.contains("DOCS_TOKEN  11 characters"), "{listing}");
    assert!(!listing.contains("tok-abc-123"));
    let json = text(&typo(&dir, &["secret", "list", "--json"], None).stdout);
    assert!(json.contains("\"name\":\"DOCS_TOKEN\"") && !json.contains("tok-abc-123"), "{json}");

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(dir.join("agent/secrets.json")).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn get_prints_to_a_pipe_and_missing_or_invalid_names_fail() {
    let dir = scratch("get");
    typo(&dir, &["secret", "set", "API_KEY", "--stdin"], Some("value with spaces\n\nsecond line"));
    let got = typo(&dir, &["secret", "get", "API_KEY"], None);
    assert_eq!(text(&got.stdout), "value with spaces\n\nsecond line");
    assert!(!typo(&dir, &["secret", "get", "NOPE"], None).status.success());
    let bad = typo(&dir, &["secret", "set", "1bad", "--stdin"], Some("x"));
    assert!(!bad.status.success());
    assert!(text(&bad.stderr).contains("letters, digits and underscores"));
    let empty = typo(&dir, &["secret", "set", "EMPTY", "--stdin"], Some("\n"));
    assert!(!empty.status.success());
    let removed = typo(&dir, &["secret", "rm", "API_KEY"], None);
    assert!(removed.status.success());
    assert!(!typo(&dir, &["secret", "rm", "API_KEY"], None).status.success());
    let _ = std::fs::remove_dir_all(&dir);
}

#[cfg(unix)]
#[test]
fn run_puts_secrets_in_the_environment_and_passes_the_exit_code_through() {
    let dir = scratch("run");
    typo(&dir, &["secret", "set", "GITHUB_TOKEN", "--stdin"], Some("ghp_secret\n"));
    let ran = typo(&dir, &["secret", "run", "GITHUB_TOKEN", "--", "sh", "-c", "printf %s \"$GITHUB_TOKEN\""], None);
    assert_eq!(text(&ran.stdout), "ghp_secret");
    let renamed = typo(&dir, &["secret", "run", "GH_TOKEN=GITHUB_TOKEN", "--", "sh", "-c", "printf %s \"$GH_TOKEN\""], None);
    assert_eq!(text(&renamed.stdout), "ghp_secret");
    let failed = typo(&dir, &["secret", "run", "GITHUB_TOKEN", "--", "sh", "-c", "exit 7"], None);
    assert_eq!(failed.status.code(), Some(7));
    let missing = typo(&dir, &["secret", "run", "ABSENT", "--", "true"], None);
    assert!(!missing.status.success());
    assert!(text(&missing.stderr).contains("No secret named ABSENT"));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn config_values_fall_back_to_the_vault_when_the_environment_lacks_them() {
    let dir = scratch("fallback");
    std::fs::create_dir_all(dir.join("agent")).unwrap();
    std::fs::write(
        dir.join("agent/models.json"),
        r#"{"providers":{"demo":{"baseUrl":"http://127.0.0.1:9/v1","api":"openai-completions","apiKey":"$DEMO_SECRET_KEY","models":[{"id":"m","contextWindow":8000,"maxTokens":1000}]}}}"#,
    )
    .unwrap();
    let before = typo(&dir, &["auth", "print-api-key", "--provider", "demo"], None);
    assert!(!before.status.success());
    typo(&dir, &["secret", "set", "DEMO_SECRET_KEY", "--stdin"], Some("from-the-vault\n"));
    let after = typo(&dir, &["auth", "print-api-key", "--provider", "demo"], None);
    assert_eq!(text(&after.stdout).trim(), "from-the-vault", "{}", text(&after.stderr));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_guide_lists_topics_and_rejects_unknown_ones() {
    let dir = scratch("guide");
    let index = typo(&dir, &["guide"], None);
    assert!(text(&index.stdout).contains("typo guide <topic>"));
    let secrets = text(&typo(&dir, &["guide", "secrets"], None).stdout);
    assert!(secrets.contains("typo secret set") && secrets.contains("never ask the user"), "{secrets}");
    let unknown = typo(&dir, &["guide", "nope"], None);
    assert!(!unknown.status.success());
    assert!(text(&unknown.stderr).contains("Topics:"));
    let _ = std::fs::remove_dir_all(&dir);
}

/// Types at the hidden prompt of `typo secret set NAME` on a real terminal. The same shell then
/// reads whatever is left in the terminal, as the user's shell would, and reports its modes.
#[cfg(unix)]
fn at_the_prompt(folder: &std::path::Path, name: &str, typed: &[u8]) -> String {
    const DRIVER: &str = r#"
import os, pty, select, signal, sys, time
exe, name = sys.argv[1:]
typed = sys.stdin.buffer.read()
script = '"$0" secret set "$1"; echo "EXIT:$?"; IFS= read -r -t 1 rest; echo "LEFT:$rest:"; echo "MODES: $(stty -a | tr "\n" " ") "'
pid, fd = pty.fork()
if pid == 0:
    os.execvp('bash', ['bash', '--norc', '-c', script, exe, name])
out, sent, deadline = b'', False, time.time() + 20
while time.time() < deadline:
    want = [fd] if sent and typed else []
    readable, writable, _ = select.select([fd], want, [], 0.05)
    if readable:
        try:
            data = os.read(fd, 4096)
        except OSError:
            break
        if not data:
            break
        out += data
    if writable:
        typed = typed[os.write(fd, typed[:512]):]
    if not sent and b'hidden): ' in out:
        sent = True
else:
    os.killpg(pid, signal.SIGKILL)
    out += b'TIMEOUT'
os.waitpid(pid, 0)
sys.stdout.buffer.write(out)
"#;
    let mut child = Command::new("python3")
        .args(["-I", "-c", DRIVER, env!("CARGO_BIN_EXE_typo"), name])
        .env("TYPO_AGENT_DIR", folder.join("agent"))
        .env("HOME", folder)
        .env("TYPO_OFFLINE", "1")
        .current_dir(folder)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    child.stdin.take().unwrap().write_all(typed).unwrap();
    text(&child.wait_with_output().unwrap().stdout)
}

#[cfg(unix)]
fn terminal_is_restored(screen: &str) -> bool {
    screen.contains(" icanon ") && screen.contains(" echo ")
}

#[cfg(unix)]
#[test]
fn the_hidden_prompt_keeps_a_value_longer_than_a_terminal_line() {
    let dir = scratch("long");
    let value = "k".repeat(6000);
    let screen = at_the_prompt(&dir, "LONG", format!("{value}\r").as_bytes());
    assert!(screen.contains("Stored LONG (6000 characters)"), "{screen}");
    assert!(!screen.contains("kkkk"), "echoed: {screen}");
    assert_eq!(text(&typo(&dir, &["secret", "get", "LONG"], None).stdout), value);
    assert!(terminal_is_restored(&screen), "{screen}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[cfg(unix)]
#[test]
fn ctrl_c_cancels_the_hidden_prompt_without_waiting_for_enter() {
    let dir = scratch("cancel");
    let screen = at_the_prompt(&dir, "NOPE", b"half-typed\x03");
    assert!(screen.contains("Cancelled.") && !screen.contains("TIMEOUT"), "{screen}");
    assert!(!screen.contains("half-typed"), "{screen}");
    assert!(!typo(&dir, &["secret", "get", "NOPE"], None).status.success());
    assert!(terminal_is_restored(&screen), "{screen}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[cfg(unix)]
#[test]
fn the_hidden_prompt_still_edits_the_line() {
    let dir = scratch("editing");
    // Ctrl+U clears, Backspace removes one character (not one byte), Ctrl+D also finishes.
    for (name, typed) in [("ENTER", "wrong\x15s3cretX\x7fé\x08-ok\r"), ("EOF", "s3cret-ok\x04")] {
        let screen = at_the_prompt(&dir, name, typed.as_bytes());
        assert!(screen.contains(&format!("Stored {name} (9 characters)")), "{screen}");
        assert_eq!(text(&typo(&dir, &["secret", "get", name], None).stdout), "s3cret-ok");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[cfg(unix)]
#[test]
fn a_pasted_value_with_several_lines_is_refused_and_none_of_it_reaches_the_shell() {
    let dir = scratch("multiline");
    // Longer than one read, so part of the paste is still in the terminal at the first newline.
    let paste = format!("-----BEGIN KEY-----\nLEAKED-{}\n-----END KEY-----\n", "z".repeat(9000));
    let screen = at_the_prompt(&dir, "KEY", paste.as_bytes());
    assert!(screen.contains("more than one line") && screen.contains("--stdin"), "{screen}");
    assert!(screen.contains("LEFT::") && !screen.contains("LEAKED"), "{screen}");
    assert!(!typo(&dir, &["secret", "get", "KEY"], None).status.success());
    assert!(terminal_is_restored(&screen), "{screen}");

    // A single pasted line that ends in CR LF is still one line.
    let screen = at_the_prompt(&dir, "ONE", b"only-line\r\n");
    assert!(screen.contains("Stored ONE (9 characters)"), "{screen}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// Runs `command` through RPC `bash` and returns the messages kept for the model.
#[cfg(unix)]
fn recorded_bash(folder: &std::path::Path, command: &str) -> String {
    use std::io::BufRead;
    let mut child = Command::new(env!("CARGO_BIN_EXE_typo"))
        .args(["--mode", "rpc", "--no-session", "--no-approve"])
        .env("TYPO_AGENT_DIR", folder.join("agent"))
        .env("HOME", folder)
        .env("TYPO_OFFLINE", "1")
        .current_dir(folder)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut input = child.stdin.take().unwrap();
    let mut output = std::io::BufReader::new(child.stdout.take().unwrap()).lines();
    let mut request = |request: json::JsonValue| {
        writeln!(input, "{}", request.dump()).unwrap();
        loop {
            let line = json::parse(&output.next().unwrap().unwrap()).unwrap();
            if line["type"] == "response" && line["id"] == request["id"] {
                assert_eq!(line["success"], true, "{line}");
                return line;
            }
        }
    };
    request(json::object! {"type":"bash",id:"run",command:command});
    let messages = request(json::object! {"type":"get_messages",id:"read"})["data"]["messages"].dump();
    drop(input);
    child.wait().unwrap();
    messages
}

#[cfg(unix)]
#[test]
fn output_of_a_user_bash_command_is_redacted_before_it_is_kept() {
    let dir = scratch("userbash");
    typo(&dir, &["secret", "set", "DEPLOY_TOKEN", "--stdin"], Some("tok-user-bash-7731\n"));
    let command = format!("'{}' secret run DEPLOY_TOKEN -- printenv DEPLOY_TOKEN", env!("CARGO_BIN_EXE_typo"));
    let kept = recorded_bash(&dir, &command);
    assert!(kept.contains("[secret DEPLOY_TOKEN]"), "{kept}");
    assert!(!kept.contains("tok-user-bash-7731"), "{kept}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[cfg(unix)]
#[test]
fn overlapping_secrets_leave_no_part_of_either_behind() {
    let dir = scratch("overlap");
    for (name, value) in [
        ("SHORT", "sk-overlap-1234"),
        ("LONG", "sk-overlap-1234-remainder"),
        ("HEAD", "qrstuvwx5678"),
        ("TAIL", "5678ghijklmn"),
    ] {
        typo(&dir, &["secret", "set", name, "--stdin"], Some(value));
    }
    std::fs::write(
        dir.join("leak.txt"),
        "a=sk-overlap-1234-remainder b=sk-overlap-1234 c=qrstuvwx5678ghijklmn d=sk-overlap-1234sk-overlap-1234",
    )
    .unwrap();
    let kept = recorded_bash(&dir, "cat leak.txt");
    assert!(
        kept.contains(r#""output":"a=[secret LONG] b=[secret SHORT] c=[secret HEAD] d=[secret SHORT][secret SHORT]""#),
        "{kept}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[cfg(unix)]
#[test]
fn a_linked_vault_stays_a_link_and_a_dangling_one_is_left_alone() {
    let dir = scratch("linked");
    let (vault, target) = (dir.join("agent/secrets.json"), dir.join("dotfiles/secrets.json"));
    std::fs::create_dir_all(dir.join("agent")).unwrap();
    std::fs::create_dir_all(dir.join("dotfiles")).unwrap();
    std::fs::write(&target, "{}").unwrap();
    std::os::unix::fs::symlink("../dotfiles/secrets.json", &vault).unwrap();
    let stored = typo(&dir, &["secret", "set", "LINKED", "--stdin"], Some("linked-value"));
    assert!(stored.status.success(), "{}", text(&stored.stderr));
    assert!(vault.is_symlink(), "the link was replaced by a file");
    assert!(std::fs::read_to_string(&target).unwrap().contains("linked-value"));

    std::fs::remove_file(&target).unwrap();
    let refused = typo(&dir, &["secret", "set", "LOST", "--stdin"], Some("lost-value"));
    assert!(!refused.status.success());
    assert!(text(&refused.stderr).contains("link to a missing file"), "{}", text(&refused.stderr));
    assert!(vault.is_symlink() && !target.exists());
    let _ = std::fs::remove_dir_all(&dir);
}

#[cfg(unix)]
#[test]
fn a_shell_timeout_error_does_not_carry_a_vault_value() {
    let folder = std::env::temp_dir().join(format!("typo-secret-timeout-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    let agent = folder.join("agent");
    std::fs::create_dir_all(&agent).unwrap();
    std::fs::write(agent.join("secrets.json"), r#"{"TOK":{"value":"sk-timeout-VALUE-12345"}}"#).unwrap();
    let mut child = Command::new(env!("CARGO_BIN_EXE_typo"))
        .args(["mcp", "serve", "--offline", "--no-approve"])
        .env("TYPO_AGENT_DIR", &agent)
        .env("HOME", &folder)
        .current_dir(&folder)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let command = format!("'{}' secret run TOK -- sh -c 'echo \"$TOK\"; sleep 30'", env!("CARGO_BIN_EXE_typo"));
    let requests = [
        json::object! {jsonrpc:"2.0", id:1, method:"initialize", params:{protocolVersion:"2025-06-18", capabilities:{}, clientInfo:{name:"t", version:"1"}}},
        json::object! {jsonrpc:"2.0", method:"notifications/initialized"},
        json::object! {jsonrpc:"2.0", id:2, method:"tools/call", params:{name:"bash", arguments:{command:command, timeout:3}}},
    ];
    let input = requests.map(|r| r.dump()).join("\n");
    // Keep stdin open until the call is answered: after EOF the server cancels what is still
    // running, and a cancelled call gets no reply.
    let mut stdin = child.stdin.take().unwrap();
    stdin.write_all(format!("{input}\n").as_bytes()).unwrap();
    let mut replies = String::new();
    for line in std::io::BufRead::lines(std::io::BufReader::new(child.stdout.take().unwrap())) {
        let line = line.unwrap();
        replies.push_str(&line);
        replies.push('\n');
        if json::parse(&line).is_ok_and(|reply| reply["id"] == 2) {
            break;
        }
    }
    drop(stdin);
    child.wait().unwrap();
    std::fs::remove_dir_all(folder).unwrap();
    assert!(replies.contains("timed out"), "{replies}");
    // The value was printed before the timeout, so the reply shows that it was replaced.
    assert!(replies.contains("[secret TOK]"), "{replies}");
    assert!(!replies.contains("sk-timeout-VALUE-12345"), "{replies}");
}
