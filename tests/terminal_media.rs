use std::process::Command;

fn preview(args: &[&str]) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_typo"))
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .arg("preview")
        .args(args)
        .output()
        .unwrap()
}

#[test]
fn preview_reports_real_png_dimensions_and_grid_without_terminal_escapes() {
    let path = "docs/brand/icon-512.png";
    for (args, expected) in [
        (vec![path], "512 × 512"),
        (vec![path, path], "2 images · 2 × 1 grid"),
    ] {
        let output = preview(&args);
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        let text = String::from_utf8(output.stdout).unwrap();
        assert!(text.contains(expected), "{text}");
        assert!(!text.contains('\x1b'));
    }
}

#[test]
fn keyboard_rotation_works_with_wavefront_and_ascii_stl_files() {
    let root = std::env::temp_dir().join(format!("typo-mesh-{}", typo::freepi::new_uuid()));
    std::fs::create_dir(&root).unwrap();
    for (name, contents, axis) in [
        (
            "triangle with spaces.obj",
            "v 0 0 0\nv 2 0 0\nv 0 3 0\nf 1 2 3\n",
            "--left",
        ),
        (
            "triangle.stl",
            "solid face\nfacet normal 0 0 1\nouter loop\nvertex 0 0 0\nvertex 2 0 0\nvertex 0 3 0\nendloop\nendfacet\nendsolid face\n",
            "--up",
        ),
    ] {
        std::fs::write(root.join(name), contents).unwrap();
        let output = Command::new(env!("CARGO_BIN_EXE_typo"))
            .current_dir(&root)
            .args(["preview", axis, name])
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        let text = String::from_utf8(output.stdout).unwrap();
        assert!(text.contains("1 triangle · 2.00 × 3.00 × 0.00"), "{text}");
        assert!(!text.contains('\x1b'));
    }
    std::fs::remove_dir_all(&root).unwrap();
}

#[test]
fn preview_rejects_unreadable_inputs_and_ambiguous_commands() {
    let path = "docs/brand/icon-512.png";
    for args in [
        vec!["missing.obj"],
        vec!["Cargo.toml"],
        vec![path, path, path, path, path],
        vec!["--rotate-randomly", path],
        vec!["--left", path],
        vec!["--play", path, path],
        vec!["--stop", path],
    ] {
        let output = preview(&args);
        assert!(!output.status.success(), "{args:?}");
        assert!(!output.stderr.is_empty(), "{args:?}");
    }
}

#[test]
fn session_startup_flags_are_recognized_before_extension_flags() {
    for flags in [
        vec!["--new"],
        vec!["--import"],
        vec!["--import=claude"],
        vec!["--import", "codex"],
        vec!["--import", "opencode"],
    ] {
        let parsed = typo::parse_args(flags.iter().map(|s| s.to_string()));
        assert!(parsed.errors.is_empty(), "{flags:?}");
        assert!(parsed.messages.is_empty(), "{flags:?}");
        assert!(parsed.unknown_flags.is_empty(), "{flags:?}");
    }
    for flags in [
        vec!["--import=unknown"],
        vec!["--new", "--continue"],
        vec!["--import", "--resume"],
    ] {
        let parsed = typo::parse_args(flags.iter().map(|s| s.to_string()));
        assert!(!parsed.errors.is_empty(), "{flags:?}");
    }
}

#[test]
fn offline_help_lists_preview_and_opt_in_freepi_controls() {
    let output = Command::new(env!("CARGO_BIN_EXE_typo"))
        .args(["--offline", "--help"])
        .output()
        .unwrap();
    assert!(output.status.success());
    let help = String::from_utf8(output.stdout).unwrap();
    for item in [
        "typo preview",
        "/preview",
        "/hive",
        "/remote",
        "/dream [status|apply|discard]",
        "/skill:<id>",
        "/secret-shield",
        "/spend-bonus-credits",
        "/undo",
    ] {
        assert!(help.contains(item), "missing {item} in --help");
    }
}

#[test]
fn cli_describes_the_real_media_tools() {
    let output = Command::new(env!("CARGO_BIN_EXE_typo"))
        .arg("--describe")
        .output()
        .unwrap();
    assert!(output.status.success());
    let schema = json::parse(std::str::from_utf8(&output.stdout).unwrap()).unwrap();
    assert!(schema["environment"]["FREEPI_NO_INTRO"].is_string());
    let find_skill = schema["freepiTools"]
        .members()
        .find(|tool| tool["name"] == "find_skill")
        .expect("find_skill needs to appear in the hosted FreePi tool schema");
    let selectors = &find_skill["parameters"]["properties"];
    for (name, max_length) in [("query", 300), ("id", 64), ("resource", 420)] {
        assert_eq!(selectors[name]["type"], "string", "invalid {name} selector");
        assert_eq!(selectors[name]["minLength"], 1, "invalid {name} selector");
        assert_eq!(
            selectors[name]["maxLength"],
            max_length,
            "invalid {name} selector"
        );
    }
    assert_eq!(find_skill["parameters"]["additionalProperties"], false);
    let image_description = schema["freepiTools"]
        .members()
        .find(|tool| tool["name"] == "generate_image")
        .and_then(|tool| tool["description"].as_str())
        .expect("generate_image needs a model-facing description");
    for guidance in [
        "daily allowance",
        "only when the user asks",
        "do not regenerate",
    ] {
        assert!(
            image_description.to_lowercase().contains(guidance),
            "missing image generation guidance about {guidance}"
        );
    }
    let definitions = typo::freepi::tools::definitions();
    for name in [
        "preview_media",
        "preview_3d_model",
        "capture_screenshot",
        "generate_image",
        "look_at_image",
        "image_to_svg",
        "create_video",
        "resume_video",
    ] {
        let def = definitions
            .iter()
            .find(|d| d["function"]["name"] == name)
            .unwrap_or_else(|| panic!("missing tool {name}"));
        assert!(
            schema["freepiTools"]
                .members()
                .any(|f| *f == def["function"]),
            "schema mismatch for {name}"
        );
    }
}
