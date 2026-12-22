//! Bundled Freepi workflows, mostly compiled in verbatim from `free-pi-cli`
//! 0.6.41 (MIT, see `builtin_skills/freepi/LICENSE`), plus Typo's defensive
//! `freepi-security-audit` workflow. Mirrors `packages/cli/src/pi-launch.ts`
//! + `stack-skills.ts`: every `skills/` workflow is always
//! offered, `skills-gated/create-video` rides the video tool's `video_enabled`
//! flag (it is only advertised to accounts whose startup probe enabled video),
//! and the remaining gated workflows load only when the project stack at `cwd`
//! matches — a strictly top-level check that never walks subdirectories, so
//! non-matching repos pay nothing.
//!
//! Omission vs the upstream bundle: `browser` (Typo ships its own `browser`
//! builtin; skills that reference `../browser/SKILL.md` resolve against it).
//!
//! `files` returns `(path, text)` pairs where `path` is relative to the skills
//! root (`"3d-cad/SKILL.md"`), so entries land beside the `typo`, `browser` and
//! `timp` builtins when synced under `<agent>/builtin/skills/`.
use std::{fs, path::Path, sync::LazyLock};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Mode {
    Hosted,
    Bundled { video: bool },
}

/// Mirrors `MAX_SNIFF_BYTES` in `stack-skills.ts`: marker files are sniffed only
/// when they are a non-empty regular file of at most 32 KiB.
const MAX_SNIFF_BYTES: u64 = 32 * 1024;

/// Upstream license, synced at the skills root alongside the skill folders.
const LICENSE: (&str, &str) = ("LICENSE", include_str!("../builtin_skills/freepi/LICENSE"));

