#![cfg(unix)]
use std::{fs, os::unix::fs::PermissionsExt, process::Command};

#[test]
fn openrouter_tool_round_trip() {
    let dir = std::env::temp_dir().join(format!("pi-port-round-trip-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    let curl = dir.join("curl");
    fs::write(&curl,r#"#!/bin/sh
set -eu
if [ -e first-request ]; then
  cat > second-request
  printf 'data: %s\n\n' '{"choices":[{"delta":{"content":"done"},"finish_reason":"stop"}]}'
else
  cat > first-request
  printf 'data: %s\n\n' '{"choices":[{"delta":{"content":null,"tool_calls":[{"id":"call-1","type":"function","function":{"name":"write","arguments":"{\"path\":\"sub/file\",\"content\":\"hello\"}"},"index":0}]},"finish_reason":"tool_calls"}]}'
fi
"#).unwrap();
    fs::set_permissions(&curl, fs::Permissions::from_mode(0o700)).unwrap();
    let result = Command::new(env!("CARGO_BIN_EXE_pi-port"))
        .args([
            "-p",
            "--provider",
            "openrouter",
            "--model",
            "openrouter/auto",
            "--tools",
            "write",
            "create file",
        ])
        .env("HOME", &dir)
        .env("PI_CODING_AGENT_DIR", dir.join("agent"))
        .current_dir(&dir)
        .env("PATH", format!("{}:/usr/bin:/bin", dir.display()))
        .env("OPENROUTER_API_KEY", "fixture")
        .output()
        .unwrap();
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    assert_eq!(result.stdout, b"done\n");
    assert_eq!(fs::read(dir.join("sub/file")).unwrap(), b"hello");
    let config = fs::read_to_string(dir.join("second-request")).unwrap();
    let payload = json::parse(
        config
            .lines()
            .find_map(|l| l.strip_prefix("data-binary = "))
            .unwrap(),
    )
    .unwrap();
    let request = json::parse(payload.as_str().unwrap()).unwrap();
    assert_eq!(request["tools"].len(), 1);
    assert_eq!(request["tools"][0]["function"]["name"], "write");
    assert_eq!(request["messages"][3]["tool_call_id"], "call-1");
    assert_eq!(
        request["messages"][3]["content"],
        "Successfully wrote to sub/file"
    );
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn attachments_and_stdin_only_accompany_the_first_turn() {
    use std::{io::Write, process::Stdio};
    let dir = std::env::temp_dir().join(format!("pi-port-multiple-turns-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    fs::write(dir.join("notes"), b"\xef\xbb\xbfnotes").unwrap();
    fs::write(dir.join("empty"), []).unwrap();
    use base64::{Engine, engine::general_purpose::STANDARD};
    let picture = "R0lGODlhAQABAIAAAAAAAP///ywAAAAAAQABAAACAUwAOw==";
    let original = "iVBORw0KGgoAAAANSUhEUgAAAAIAAAABCAIAAAB7QOjdAAAADUlEQVR4nGP4z8AARAAI/gH/xp559wAAAABJRU5ErkJggg==";
    let resized = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAAEElEQVR4AQEFAPr/AP8AAP8FAAH/+lyI0QAAAABJRU5ErkJggg==";
    let portrait = concat!(
        "/9j/4QAiRXhpZgAASUkqAAgAAAABABIBAwABAAAABgAAAAAAAAD//gAQTGF2YzYyLjExLjEwMAD/",
        "2wBDAAgEBAQEBAUFBQUFBQYGBgYGBgYGBgYGBgYHBwcICAgHBwcGBgcHCAgICAkJCQgICAgJCQoKCgwM",
        "CwsODg4RERT/xABaAAEBAAAAAAAAAAAAAAAAAAAABwEBAQEAAAAAAAAAAAAAAAAAAAIHEAAABwEAAAAAAAAAAAAAAAAAAgQDBbN0NBEAAQUBAAAAAAAAAAAAAAAABgUDALQ2df/AABEIAAEAAgMBEgACEgADEgD/2gAMAwEAAhEDEQA/AJFId6vQ9YYJDvV6HrDDagTDi/DSaTMAmHF+Gk0mZJnsCPsqdt2DPYEfZU7bs//Z",
    );
    fs::write(
        dir.join("Screenshot 10.30\u{202f}PM.gif"),
        STANDARD.decode(picture).unwrap(),
    )
    .unwrap();
    fs::write(dir.join("wide.png"), STANDARD.decode(original).unwrap()).unwrap();
    fs::write(dir.join("portrait.jpg"), STANDARD.decode(portrait).unwrap()).unwrap();
    fs::create_dir(dir.join("agent")).unwrap();
    fs::write(dir.join("agent/models.json"), r#"{"providers":{"fixture":{"apiKey":"fixture","baseUrl":"http://localhost.invalid","api":"openai-completions","models":[{"id":"one","input":["text","image"]}],"modelOverrides":{"one":{"inputLimits":{"images":{"resize":{"maxWidth":1,"maxHeight":1}}}}}}}}"#).unwrap();
    fs::write(dir.join("oversized"), b"GIF89a\xff\xff\x01\x00").unwrap();
    let curl = dir.join("curl");
    fs::write(
        &curl,
        r#"#!/bin/sh
set -eu
if [ -e first ]; then out=second; else out=first; fi
cat > "$out"
printf 'data: {"choices":[{"delta":{"content":"%s"},"finish_reason":"stop"}]}\n\n' "$out"
"#,
    )
    .unwrap();
    fs::set_permissions(&curl, fs::Permissions::from_mode(0o700)).unwrap();
    let mut child = Command::new(env!("CARGO_BIN_EXE_pi-port"))
        .args([
            "-p",
            "--model",
            "fixture/one",
            "@missing-directory/../notes",
            "@empty",
            "@Screenshot 10.30 PM.gif",
            "@wide.png",
            "@oversized",
            "@portrait.jpg",
            "Explain",
            "Again",
        ])
        .env("PATH", format!("{}:/usr/bin:/bin", dir.display()))
        .env("OPENROUTER_API_KEY", "fixture")
        .env("HOME", &dir)
        .env("PI_CODING_AGENT_DIR", dir.join("agent"))
        .current_dir(&dir)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(b"\xef\xbb\xbf input \n")
        .unwrap();
    let result = child.wait_with_output().unwrap();
    assert!(result.status.success());
    assert_eq!(result.stdout, b"second\n");
    let config = fs::read_to_string(dir.join("second")).unwrap();
    let data = json::parse(
        config
            .lines()
            .find_map(|line| line.strip_prefix("data-binary = "))
            .unwrap(),
    )
    .unwrap();
    let body = json::parse(data.as_str().unwrap()).unwrap();
    let history = &body["messages"];
    let first = &history[1]["content"];
    let cwd = fs::canonicalize(&dir).unwrap();
    let expected = format!(
        "input<file name=\"{}/notes\">\nnotes\n</file>\n<file name=\"{}/Screenshot 10.30\u{202f}PM.gif\"></file>\n<file name=\"{}/wide.png\"></file>\n<file name=\"{}/oversized\"></file>\n<file name=\"{}/portrait.jpg\"></file>\nExplain\n\n[Image: original 2x1, displayed at 1x1. Multiply coordinates by 2.00 to map to original image.]\n[Image omitted: could not be resized below the inline image size limit.]\n[Image: original 1x2, displayed at 1x1. Multiply coordinates by 1.00 to map to original image.]",
        cwd.display(),
        cwd.display(),
        cwd.display(),
        cwd.display(),
        cwd.display()
    );
    assert_eq!(first[0]["text"].as_str(), Some(expected.as_str()));
    assert_eq!(
        first[1]["image_url"]["url"],
        format!("data:image/gif;base64,{picture}").as_str()
    );
    assert_eq!(
        first[2]["image_url"]["url"],
        format!("data:image/png;base64,{resized}").as_str()
    );
    assert_eq!(
        first[3]["image_url"]["url"],
        "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAAEElEQVR4AQEFAPr/AH8Af/8D/gH+viWDjwAAAABJRU5ErkJggg=="
    );
    assert_eq!(first.len(), 4);
    assert_eq!(history[2]["content"], "first");
    assert_eq!(
        history[3]["content"],
        json::array![json::object! {"type":"text",text:"Again"}]
    );
    fs::remove_dir_all(dir).unwrap();
}
