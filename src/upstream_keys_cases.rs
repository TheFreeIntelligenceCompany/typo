//! Case matrix for the pinned upstream `packages/tui/test/keys.test.ts` suite.
//!
//! Driven by `tests/reference/upstream-suites/keys-suite.py`, which runs the
//! unmodified upstream test file as the oracle, exports every case vector and
//! expected value, and then runs this test once per environment context
//! (plain, Windows Terminal, Windows Terminal over SSH).
//!
//! The suite asserts on pure helpers of `packages/tui/src/keys.ts`. The port
//! has no helper with those names, so each (input bytes, Pi key name) pair is
//! evaluated through the production binding pipeline instead: a generated
//! `keybindings.json` binds the Pi key name to a unique action and
//! `Bindings::resolve(bytes, Key::Ignore)` reports whether a user binding for
//! that name would fire. That covers `configured()` name lookup, `encodings()`
//! and the CSI-u / modifyOtherKeys normalization inside `resolve`. The
//! `decodePrintableKey` helper is private to the renderer; it is covered by the real
//! PTY fixture (`tests/fixtures/key_decoding.py`) rather than this matrix.
//!
//! Kitty release events need both checks: `matchesKey` reports a name for them,
//! but the production editor drops releases before bindings run. The matrix
//! uses `Key::Ignore` to reproduce the helper answer, and `release_guard`
//! separately proves that `resolve(..., Key::Release)` never fires a binding.
//!
//! The test is `#[ignore]`d and returns immediately unless both environment
//! variables are set, so a plain `cargo test` never runs it.

use crate::keybindings::Bindings;
use crate::terminal::{Key, Mode};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

fn env(name: &str) -> Option<String> {
    std::env::var(name).ok().filter(|value| !value.is_empty())
}

fn session_env() -> (bool, bool) {
    let set = |name: &str| std::env::var_os(name).is_some_and(|value| !value.is_empty());
    (
        set("WT_SESSION"),
        ["SSH_CONNECTION", "SSH_CLIENT", "SSH_TTY"]
            .into_iter()
            .any(set),
    )
}

fn write_config(agent: &Path, values: &json::JsonValue) -> Result<(), crate::Error> {
    let path = agent.join("keybindings.json");
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::write(path, values.dump())?;
    Ok(())
}

/// Groups names whose encodings are pairwise disjoint, so a generated binding
/// file can bind each name to a distinct action without one shadowing another.
fn batches(
    names: &[String],
    encodings: &BTreeMap<String, BTreeSet<Vec<u8>>>,
    limit: usize,
) -> Vec<Vec<String>> {
    let mut batches: Vec<(Vec<String>, BTreeSet<Vec<u8>>)> = Vec::new();
    for name in names {
        let codes = encodings.get(name).cloned().unwrap_or_default();
        match batches
            .iter_mut()
            .find(|(group, used)| group.len() < limit && codes.is_disjoint(used))
        {
            Some((group, used)) => {
                used.extend(codes);
                group.push(name.clone());
            }
            None => batches.push((vec![name.clone()], codes)),
        }
    }
    batches.into_iter().map(|(group, _)| group).collect()
}