/// `skills/` minus `browser`, in sorted order.
const ALWAYS: &[(&str, &str)] = &[
    (
        "3d-cad/SKILL.md",
        include_str!("../builtin_skills/freepi/skills/3d-cad/SKILL.md"),
    ),
    (
        "cad-dxf/SKILL.md",
        include_str!("../builtin_skills/freepi/skills/cad-dxf/SKILL.md"),
    ),
    (
        "cad-gltf/SKILL.md",
        include_str!("../builtin_skills/freepi/skills/cad-gltf/SKILL.md"),
    ),
    (
        "cad-print-mesh/SKILL.md",
        include_str!("../builtin_skills/freepi/skills/cad-print-mesh/SKILL.md"),
    ),
    (
        "cad-step/SKILL.md",
        include_str!("../builtin_skills/freepi/skills/cad-step/SKILL.md"),
    ),
    (
        "data-models/SKILL.md",
        include_str!("../builtin_skills/freepi/skills/data-models/SKILL.md"),
    ),
    (
        "database-diagrams/SKILL.md",
        include_str!("../builtin_skills/freepi/skills/database-diagrams/SKILL.md"),
    ),
    (
        "desktop-and-live-browser/SKILL.md",
        include_str!("../builtin_skills/freepi/skills/desktop-and-live-browser/SKILL.md"),
    ),
    (
        "documents-pdf/SKILL.md",
        include_str!("../builtin_skills/freepi/skills/documents-pdf/SKILL.md"),
    ),
    (
        "freepi-security-audit/SKILL.md",
        include_str!("../builtin_skills/freepi/skills/freepi-security-audit/SKILL.md"),
    ),
    (
        "freepi-sites/SKILL.md",
        include_str!("../builtin_skills/freepi/skills/freepi-sites/SKILL.md"),
    ),
    (
        "image-studio/SKILL.md",
        include_str!("../builtin_skills/freepi/skills/image-studio/SKILL.md"),
    ),
    (
        "knowledge-work/README.md",
        include_str!("../builtin_skills/freepi/skills/knowledge-work/README.md"),
    ),
    (
        "knowledge-work/SKILL.md",
        include_str!("../builtin_skills/freepi/skills/knowledge-work/SKILL.md"),
    ),
    (
        "knowledge-work/references/accounting-statistics.md",
        include_str!(
            "../builtin_skills/freepi/skills/knowledge-work/references/accounting-statistics.md"
        ),
    ),
    (
        "knowledge-work/references/handoff-contract.md",
        include_str!(
            "../builtin_skills/freepi/skills/knowledge-work/references/handoff-contract.md"
        ),
    ),
    (
        "launch-kit/SKILL.md",
        include_str!("../builtin_skills/freepi/skills/launch-kit/SKILL.md"),
    ),
    (
        "long-jobs/SKILL.md",
        include_str!("../builtin_skills/freepi/skills/long-jobs/SKILL.md"),
    ),
    (
        "mobile-dev/SKILL.md",
        include_str!("../builtin_skills/freepi/skills/mobile-dev/SKILL.md"),
    ),
    (
        "multi-agent-workflows/SKILL.md",
        include_str!("../builtin_skills/freepi/skills/multi-agent-workflows/SKILL.md"),
    ),
    (
        "pixel-perfect/SKILL.md",
        include_str!("../builtin_skills/freepi/skills/pixel-perfect/SKILL.md"),
    ),
    (
        "pixel-perfect/references/failures.md",
        include_str!("../builtin_skills/freepi/skills/pixel-perfect/references/failures.md"),
    ),
    (
        "presentations/SKILL.md",
        include_str!("../builtin_skills/freepi/skills/presentations/SKILL.md"),
    ),
    (
        "spreadsheets-finance/SKILL.md",
        include_str!("../builtin_skills/freepi/skills/spreadsheets-finance/SKILL.md"),
    ),
    (
        "ui-design-studio/SKILL.md",
        include_str!("../builtin_skills/freepi/skills/ui-design-studio/SKILL.md"),
    ),
    (
        "ux-flow/SKILL.md",
        include_str!("../builtin_skills/freepi/skills/ux-flow/SKILL.md"),
    ),
    (
        "ux-flow/references/simplification-heuristics.md",
        include_str!(
            "../builtin_skills/freepi/skills/ux-flow/references/simplification-heuristics.md"
        ),
    ),
    (
        "ux-paths/SKILL.md",
        include_str!("../builtin_skills/freepi/skills/ux-paths/SKILL.md"),
    ),
    (
        "ux-paths/references/path-categories.md",
        include_str!("../builtin_skills/freepi/skills/ux-paths/references/path-categories.md"),
    ),
    (
        "ux-visual/SKILL.md",
        include_str!("../builtin_skills/freepi/skills/ux-visual/SKILL.md"),
    ),
    (
        "ux-visual/references/layout-audit.js",
        include_str!("../builtin_skills/freepi/skills/ux-visual/references/layout-audit.js"),
    ),
    (
        "ux-visual/references/solution-rubric.md",
        include_str!("../builtin_skills/freepi/skills/ux-visual/references/solution-rubric.md"),
    ),
    (
        "ux-visual/references/visual-heuristics.md",
        include_str!("../builtin_skills/freepi/skills/ux-visual/references/visual-heuristics.md"),
    ),
    (
        "ux-visual/templates/report-template.md",
        include_str!("../builtin_skills/freepi/skills/ux-visual/templates/report-template.md"),
    ),
    (
        "ux-walker/SKILL.md",
        include_str!("../builtin_skills/freepi/skills/ux-walker/SKILL.md"),
    ),
    (
        "ux-walker/references/action-patterns.md",
        include_str!("../builtin_skills/freepi/skills/ux-walker/references/action-patterns.md"),
    ),
    (
        "ux-walker/references/geometry-audit.js",
        include_str!("../builtin_skills/freepi/skills/ux-walker/references/geometry-audit.js"),
    ),
    (
        "ux-walker/references/issue-template.md",
        include_str!("../builtin_skills/freepi/skills/ux-walker/references/issue-template.md"),
    ),
    (
        "ux-walker/references/triage-rubric.md",
        include_str!("../builtin_skills/freepi/skills/ux-walker/references/triage-rubric.md"),
    ),
    (
        "ux-walker/references/ux-audit-rubric.md",
        include_str!("../builtin_skills/freepi/skills/ux-walker/references/ux-audit-rubric.md"),
    ),
    (
        "ux-walker/references/visual-inspection.md",
        include_str!("../builtin_skills/freepi/skills/ux-walker/references/visual-inspection.md"),
    ),
    (
        "ux-walker/templates/latest-report-template.md",
        include_str!(
            "../builtin_skills/freepi/skills/ux-walker/templates/latest-report-template.md"
        ),
    ),
    (
        "video-toolkit/SKILL.md",
        include_str!("../builtin_skills/freepi/skills/video-toolkit/SKILL.md"),
    ),
];

