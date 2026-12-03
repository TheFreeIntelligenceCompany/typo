# Walk Report — STORY-047: Embeddable In-Process Rust SDK (`AgentBuilder`, `CustomTool` & `StreamEvent`) & Offline Examples

- **Story ID:** `STORY-047` (`TMP-08-5`)
- **Topic:** `08-headless-cli-json-rpc-and-sdk`
- **Target:** `cargo run --locked --example rust_embed` & `python3 examples/run_all.py target/release/typo`
- **Overall Result:** `PASS` (All SDK checks, zero-Node execution, and 6/6 offline examples passed; 1 low-severity compiler-warning polish finding)

## Step-by-Step Verification

| Step | Scenario | Exit Code | Result | Capture |
|------|----------|-----------|--------|---------|
| 1 | `cargo run --locked --example rust_embed < /dev/null` | `0` | Pass (with compile warnings) — built & ran in-process: `provider=Some("local-mock")`, `model=Some("demo-model")`, native Rust tool `lookup_metric` invoked with `["throughput_tps"]`, 5 `StreamEvent`s captured, reply contains `4200 tok/s`, printed `rust_embed: OK` | [step-1.txt](screens/step-1.txt) |
| 2 | Zero-Node.js verification (`PATH=/usr/bin:/bin target/debug/examples/rust_embed < /dev/null`) | `0` | Pass — `which node` reported `node not found`, yet `rust_embed` executed end-to-end cleanly (`rust_embed: OK`) | [step-2.txt](screens/step-2.txt) |
| 3 | Full offline example suite (`python3 examples/run_all.py target/release/typo`) | `0` | Pass — **6/6 passed in 4.09s**: `01_print_and_tools`, `02_json_streaming`, `03_rpc_client`, `04_sessions_and_export`, `05_custom_provider_and_mcp`, `06_js_extension_tool` | [step-3.txt](screens/step-3.txt) |

## Rubric Assessment

- **Happy Path Clarity:** `pass` — `rust_embed` and all 6 offline Python examples work out-of-the-box with zero external API keys or Node.js required for the Rust SDK.
- **Visual / Developer Onboarding Polish:** `warn` — Compiling `typo` emits 5 `dead_code` warnings in `typo (lib)` plus vendored crate warnings (`F-STORY-047-01`).

## Findings

- **F-STORY-047-01 (Low):** Building `typo` for Rust SDK embedding produces 5 `dead_code` warnings in `typo (lib)` (`src/editor.rs`, `src/editor_completion.rs`, `src/editor_viewport.rs`) plus lifetime/transmute warnings in vendored crates (`vendor/json`, `vendor/unicode-segmentation`, `vendor/similar`), cluttering first-run SDK output.