#[test]
#[ignore = "run through tests/reference/upstream-suites/keys-suite.py"]
fn upstream_keys_cases() {
    let (Some(cases_path), Some(results_path)) = (
        env("PI_UPSTREAM_KEYS_CASES"),
        env("PI_UPSTREAM_KEYS_RESULTS"),
    ) else {
        eprintln!("PI_UPSTREAM_KEYS_CASES / PI_UPSTREAM_KEYS_RESULTS unset: nothing to do");
        return;
    };
    let cases_path = PathBuf::from(cases_path);
    let results_path = PathBuf::from(results_path);
    let fixture = json::parse(&std::fs::read_to_string(&cases_path).expect("read case fixture"))
        .expect("parse case fixture");
    let names: Vec<String> = fixture["names"]
        .members()
        .map(|value| value.as_str().expect("name").to_owned())
        .collect();
    let inputs: Vec<String> = fixture["matrix"]["inputs"]
        .members()
        .map(|value| value.as_str().expect("input").to_owned())
        .collect();
    let agent = crate::resources::agent_dir().expect("agent dir");
    let mut encodings = BTreeMap::new();
    for name in &names {
        let codes: BTreeSet<Vec<u8>> = crate::keybindings::encodings_for(name)
            .into_iter()
            .collect();
        encodings.insert(name.clone(), codes);
    }

    // Enumerate the mode's actions with an empty config; their keys must be
    // pairwise distinct so a resolved action identifies exactly one name.
    write_config(&agent, &json::JsonValue::new_object()).expect("write empty keybindings");
    let probe = Bindings::load(Mode::InlineEditor);
    let slots = probe.action_slots().to_vec();
    let actions: Vec<&str> = slots.iter().map(|(name, _)| *name).collect();
    let action_keys: Vec<Key> = slots.iter().map(|(_, key)| *key).collect();
    for (index, key) in action_keys.iter().enumerate() {
        for (offset, other) in action_keys[index + 1..].iter().enumerate() {
            assert!(
                key != other,
                "{} and {} share a key",
                actions[index],
                actions[index + 1 + offset]
            );
        }
    }
    // Names the port cannot represent at all are never bound and never fire.
    let unsupported: Vec<&String> = names
        .iter()
        .filter(|name| encodings.get(*name).is_none_or(BTreeSet::is_empty))
        .collect();
    let representable: Vec<String> = names
        .iter()
        .filter(|name| encodings.get(*name).is_some_and(|codes| !codes.is_empty()))
        .cloned()
        .collect();
    let groups = batches(&representable, &encodings, actions.len());

    // Pi's matchesKey reports a name for Kitty release events, but its TUI
    // drops releases before the focused component unless it opts in. The port
    // mirrors that in `Bindings::resolve`: a `Key::Release` fallback must never
    // be replaced by a configured binding. Record that production guard for
    // every release input in the exported trace.
    let release_inputs: Vec<&String> = inputs
        .iter()
        .filter(|input| {
            crate::terminal::decode_escape_sequence(input.as_bytes(), Mode::InlineEditor)
                == Key::Release
        })
        .collect();
    // Bind the name Pi reports for the release input, so the guard is checked
    // against a real configured binding rather than an empty config.  The
    // `binding_fires_for_ignore` flag proves the generated binding is armed;
    // `suppressed` then proves the production `Key::Release` fallback wins.
    let release_name = fixture["cases"]
        .members()
        .flat_map(|case| case["calls"].members())
        .find_map(|call| {
            let input = call["args"][0].as_str()?;
            let name = call["args"][1].as_str()?;
            (call["fn"].as_str() == Some("matchesKey")
                && release_inputs
                    .iter()
                    .any(|release| release.as_str() == input))
            .then(|| name.to_owned())
        })
        .unwrap_or_else(|| "ctrl+c".to_owned());
    let mut release_guard = json::JsonValue::new_array();
    if let Some(action) = actions.first() {
        let mut config = json::JsonValue::new_object();
        config[*action] = release_name.as_str().into();
        write_config(&agent, &config).expect("write release guard keybindings");
        let bindings = Bindings::load(Mode::InlineEditor);
        let target = action_keys[0];
        for input in &release_inputs {
            let ignore = bindings.resolve(input.as_bytes(), Key::Ignore);
            let resolved = bindings.resolve(input.as_bytes(), Key::Release);
            release_guard
                .push(json::object! {
                    input: input.as_str(),
                    name: release_name.as_str(),
                    binding_fires_for_ignore: ignore == target,
                    resolved: if resolved == Key::Release {
                        "Release"
                    } else {
                        "other"
                    },
                    suppressed: resolved == Key::Release,
                })
                .unwrap();
        }
    }
    write_config(&agent, &json::JsonValue::new_object()).expect("reset keybindings");

    let mut fires = BTreeMap::<String, Vec<String>>::new();
    let mut fires_active = BTreeMap::<String, Vec<String>>::new();
    let mut self_check = json::JsonValue::new_array();
    crate::keyboard_protocol::set_kitty_protocol_active(false);
    for group in &groups {
        let mut config = json::JsonValue::new_object();
        for (name, action) in group.iter().zip(&actions) {
            config[*action] = name.as_str().into();
        }
        write_config(&agent, &config).expect("write keybindings");
        let bindings = Bindings::load(Mode::InlineEditor);
        for (offset, name) in group.iter().enumerate() {
            let target = action_keys[offset];
            crate::keyboard_protocol::set_kitty_protocol_active(false);
            for encoding in &encodings[name] {
                if bindings.resolve(encoding, Key::Ignore) != target {
                    let encoding: String = encoding
                        .iter()
                        .map(|byte| format!("\\x{byte:02x}"))
                        .collect();
                    self_check
                        .push(json::object! {name: name.as_str(), encoding: encoding})
                        .unwrap();
                }
            }
            for input in &inputs {
                if bindings.resolve(input.as_bytes(), Key::Ignore) == target {
                    fires.entry(input.clone()).or_default().push(name.clone());
                }
            }
            crate::keyboard_protocol::set_kitty_protocol_active(true);
            for input in &inputs {
                if bindings.resolve(input.as_bytes(), Key::Ignore) == target {
                    fires_active
                        .entry(input.clone())
                        .or_default()
                        .push(name.clone());
                }
            }
        }
    }
    crate::keyboard_protocol::set_kitty_protocol_active(false);
    write_config(&agent, &json::JsonValue::new_object()).expect("reset keybindings");

    let mut fires_json = json::JsonValue::new_object();
    let mut fires_active_json = json::JsonValue::new_object();
    for input in &inputs {
        let mut list = json::JsonValue::new_array();
        for name in fires.get(input).into_iter().flatten() {
            list.push(name.as_str()).unwrap();
        }
        fires_json[input.as_str()] = list;
        let mut list = json::JsonValue::new_array();
        for name in fires_active.get(input).into_iter().flatten() {
            list.push(name.as_str()).unwrap();
        }
        fires_active_json[input.as_str()] = list;
    }
    let (wt, ssh) = session_env();
    let mut batches_json = json::JsonValue::new_array();
    for group in &groups {
        let mut list = json::JsonValue::new_array();
        for name in group {
            list.push(name.as_str()).unwrap();
        }
        batches_json.push(list).unwrap();
    }
    let mut unsupported_json = json::JsonValue::new_array();
    for name in &unsupported {
        unsupported_json.push(name.as_str()).unwrap();
    }
    // Exact native `decodePrintableKey` returns for the exported matrix.
    // Upstream keeps this helper internal, so it is compiled into this test
    // binary rather than exposed as product API.
    let mut decode_printable_json = json::JsonValue::new_object();
    for input in &inputs {
        decode_printable_json[input.as_str()] =
            match crate::keyboard_protocol::decode_printable_key(input.as_bytes()) {
                Some(text) => text.into(),
                None => json::JsonValue::Null,
            };
    }
    let report = json::object! {
        env: env("PI_UPSTREAM_KEYS_ENV").unwrap_or_else(|| "base".into()),
        wt_session: wt,
        ssh: ssh,
        batches: batches_json,
        fires: fires_json,
        fires_kitty_active: fires_active_json,
        decode_printable: decode_printable_json,
        unsupported: unsupported_json,
        self_check: self_check,
        release_guard: release_guard,
    };
    std::fs::write(&results_path, report.dump()).expect("write results");
    eprintln!(
        "upstream keys matrix: {} inputs x {} names ({} unrepresentable) in {} batches -> {}",
        inputs.len(),
        names.len(),
        unsupported.len(),
        groups.len(),
        results_path.display()
    );
}