/// `skills-gated/create-video`: only when the Freepi video tool is enabled for
/// the signed-in account (`video_enabled`), matching `videoToolExtension`.
const CREATE_VIDEO: &[(&str, &str)] = &[
    (
        "create-video/SKILL.md",
        include_str!("../builtin_skills/freepi/skills-gated/create-video/SKILL.md"),
    ),
    (
        "create-video/references/camera-references.md",
        include_str!(
            "../builtin_skills/freepi/skills-gated/create-video/references/camera-references.md"
        ),
    ),
];

/// `skills-gated/flutter-mobile`: a `pubspec.yaml` at the root declaring `flutter:`.
const FLUTTER_MOBILE: &[(&str, &str)] = &[(
    "flutter-mobile/SKILL.md",
    include_str!("../builtin_skills/freepi/skills-gated/flutter-mobile/SKILL.md"),
)];

/// `skills-gated/godot-game-ui`: a `project.godot` file at the root.
const GODOT_GAME_UI: &[(&str, &str)] = &[(
    "godot-game-ui/SKILL.md",
    include_str!("../builtin_skills/freepi/skills-gated/godot-game-ui/SKILL.md"),
)];

/// `skills-gated/browser-extension`: a v2/v3 webextension manifest at the root,
/// `public/`, or `src/`.
const BROWSER_EXTENSION: &[(&str, &str)] = &[(
    "browser-extension/SKILL.md",
    include_str!("../builtin_skills/freepi/skills-gated/browser-extension/SKILL.md"),
)];

/// `skills-gated/windows-desktop-erp`: Windows hosts only, for `*.csproj`/`*.sln`,
/// Tauri, or Electron projects at the root.
const WINDOWS_DESKTOP_ERP: &[(&str, &str)] = &[(
    "windows-desktop-erp/SKILL.md",
    include_str!("../builtin_skills/freepi/skills-gated/windows-desktop-erp/SKILL.md"),
)];

/// Every table, so tests can assert the manifest covers the whole bundle.
#[cfg(test)]
const ALL_TABLES: &[&[(&str, &str)]] = &[
    ALWAYS,
    CREATE_VIDEO,
    FLUTTER_MOBILE,
    GODOT_GAME_UI,
    BROWSER_EXTENSION,
    WINDOWS_DESKTOP_ERP,
];

static FLUTTER_DEP: LazyLock<regex_lite::Regex> =
    LazyLock::new(|| regex_lite::Regex::new(r"(?m)^\s*flutter\s*:").unwrap());
static MANIFEST_VERSION: LazyLock<regex_lite::Regex> =
    LazyLock::new(|| regex_lite::Regex::new(r#""manifest_version"\s*:\s*[23]\b"#).unwrap());
static ELECTRON_DEP: LazyLock<regex_lite::Regex> =
    LazyLock::new(|| regex_lite::Regex::new(r#""electron"\s*:"#).unwrap());

/// `readSnippet` from `stack-skills.ts`: whole file only when it is a non-empty
/// regular file of at most `MAX_SNIFF_BYTES`.
fn read_snippet(path: &Path) -> Option<String> {
    let meta = fs::metadata(path).ok()?;
    if !meta.is_file() || meta.len() == 0 || meta.len() > MAX_SNIFF_BYTES {
        return None;
    }
    fs::read_to_string(path).ok()
}

/// `hasBrowserExtensionMarker` from `stack-skills.ts`.
fn has_browser_extension_marker(cwd: &Path) -> bool {
    ["manifest.json", "public/manifest.json", "src/manifest.json"]
        .iter()
        .any(|rel| read_snippet(&cwd.join(rel)).is_some_and(|raw| MANIFEST_VERSION.is_match(&raw)))
}

/// `hasWindowsDesktopMarker` from `stack-skills.ts`: top-level `*.csproj`/`*.sln`
/// entry (any kind), `src-tauri/tauri.conf.json`, or `"electron":` in package.json.
fn has_windows_desktop_marker(cwd: &Path) -> bool {
    let Ok(entries) = fs::read_dir(cwd) else {
        return false;
    };
    if entries.flatten().any(|entry| {
        let name = entry.file_name().to_string_lossy().to_ascii_lowercase();
        name.ends_with(".csproj") || name.ends_with(".sln")
    }) {
        return true;
    }
    if cwd.join("src-tauri").join("tauri.conf.json").exists() {
        return true;
    }
    read_snippet(&cwd.join("package.json")).is_some_and(|pkg| ELECTRON_DEP.is_match(&pkg))
}

/// `detectStackSkills` from `stack-skills.ts`, in the same push order, resolved
/// straight to file tables (every bundled gated skill exists by construction).
fn detect(cwd: &Path, windows: bool) -> Vec<&'static [(&'static str, &'static str)]> {
    let mut found = Vec::new();
    if read_snippet(&cwd.join("pubspec.yaml")).is_some_and(|pubspec| FLUTTER_DEP.is_match(&pubspec))
    {
        found.push(FLUTTER_MOBILE);
    }
    if cwd.join("project.godot").exists() {
        found.push(GODOT_GAME_UI);
    }
    if has_browser_extension_marker(cwd) {
        found.push(BROWSER_EXTENSION);
    }
    if windows && has_windows_desktop_marker(cwd) {
        found.push(WINDOWS_DESKTOP_ERP);
    }
    found
}

/// Return upstream stack marker names detected at the project root.
pub(crate) fn stack_names(cwd: &Path) -> Vec<&'static str> {
    detect(cwd, cfg!(windows))
        .iter()
        .filter_map(|table| table.first().and_then(|(path, _)| path.split('/').next()))
        .collect()
}

/// Return only Typo's security workflow for hosted guides. Bundled mode emits
/// the existing local manifest, with video and project-stack gates unchanged.
pub(crate) fn files(cwd: &Path, mode: Mode) -> Vec<(&'static str, &'static str)> {
    let mut files = Vec::with_capacity(ALWAYS.len() + CREATE_VIDEO.len() + 5);
    files.push(LICENSE);
    if mode == Mode::Hosted {
        files.extend(
            ALWAYS
                .iter()
                .copied()
                .filter(|(rel, _)| *rel == "freepi-security-audit/SKILL.md"),
        );
        return files;
    }
    files.extend_from_slice(ALWAYS);
    if matches!(mode, Mode::Bundled { video: true }) {
        files.extend_from_slice(CREATE_VIDEO);
    }
    for table in detect(cwd, cfg!(windows)) {
        files.extend_from_slice(table);
    }
    files
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{collections::BTreeSet, path::PathBuf};

    fn dir(tag: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("typo-freepi-skills-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn stack_names_match_upstream_labels_and_root_markers() {
        let root = dir("stack-labels");
        fs::write(root.join("pubspec.yaml"), "dependencies:\n  flutter:\n").unwrap();
        fs::write(root.join("project.godot"), "").unwrap();
        fs::write(root.join("manifest.json"), r#"{"manifest_version":3}"#).unwrap();
        let names = stack_names(&root);
        assert_eq!(
            &names[..3],
            &["flutter-mobile", "godot-game-ui", "browser-extension"]
        );
        let _ = fs::remove_dir_all(root);
    }

    fn paths(files: Vec<(&'static str, &'static str)>) -> BTreeSet<&'static str> {
        files.into_iter().map(|(rel, _)| rel).collect()
    }

    fn skill_names(files: &[(&'static str, &'static str)]) -> Vec<&'static str> {
        files
            .iter()
            .filter(|(rel, _)| rel.ends_with("/SKILL.md"))
            .map(|(rel, _)| rel.split('/').next().unwrap())
            .collect()
    }

    /// The offered names match the supported built-in workflow set; `browser`
    /// remains omitted because Typo ships its own browser builtin.
    #[test]
    fn always_on_names_match_supported_workflows() {
        let root = dir("names");
        let names = skill_names(&files(&root, Mode::Bundled { video: false }));
        let _ = fs::remove_dir_all(&root);
        assert_eq!(
            names,
            [
                "3d-cad",
                "cad-dxf",
                "cad-gltf",
                "cad-print-mesh",
                "cad-step",
                "data-models",
                "database-diagrams",
                "desktop-and-live-browser",
                "documents-pdf",
                "freepi-security-audit",
                "freepi-sites",
                "image-studio",
                "knowledge-work",
                "launch-kit",
                "long-jobs",
                "mobile-dev",
                "multi-agent-workflows",
                "pixel-perfect",
                "presentations",
                "spreadsheets-finance",
                "ui-design-studio",
                "ux-flow",
                "ux-paths",
                "ux-visual",
                "ux-walker",
                "video-toolkit",
            ]
        );
    }

    /// `create-video` (skill plus references) is emitted only when the account's
    /// video tool is enabled; the MIT license always rides along.
    #[test]
    fn create_video_follows_the_video_flag() {
        let root = dir("video");
        let off = paths(files(&root, Mode::Bundled { video: false }));
        let on = paths(files(&root, Mode::Bundled { video: true }));
        let _ = fs::remove_dir_all(&root);
        assert!(!off.iter().any(|rel| rel.starts_with("create-video/")));
        assert!(on.contains("create-video/SKILL.md"));
        assert!(on.contains("create-video/references/camera-references.md"));
        assert!(off.contains("LICENSE") && on.contains("LICENSE"));
    }

    /// Gated stack skills opt in only on their markers; `windows-desktop-erp`
    /// additionally requires a Windows host, exactly as upstream gates on win32.
    #[test]
    fn stack_skills_follow_top_level_markers() {
        let root = dir("stack");
        assert!(
            detect(&root, true).is_empty(),
            "empty folder triggers nothing"
        );

        fs::write(
            root.join("pubspec.yaml"),
            "name: app\ndependencies:\n  flutter:\n    sdk: flutter\n",
        )
        .unwrap();
        fs::write(root.join("project.godot"), "; engine configuration").unwrap();
        fs::write(root.join("manifest.json"), r#"{"manifest_version": 3}"#).unwrap();
        assert_eq!(
            detect(&root, false),
            [FLUTTER_MOBILE, GODOT_GAME_UI, BROWSER_EXTENSION],
            "flutter, godot, and extension markers co-exist"
        );

        // The Windows-only gate keeps ERP skills off other hosts even with a marker.
        fs::write(root.join("app.sln"), "").unwrap();
        assert_eq!(detect(&root, false).len(), 3);
        assert_eq!(
            detect(&root, true),
            [
                FLUTTER_MOBILE,
                GODOT_GAME_UI,
                BROWSER_EXTENSION,
                WINDOWS_DESKTOP_ERP
            ]
        );

        // Electron and Tauri markers trip the same Windows-only gate.
        let electron = dir("electron");
        fs::write(
            electron.join("package.json"),
            r#"{"devDependencies":{"electron":"^33"}}"#,
        )
        .unwrap();
        assert_eq!(detect(&electron, true), [WINDOWS_DESKTOP_ERP]);
        assert!(detect(&electron, false).is_empty());
        let tauri = dir("tauri");
        fs::create_dir_all(tauri.join("src-tauri")).unwrap();
        fs::write(tauri.join("src-tauri").join("tauri.conf.json"), "{}").unwrap();
        assert_eq!(detect(&tauri, true), [WINDOWS_DESKTOP_ERP]);
        let _ = fs::remove_dir_all(&root);
        let _ = fs::remove_dir_all(&electron);
        let _ = fs::remove_dir_all(&tauri);
    }

    /// Markers are matched at the project root only: a `pubspec.yaml`,
    /// `project.godot`, `*.csproj`, or `manifest.json` one level down is ignored.
    /// (`public/` and `src/` manifests are fixed probes upstream, not recursion.)
    #[test]
    fn detection_never_walks_into_subdirectories() {
        let root = dir("nested");
        let nested = root.join("app");
        fs::create_dir_all(&nested).unwrap();
        fs::write(nested.join("pubspec.yaml"), "flutter:\n").unwrap();
        fs::write(nested.join("project.godot"), "").unwrap();
        fs::write(nested.join("x.csproj"), "").unwrap();
        fs::write(nested.join("manifest.json"), r#"{"manifest_version": 2}"#).unwrap();
        assert!(detect(&root, true).is_empty());
        let expected: BTreeSet<&str> = ["LICENSE"]
            .into_iter()
            .chain(
                ALWAYS
                    .iter()
                    .chain(CREATE_VIDEO.iter())
                    .map(|(rel, _)| *rel),
            )
            .collect();
        assert_eq!(paths(files(&root, Mode::Bundled { video: true })), expected);
        let _ = fs::remove_dir_all(&root);
    }

    /// The fixed probe list still finds a webextension manifest under `src/`.
    #[test]
    fn manifest_under_src_counts() {
        let root = dir("manifest-src");
        fs::create_dir_all(root.join("src")).unwrap();
        fs::write(
            root.join("src").join("manifest.json"),
            r#"{"manifest_version": 2}"#,
        )
        .unwrap();
        assert_eq!(detect(&root, false), [BROWSER_EXTENSION]);
        // A v1 manifest does not qualify.
        fs::write(
            root.join("src").join("manifest.json"),
            r#"{"manifest_version": 1}"#,
        )
        .unwrap();
        assert!(detect(&root, false).is_empty());
        let _ = fs::remove_dir_all(&root);
    }

    /// Every emitted path exists under `src/builtin_skills/freepi/` and its
    /// compiled-in text matches the copied file byte for byte.
    #[test]
    fn every_emitted_path_exists_on_disk_with_identical_text() {
        let bundle = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/builtin_skills/freepi");
        let on_disk = |rel: &str| {
            let skills = bundle.join("skills").join(rel);
            if skills.is_file() {
                skills
            } else {
                bundle.join("skills-gated").join(rel)
            }
        };
        assert_eq!(
            fs::read_to_string(bundle.join(LICENSE.0)).unwrap(),
            LICENSE.1
        );
        let mut seen = BTreeSet::new();
        for table in ALL_TABLES {
            for &(rel, text) in *table {
                assert!(!rel.is_empty() && !text.is_empty(), "{rel} is empty");
                let path = on_disk(rel);
                assert!(path.is_file(), "{rel} is not in the bundle");
                assert_eq!(fs::read_to_string(&path).unwrap(), text, "{rel} drifted");
                assert!(seen.insert(rel), "{rel} is emitted twice");
            }
        }
        // The reverse: every file copied under `skills/` or `skills-gated/` is
        // emitted (LICENSE sits at the bundle root, outside both walks).
        let mut copied = BTreeSet::new();
        for root in [bundle.join("skills"), bundle.join("skills-gated")] {
            let mut stack = vec![root.clone()];
            while let Some(dir) = stack.pop() {
                for entry in fs::read_dir(&dir).unwrap().flatten() {
                    let path = entry.path();
                    if path.is_dir() {
                        stack.push(path);
                    } else {
                        copied.insert(path.strip_prefix(&root).unwrap().to_owned());
                    }
                }
            }
        }
        assert_eq!(copied.len(), seen.len(), "copied files vs manifest");
        for rel in copied {
            assert!(
                seen.contains(rel.to_str().unwrap().replace('\\', "/").as_str()),
                "{} is copied but never emitted",
                rel.display()
            );
        }
    }

    /// Every SKILL.md declares `name:` matching its folder, so `add_builtin`
    /// registers it under the expected skill name.
    #[test]
    fn every_skill_frontmatter_names_its_folder() {
        for table in ALL_TABLES {
            for &(rel, text) in *table {
                let Some(name) = rel.strip_suffix("/SKILL.md") else {
                    continue;
                };
                let declared = format!("name: {name}");
                assert!(
                    text.lines().any(|line| line.trim() == declared),
                    "{rel} frontmatter does not declare `{declared}`"
                );
                assert!(text.starts_with("---\n"), "{rel} has no frontmatter block");
            }
        }
    }
}
