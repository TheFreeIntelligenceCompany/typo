//! Case-level adapter for Pi's `resource-loader.test.ts` suite.
//!
//! The upstream suite drives `DefaultResourceLoader`, an SDK class.  The Rust
//! port has the same discovery behavior distributed across `Resources`,
//! `resource_paths`, `skills`, `templates`, `system_prompt`, `export`, and the
//! extension host.  These cases exercise those production paths directly with
//! fixture directories.  Every case owns a private temp directory and an
//! explicit agent/home path, so no process-global configuration is changed.
use crate::{
    extensions::{Extensions, discover},
    resources::Resources,
    skills::Skills,
    system_prompt,
    templates::Templates,
};
use json::JsonValue as Value;
use typo::Args;
use std::{
    fs,
    path::{Path, PathBuf},
    sync::{
        Mutex, MutexGuard,
        atomic::{AtomicU64, Ordering},
    },
};

static LOCK: Mutex<()> = Mutex::new(());
static NEXT: AtomicU64 = AtomicU64::new(0);

struct Fixture {
    root: PathBuf,
    agent: PathBuf,
    project: PathBuf,
    _guard: MutexGuard<'static, ()>,
}

impl Fixture {
    fn new() -> Self {
        let guard = LOCK.lock().unwrap_or_else(|error| error.into_inner());
        let root = std::env::temp_dir().join(format!(
            "pi-resource-loader-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("agent")).unwrap();
        fs::create_dir_all(root.join("project")).unwrap();
        let root = root.canonicalize().unwrap();
        let agent = root.join("agent");
        let project = root.join("project");
        Self {
            root,
            agent,
            project,
            _guard: guard,
        }
    }

    fn resources(&self, decision: Option<bool>) -> Resources {
        Resources::load_in(&self.project, &self.agent, &self.root, decision).unwrap()
    }

    fn path(&self, relative: &str) -> PathBuf {
        self.root.join(relative)
    }

    fn write(&self, relative: &str, contents: impl AsRef<[u8]>) -> PathBuf {
        let path = self.path(relative);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).unwrap();
        }
        fs::write(&path, contents).unwrap();
        path
    }

    fn mkdir(&self, relative: &str) -> PathBuf {
        let path = self.path(relative);
        fs::create_dir_all(&path).unwrap();
        path
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

fn initialize(resources: &Resources, args: &Args) -> Value {
    Extensions::initialize(resources, args, std::iter::empty(), &[])
        .unwrap()
        .1
}

fn command<'a>(commands: impl IntoIterator<Item = &'a Value>, name: &str) -> Option<&'a Value> {
    commands
        .into_iter()
        .find(|command| command["name"].as_str() == Some(name))
}

fn context_contents(built: &system_prompt::Built) -> Vec<String> {
    built
        .context_files
        .members()
        .filter_map(|file| file["content"].as_str().map(str::to_owned))
        .collect()
}

fn context_paths(built: &system_prompt::Built) -> Vec<PathBuf> {
    built
        .context_files
        .members()
        .filter_map(|file| file["path"].as_str().map(PathBuf::from))
        .collect()
}

#[test]
fn empty_results_before_reload() {
    let fixture = Fixture::new();
    let resources = fixture.resources(None);
    assert!(discover(&resources, &Args::default()).is_empty());
    assert!(Skills::load(&resources, false, &[]).commands.is_empty());
    assert!(Templates::load(&resources, false, &[]).commands.is_empty());
    assert!(crate::export::theme_files(&resources, &Args::default()).is_empty());
}

#[test]
fn project_manifest_is_not_the_extension_package_owner() {
    let fixture = Fixture::new();
    fixture.write(
        "project/package.json",
        r#"{"dependencies":{"@earendil-works/pi-coding-agent":"1.0.0"}}"#,
    );
    fixture.write(
        "project/.pi/extensions/project-extension.ts",
        "export default function() {}",
    );
    let resources = fixture.resources(Some(true));
    let all = initialize(&resources, &Args::default());
    assert_eq!(all["loadedExtensions"].len(), 1);
    assert!(all["warnings"].members().next().is_none());
}

#[test]
fn warn_about_host_dependencies_in_extension_package_manifest() {
    let fixture = Fixture::new();
    let package = fixture.path("extension-package");
    fs::create_dir_all(package.join("extensions")).unwrap();
    fs::write(
        package.join("package.json"),
        r#"{"dependencies":{"@earendil-works/pi-coding-agent":"1.0.0"}}"#,
    )
    .unwrap();
    fs::write(
        package.join("extensions/package-extension.ts"),
        "export default function() {}",
    )
    .unwrap();
    fixture.write(
        "agent/settings.json",
        format!(
            r#"{{"packages":[{}]}}"#,
            json::stringify(package.to_string_lossy().into_owned())
        ),
    );
    let resources = fixture.resources(Some(true));
    let all = initialize(&resources, &Args::default());
    assert_eq!(all["loadedExtensions"].len(), 1);
    let warnings = all["warnings"].members().collect::<Vec<_>>();
    assert_eq!(warnings.len(), 1);
    assert_eq!(
        warnings[0]["path"].as_str(),
        Some(package.join("package.json").to_string_lossy().as_ref())
    );
    assert_eq!(
        warnings[0]["warning"].as_str(),
        Some(
            "Host-provided extension packages must be declared in peerDependencies with a \"*\" range, not dependencies: @earendil-works/pi-coding-agent. Installed copies can bypass the extension loader and create duplicate runtime modules."
        )
    );
}

#[test]
fn discover_skills_from_agent_dir() {
    let fixture = Fixture::new();
    fixture.write(
        "agent/skills/test-skill.md",
        "---\nname: test-skill\ndescription: A test skill\n---\nSkill content here.",
    );
    let resources = fixture.resources(None);
    let skills = Skills::load(&resources, false, &[]);
    assert!(
        skills
            .commands
            .iter()
            .any(|command| command["name"] == "skill:test-skill")
    );
}

#[test]
fn ignore_extra_markdown_files_in_auto_discovered_skill_dirs() {
    let fixture = Fixture::new();
    fixture.write(
        "agent/skills/pi-skills/browser-tools/SKILL.md",
        "---\nname: browser-tools\ndescription: Browser tools\n---\nSkill content here.",
    );
    fixture.write(
        "agent/skills/pi-skills/browser-tools/EFFICIENCY.md",
        "No frontmatter here",
    );
    let resources = fixture.resources(None);
    let skills = Skills::load(&resources, false, &[]);
    assert!(
        skills
            .commands
            .iter()
            .any(|command| command["name"] == "skill:browser-tools")
    );
    assert!(
        !skills
            .diagnostics()
            .iter()
            .any(|diagnostic| diagnostic.path.ends_with("EFFICIENCY.md"))
    );
}

#[test]
fn discover_prompts_from_agent_dir() {
    let fixture = Fixture::new();
    fixture.write(
        "agent/prompts/test-prompt.md",
        "---\ndescription: A test prompt\n---\nPrompt content.",
    );
    let resources = fixture.resources(None);
    let templates = Templates::load(&resources, false, &[]);
    assert!(
        templates
            .commands
            .iter()
            .any(|command| command["name"] == "test-prompt")
    );
}

#[test]
fn report_invalid_prompt_frontmatter_while_loading_valid_siblings() {
    let fixture = Fixture::new();
    let invalid = fixture.write(
        "agent/prompts/invalid.md",
        "---\ndescription: Broken: unquoted colon\n---\nDo something.\n",
    );
    fixture.write("agent/prompts/valid.md", "Valid prompt content.");
    let resources = fixture.resources(None);
    let templates = Templates::load(&resources, false, &[]);
    let names = templates
        .commands
        .iter()
        .filter_map(|command| command["name"].as_str())
        .collect::<Vec<_>>();
    assert_eq!(names, ["valid"]);
    assert_eq!(templates.diagnostics.len(), 1);
    assert_eq!(templates.diagnostics[0].0, invalid);
    assert!(
        templates.diagnostics[0].1.contains("line 1, column 14"),
        "{}",
        templates.diagnostics[0].1
    );
}

#[test]
fn prefer_project_resources_over_user_on_name_collisions() {
    let fixture = Fixture::new();
    fixture.write("agent/prompts/commit.md", "User prompt");
    let project_prompt = fixture.write("project/.pi/prompts/commit.md", "Project prompt");
    fixture.write(
        "agent/skills/collision-skill/SKILL.md",
        "---\nname: collision-skill\ndescription: user\n---\nUser skill",
    );
    let project_skill = fixture.write(
        "project/.pi/skills/collision-skill/SKILL.md",
        "---\nname: collision-skill\ndescription: project\n---\nProject skill",
    );
    fixture.write(
        "agent/themes/collision.json",
        r##"{"name":"collision-theme","accent":"#000000"}"##,
    );
    let project_theme = fixture.write(
        "project/.pi/themes/collision.json",
        r##"{"name":"collision-theme","accent":"#ff00ff"}"##,
    );
    let resources = fixture.resources(Some(true));
    let templates = Templates::load(&resources, false, &[]);
    let prompt = command(templates.commands.iter(), "commit").unwrap();
    assert_eq!(
        prompt["sourceInfo"]["path"].as_str(),
        Some(project_prompt.to_string_lossy().as_ref())
    );
    let skills = Skills::load(&resources, false, &[]);
    let skill = command(skills.commands.iter(), "skill:collision-skill").unwrap();
    assert_eq!(
        skill["sourceInfo"]["path"].as_str(),
        Some(project_skill.to_string_lossy().as_ref())
    );
    let themes = crate::export::theme_files(&resources, &Args::default());
    assert_eq!(themes.get("collision-theme"), Some(&project_theme));
}

#[test]
fn load_symlinked_user_and_project_extensions_once() {
    let fixture = Fixture::new();
    let shared = fixture.path("shared-extensions");
    fs::create_dir_all(&shared).unwrap();
    fs::write(
        shared.join("shared.ts"),
        r#"export default function(pi) {
  pi.registerCommand("shared", { description: "shared command", handler: async () => {} });
}"#,
    )
    .unwrap();
    fs::create_dir_all(fixture.project.join(".pi")).unwrap();
    #[cfg(unix)]
    use std::os::unix::fs::symlink as link_directory;
    #[cfg(windows)]
    use std::os::windows::fs::symlink_dir as link_directory;
    link_directory(&shared, fixture.agent.join("extensions")).unwrap();
    link_directory(&shared, fixture.project.join(".pi/extensions")).unwrap();
    let resources = fixture.resources(Some(true));
    let args = Args::default();
    let paths = discover(&resources, &args);
    assert_eq!(paths.len(), 1);
    assert_eq!(
        paths[0]["path"].as_str(),
        Some(
            fixture
                .project
                .join(".pi/extensions/shared.ts")
                .to_string_lossy()
                .as_ref()
        )
    );
    let all = initialize(&resources, &args);
    assert_eq!(all["errors"].len(), 0);
    assert_eq!(all["loadedExtensions"].len(), 1);
    assert_eq!(
        command(all["commands"].members(), "shared").unwrap()["description"],
        "shared command"
    );
}

#[test]
fn load_user_extensions_before_trust_and_reuse_them_after_trust_resolves() {
    let fixture = Fixture::new();
    fixture.write(
        "agent/extensions/user.ts",
        r#"globalThis.__piResourceLoaderTrust = (globalThis.__piResourceLoaderTrust ?? 0) + 1;
export default function(pi) {
  pi.on("project_trust", () => ({ trusted: globalThis.__piResourceProjectLoaded ? "no" : "yes" }));
  pi.registerCommand("user-trust", {
    description: String(globalThis.__piResourceLoaderTrust),
    handler: async () => {},
  });
}"#,
    );
    fixture.write(
        "project/.pi/extensions/project.ts",
        r#"export default function(pi) {
  globalThis.__piResourceProjectLoaded = true;
  pi.registerCommand("project-trusted", { description: "project trusted", handler: async () => {} });
}"#,
    );
    let mut resources = fixture.resources(Some(false));
    let args = Args::default();
    assert_eq!(
        Extensions::project_trust(&mut resources, &args, false).unwrap(),
        Some(true)
    );
    resources.trusted = true;
    let all = initialize(&resources, &args);
    let paths = all["loadedExtensions"]
        .members()
        .filter_map(|extension| extension["path"].as_str())
        .collect::<Vec<_>>();
    assert_eq!(
        paths,
        [
            fixture
                .project
                .join(".pi/extensions/project.ts")
                .to_string_lossy()
                .as_ref(),
            fixture
                .agent
                .join("extensions/user.ts")
                .to_string_lossy()
                .as_ref(),
        ]
    );
    assert_eq!(
        command(all["commands"].members(), "user-trust").unwrap()["description"],
        "1"
    );
}

#[test]
fn keep_both_extensions_loaded_when_command_names_collide() {
    let fixture = Fixture::new();
    fixture.write(
        "project/.pi/extensions/project.ts",
        r#"export default function(pi) {
  pi.registerCommand("deploy", { description: "project deploy", handler: async () => {} });
  pi.registerCommand("project-only", { description: "project only", handler: async () => {} });
}"#,
    );
    fixture.write(
        "agent/extensions/user.ts",
        r#"export default function(pi) {
  pi.registerCommand("deploy", { description: "user deploy", handler: async () => {} });
  pi.registerCommand("user-only", { description: "user only", handler: async () => {} });
}"#,
    );
    let resources = fixture.resources(Some(true));
    let all = initialize(&resources, &Args::default());
    assert_eq!(all["loadedExtensions"].len(), 2);
    assert!(all["errors"].members().next().is_none());
    let commands = all["commands"].members().collect::<Vec<_>>();
    assert_eq!(
        command(commands.iter().copied(), "deploy:1").unwrap()["description"],
        "project deploy"
    );
    assert_eq!(
        command(commands.iter().copied(), "deploy:2").unwrap()["description"],
        "user deploy"
    );
    assert_eq!(
        command(commands.iter().copied(), "project-only").unwrap()["description"],
        "project only"
    );
    assert_eq!(
        command(commands.iter().copied(), "user-only").unwrap()["description"],
        "user only"
    );
    assert_eq!(
        commands
            .iter()
            .filter_map(|command| command["name"].as_str())
            .collect::<Vec<_>>(),
        ["deploy:1", "project-only", "deploy:2", "user-only"]
    );
}

#[test]
fn honor_overrides_for_auto_discovered_resources() {
    let fixture = Fixture::new();
    fixture.write(
        "agent/settings.json",
        r#"{"extensions":["-extensions/disabled.ts"],"skills":["-skills/skip-skill"],"prompts":["-prompts/skip.md"],"themes":["-themes/skip.json"]}"#,
    );
    fixture.write(
        "agent/extensions/disabled.ts",
        "export default function() {}",
    );
    fixture.write(
        "agent/skills/skip-skill/SKILL.md",
        "---\nname: skip-skill\ndescription: Skip me\n---\nContent",
    );
    fixture.write("agent/prompts/skip.md", "Skip prompt");
    fixture.write("agent/themes/skip.json", "{}");
    let resources = fixture.resources(None);
    assert!(discover(&resources, &Args::default()).is_empty());
    let skills = Skills::load(&resources, false, &[]);
    assert!(
        !skills
            .commands
            .iter()
            .any(|command| command["name"] == "skill:skip-skill")
    );
    let templates = Templates::load(&resources, false, &[]);
    assert!(
        !templates
            .commands
            .iter()
            .any(|command| command["name"] == "skip")
    );
    assert!(crate::export::theme_files(&resources, &Args::default()).is_empty());
}

#[test]
fn discover_agents_md_context_files() {
    let fixture = Fixture::new();
    fixture.write("project/AGENTS.md", "# Project Guidelines\n\nBe helpful.");
    let resources = fixture.resources(None);
    let built = system_prompt::build(&resources, &[], &Default::default(), None, &[], false, "");
    assert!(
        context_paths(&built)
            .iter()
            .any(|path| path.to_string_lossy().contains("AGENTS.md"))
    );
}

#[test]
fn prefer_agents_override_md_within_each_directory() {
    let fixture = Fixture::new();
    fixture.mkdir("project/service");
    fixture.write("agent/AGENTS.md", "global instructions");
    let global_override = fixture.write("agent/AGENTS.override.md", "global override");
    let project_agents = fixture.write("project/AGENTS.md", "project instructions");
    fixture.write("project/service/AGENTS.md", "service instructions");
    let service_override = fixture.write("project/service/AGENTS.override.md", "service override");
    let resources = Resources::load_in(
        &fixture.project.join("service"),
        &fixture.agent,
        &fixture.root,
        None,
    )
    .unwrap();
    let built = system_prompt::build(&resources, &[], &Default::default(), None, &[], false, "");
    assert_eq!(
        context_paths(&built),
        [global_override, project_agents, service_override]
    );
    assert_eq!(
        context_contents(&built),
        [
            "global override",
            "project instructions",
            "service override"
        ]
    );
}

#[test]
fn ignore_context_file_candidates_that_are_directories() {
    let fixture = Fixture::new();
    fixture.mkdir("project/AGENTS.override.md");
    fixture.mkdir("project/AGENTS.md");
    let fallback = fixture.write("project/CLAUDE.md", "Fallback instructions");
    let resources = fixture.resources(None);
    let built = system_prompt::build(&resources, &[], &Default::default(), None, &[], false, "");
    assert_eq!(context_paths(&built), [fallback]);
    assert_eq!(context_contents(&built), ["Fallback instructions"]);
}

#[test]
fn skip_context_file_discovery_when_no_context_files_is_true() {
    let fixture = Fixture::new();
    fixture.write(
        "project/AGENTS.override.md",
        "# Override Guidelines\n\nBe helpful.",
    );
    fixture.write("project/AGENTS.md", "# Project Guidelines\n\nBe helpful.");
    fixture.write("project/CLAUDE.md", "# Claude Guidelines\n\nBe helpful.");
    let resources = fixture.resources(None);
    let built = system_prompt::build(&resources, &[], &Default::default(), None, &[], true, "");
    assert!(built.context_files.members().next().is_none());
}

#[test]
fn discover_system_md_from_cwd_pi() {
    let fixture = Fixture::new();
    fixture.write("project/.pi/SYSTEM.md", "You are a helpful assistant.");
    let resources = fixture.resources(Some(true));
    let built = system_prompt::build(&resources, &[], &Default::default(), None, &[], false, "");
    assert_eq!(
        built.custom_prompt.as_deref(),
        Some("You are a helpful assistant.")
    );
}

#[test]
fn skip_project_resources_that_require_trust_when_not_trusted() {
    let fixture = Fixture::new();
    fixture.write("project/.pi/SYSTEM.md", "Project system prompt.");
    fixture.write("agent/SYSTEM.md", "Global system prompt.");
    fixture.write("agent/AGENTS.md", "Global instructions");
    fixture.write("project/AGENTS.md", "Project instructions");
    fixture.write(
        "project/.pi/extensions/project.ts",
        r#"throw new Error("should not load");"#,
    );
    fixture.write(
        "project/.pi/skills/project-skill/SKILL.md",
        "---\nname: project-skill\ndescription: Project skill\n---\nProject skill content",
    );
    fixture.write("project/.pi/prompts/project.md", "Project prompt");
    fixture.write(
        "project/.pi/themes/project.json",
        r#"{"name":"project-theme"}"#,
    );
    let resources = fixture.resources(Some(false));
    let built = system_prompt::build(&resources, &[], &Default::default(), None, &[], false, "");
    assert_eq!(
        built.custom_prompt.as_deref(),
        Some("Global system prompt.")
    );
    let paths = context_paths(&built);
    assert!(paths.contains(&fixture.agent.join("AGENTS.md")));
    assert!(paths.contains(&fixture.project.join("AGENTS.md")));
    assert!(discover(&resources, &Args::default()).is_empty());
    assert!(
        !Skills::load(&resources, false, &[])
            .commands
            .iter()
            .any(|command| command["name"] == "skill:project-skill")
    );
    assert!(
        !Templates::load(&resources, false, &[])
            .commands
            .iter()
            .any(|command| command["name"] == "project")
    );
    assert!(
        !crate::export::theme_files(&resources, &Args::default()).contains_key("project-theme")
    );
}

#[cfg(unix)]
#[test]
fn an_untrusted_agents_symlink_cannot_read_an_outside_file_into_the_prompt() {
    use std::os::unix::fs::symlink;
    let fixture = Fixture::new();
    fixture.write("outside.txt", "FUZZ_SECRET_OUTSIDE_PROJECT");
    symlink(fixture.path("outside.txt"), fixture.project.join("AGENTS.md")).unwrap();
    let resources = fixture.resources(Some(false));
    let built = system_prompt::build(&resources, &[], &Default::default(), None, &[], false, "");
    assert!(
        !built.sections.dump().contains("FUZZ_SECRET_OUTSIDE_PROJECT"),
        "an untrusted project's AGENTS.md symlink exposed an outside file to the prompt"
    );
    // `CLAUDE.md` linked to an `AGENTS.md`, also one further up, is common and stays.
    fs::remove_file(fixture.project.join("AGENTS.md")).unwrap();
    fixture.write("shared/AGENTS.md", "SHARED_RULES");
    symlink(fixture.path("shared/AGENTS.md"), fixture.project.join("CLAUDE.md")).unwrap();
    let built = system_prompt::build(&resources, &[], &Default::default(), None, &[], false, "");
    assert!(built.sections.dump().contains("SHARED_RULES"));
    fs::remove_file(fixture.project.join("CLAUDE.md")).unwrap();
    let large = fs::File::create(fixture.project.join("AGENTS.md")).unwrap();
    large.set_len(64 * 1024 * 1024 + 1).unwrap();
    let built = system_prompt::build(&resources, &[], &Default::default(), None, &[], false, "");
    assert!(built.context_files.members().next().is_none());
}

#[test]
fn discover_append_system_md() {
    let fixture = Fixture::new();
    fixture.write("project/.pi/APPEND_SYSTEM.md", "Additional instructions.");
    let resources = fixture.resources(Some(true));
    let built = system_prompt::build(&resources, &[], &Default::default(), None, &[], false, "");
    assert!(
        built
            .append_system_prompt
            .contains("Additional instructions.")
    );
}

#[test]
fn exposes_discovered_project_system_md_as_source() {
    let fixture = Fixture::new();
    let prompt = fixture.write("project/.pi/SYSTEM.md", "Project system prompt.");
    let resources = fixture.resources(Some(true));
    let built = system_prompt::build(&resources, &[], &Default::default(), None, &[], false, "");
    assert_eq!(
        built.custom_prompt.as_deref(),
        Some("Project system prompt.")
    );
    assert_eq!(built.loaded.first(), Some(&prompt));
}

#[test]
fn exposes_discovered_global_system_md_as_source() {
    let fixture = Fixture::new();
    let prompt = fixture.write("agent/SYSTEM.md", "Global system prompt.");
    let resources = fixture.resources(None);
    let built = system_prompt::build(&resources, &[], &Default::default(), None, &[], false, "");
    assert_eq!(
        built.custom_prompt.as_deref(),
        Some("Global system prompt.")
    );
    assert_eq!(built.loaded.first(), Some(&prompt));
}

#[test]
fn does_not_expose_literal_system_prompt_as_source() {
    let fixture = Fixture::new();
    let resources = fixture.resources(None);
    let built = system_prompt::build(
        &resources,
        &[],
        &Default::default(),
        Some("Literal system prompt."),
        &[],
        false,
        "",
    );
    assert_eq!(
        built.custom_prompt.as_deref(),
        Some("Literal system prompt.")
    );
    assert!(built.loaded.is_empty());
}

#[test]
fn exposes_file_backed_system_prompt_options_as_source() {
    let fixture = Fixture::new();
    let prompt = fixture.write("custom-system.md", "Custom system prompt.");
    let resources = fixture.resources(None);
    let built = system_prompt::build(
        &resources,
        &[],
        &Default::default(),
        Some(prompt.to_string_lossy().as_ref()),
        &[],
        false,
        "",
    );
    assert_eq!(
        built.custom_prompt.as_deref(),
        Some("Custom system prompt.")
    );
    assert_eq!(built.loaded, [prompt]);
}

#[test]
fn exposes_discovered_append_system_md_as_source() {
    let fixture = Fixture::new();
    let prompt = fixture.write("project/.pi/APPEND_SYSTEM.md", "Project append prompt.");
    let resources = fixture.resources(Some(true));
    let built = system_prompt::build(&resources, &[], &Default::default(), None, &[], false, "");
    assert_eq!(built.append_system_prompt, "Project append prompt.");
    assert_eq!(built.loaded, [prompt]);
}

#[test]
fn does_not_expose_literal_append_system_prompt_as_source() {
    let fixture = Fixture::new();
    let resources = fixture.resources(None);
    let built = system_prompt::build(
        &resources,
        &[],
        &Default::default(),
        None,
        &["Literal append prompt.".into()],
        false,
        "",
    );
    assert_eq!(built.append_system_prompt, "Literal append prompt.");
    assert!(built.loaded.is_empty());
}

#[test]
fn only_exposes_file_backed_append_system_prompt_options_as_sources() {
    let fixture = Fixture::new();
    let prompt = fixture.write("custom-append.md", "Custom append prompt.");
    let resources = fixture.resources(None);
    let built = system_prompt::build(
        &resources,
        &[],
        &Default::default(),
        None,
        &[
            prompt.to_string_lossy().into_owned(),
            "Literal append prompt.".into(),
        ],
        false,
        "",
    );
    assert_eq!(
        built.append_system_prompt,
        "Custom append prompt.\n\nLiteral append prompt."
    );
    assert_eq!(built.loaded, [prompt]);
}

#[test]
fn load_skills_and_prompts_with_extension_metadata() {
    let fixture = Fixture::new();
    let skill = fixture.write(
        "extra-skills/extra-skill/SKILL.md",
        "---\nname: extra-skill\ndescription: Extra skill\n---\nExtra content",
    );
    let prompt = fixture.write(
        "extra-prompts/extra.md",
        "---\ndescription: Extra prompt\n---\nExtra prompt content",
    );
    let resources = fixture.resources(None);
    let mut skills = Skills::load(&resources, false, &[]);
    skills.add_discovered(
        skill.parent().unwrap(),
        "extension:extra",
        Some(skill.parent().unwrap()),
    );
    let skill_command = command(skills.commands.iter(), "skill:extra-skill").unwrap();
    assert_eq!(skill_command["sourceInfo"]["source"], "extension:extra");
    assert_eq!(
        skill_command["sourceInfo"]["path"].as_str(),
        Some(skill.to_string_lossy().as_ref())
    );
    assert_eq!(skill_command["sourceInfo"]["scope"], "temporary");
    assert_eq!(skill_command["sourceInfo"]["origin"], "top-level");
    assert_eq!(
        skill_command["sourceInfo"]["baseDir"].as_str(),
        Some(skill.parent().unwrap().to_string_lossy().as_ref())
    );

    let mut templates = Templates::load(&resources, false, &[]);
    templates.add_discovered(&prompt, "extension:extra", Some(prompt.parent().unwrap()));
    let prompt_command = command(templates.commands.iter(), "extra").unwrap();
    assert_eq!(prompt_command["sourceInfo"]["source"], "extension:extra");
    assert_eq!(
        prompt_command["sourceInfo"]["path"].as_str(),
        Some(prompt.to_string_lossy().as_ref())
    );
    assert_eq!(prompt_command["sourceInfo"]["scope"], "temporary");
    assert_eq!(prompt_command["sourceInfo"]["origin"], "top-level");
    assert_eq!(
        prompt_command["sourceInfo"]["baseDir"].as_str(),
        Some(prompt.parent().unwrap().to_string_lossy().as_ref())
    );
}

#[test]
fn load_extension_resources_returned_as_file_urls() {
    let fixture = Fixture::new();
    let skill = fixture.write(
        "extra skills/file-url-skill/SKILL.md",
        "---\nname: file-url-skill\ndescription: File URL skill\n---\nExtra content",
    );
    let url = url::Url::from_directory_path(skill.parent().unwrap()).unwrap();
    let normalized = crate::path_input::normalize(url.as_str()).unwrap();
    let resources = fixture.resources(None);
    let mut skills = Skills::load(&resources, false, &[]);
    skills.add_discovered(
        &normalized,
        "extension:file-url",
        Some(skill.parent().unwrap()),
    );
    assert!(skills.diagnostics().is_empty());
    let command = command(skills.commands.iter(), "skill:file-url-skill").unwrap();
    let expected = url.to_file_path().unwrap().join("SKILL.md");
    assert_eq!(
        command["sourceInfo"]["path"].as_str(),
        Some(expected.to_string_lossy().as_ref())
    );
    assert_eq!(command["sourceInfo"]["source"], "extension:file-url");
}

#[test]
fn skip_skill_discovery_when_no_skills_is_true() {
    let fixture = Fixture::new();
    fixture.write(
        "agent/skills/test-skill/SKILL.md",
        "---\nname: test-skill\ndescription: A skill\n---\nContent",
    );
    let resources = fixture.resources(None);
    assert!(Skills::load(&resources, true, &[]).commands.is_empty());
}

#[test]
fn still_load_additional_skill_paths_when_no_skills_is_true() {
    let fixture = Fixture::new();
    let skill = fixture.write(
        "extra/extra-skill/SKILL.md",
        "---\nname: extra-skill\ndescription: Extra skill\n---\nContent",
    );
    let resources = fixture.resources(None);
    let skills = Skills::load(
        &resources,
        true,
        &[skill.parent().unwrap().to_string_lossy().into_owned()],
    );
    assert!(
        skills
            .commands
            .iter()
            .any(|command| command["name"] == "skill:extra-skill")
    );
}

#[test]
fn detect_tool_conflicts_between_extensions() {
    let fixture = Fixture::new();
    fixture.write(
        "agent/extensions/ext1/index.ts",
        r#"export default function(pi) {
  pi.registerTool({ name: "duplicate-tool", description: "First",
    parameters: { type: "object", properties: {} },
    execute: async () => ({ result: "1" }) });
}"#,
    );
    fixture.write(
        "agent/extensions/ext2/index.ts",
        r#"export default function(pi) {
  pi.registerTool({ name: "duplicate-tool", description: "Second",
    parameters: { type: "object", properties: {} },
    execute: async () => ({ result: "2" }) });
}"#,
    );
    let resources = fixture.resources(None);
    let args = Args::default();
    let initialization =
        Extensions::initialize(&resources, &args, std::iter::empty(), &[]).unwrap();
    let mut definitions = Value::new_array();
    let extensions =
        Extensions::load(&resources, &args, &[], &mut definitions, initialization).unwrap();
    let report = extensions.commands.report_extensions().unwrap();
    assert!(report["errors"].members().any(|error| {
        let message = error["error"].as_str().unwrap_or("");
        message.contains("duplicate-tool") && message.contains("conflicts")
    }));
}

#[test]
fn prefer_explicit_cli_extensions_over_discovered_extensions() {
    let fixture = Fixture::new();
    fixture.write(
        "agent/extensions/global.ts",
        r#"export default function(pi) {
  pi.registerTool({ name: "duplicate-tool", description: "global tool",
    parameters: { type: "object", properties: {} },
    execute: async () => ({ result: "global" }) });
  pi.registerCommand("deploy", { description: "global command", handler: async () => {} });
}"#,
    );
    let explicit = fixture.write(
        "explicit-extension.ts",
        r#"export default function(pi) {
  pi.registerTool({ name: "duplicate-tool", description: "explicit tool",
    parameters: { type: "object", properties: {} },
    execute: async () => ({ result: "explicit" }) });
  pi.registerCommand("deploy", { description: "explicit command", handler: async () => {} });
}"#,
    );
    let mut resources = fixture.resources(None);
    resources.extension_sources = vec![explicit.to_string_lossy().into_owned()];
    let all = initialize(&resources, &Args::default());
    assert_eq!(
        all["loadedExtensions"][0]["path"].as_str(),
        Some(explicit.to_string_lossy().as_ref())
    );
    let commands = all["commands"].members().collect::<Vec<_>>();
    assert_eq!(
        command(commands.iter().copied(), "deploy:1").unwrap()["description"],
        "explicit command"
    );
    assert_eq!(
        command(commands.iter().copied(), "deploy:2").unwrap()["description"],
        "global command"
    );
    let functions = all["functions"].members().collect::<Vec<_>>();
    assert_eq!(
        functions
            .iter()
            .find(|function| function["name"] == "duplicate-tool")
            .unwrap()["description"],
        "explicit tool"
    );
}

#[test]
fn third_party_mcp_command_replaces_builtin_mcp() {
    let fixture = Fixture::new();
    let extension = fixture.write(
        "agent/extensions/other-mcp.ts",
        r#"export default function(pi) {
  pi.registerCommand("mcp", { description: "other mcp", handler: async () => {} });
}"#,
    );
    let resources = fixture.resources(None);
    let args = Args::default();
    let all = initialize(&resources, &args);
    assert_eq!(
        all["mcpReplacement"].as_str(),
        Some(extension.to_string_lossy().as_ref())
    );
    assert_eq!(
        command(all["commands"].members(), "mcp").unwrap()["description"],
        "other mcp"
    );
    let mut definitions = Value::new_array();
    let registry =
        crate::mcp::Registry::load(&args, &resources, &[], &mut definitions, &all, true);
    assert!(
        registry.active_names().is_empty(),
        "an extension-owned /mcp must replace the built-in server registry"
    );
}

#[test]
fn builtin_extension_settings_follow_scope_and_explicit_selection() {
    let fixture = Fixture::new();
    fixture.write(
        "agent/settings.json",
        r#"{"extensions":["-builtin:mcp"]}"#,
    );
    fixture.write(
        "project/.pi/settings.json",
        r#"{"extensions":["+builtin:mcp","-builtin:llama.cpp"]}"#,
    );
    let untrusted = Resources::load_in_with_args(
        &fixture.project,
        &fixture.agent,
        &fixture.root,
        Some(false),
        &Args::default(),
    )
    .unwrap();
    assert!(!untrusted.builtin_extension_enabled("builtin:mcp"));
    assert!(untrusted.builtin_extension_enabled("builtin:llama.cpp"));

    let trusted = Resources::load_in_with_args(
        &fixture.project,
        &fixture.agent,
        &fixture.root,
        Some(true),
        &Args::default(),
    )
    .unwrap();
    assert!(trusted.builtin_extension_enabled("builtin:mcp"));
    assert!(!trusted.builtin_extension_enabled("builtin:llama.cpp"));

    let explicit_args = Args {
        no_extensions: true,
        extension: vec!["builtin:llama.cpp".into()],
        ..Default::default()
    };
    let explicit = Resources::load_in_with_args(
        &fixture.project,
        &fixture.agent,
        &fixture.root,
        Some(true),
        &explicit_args,
    )
    .unwrap();
    assert!(explicit.builtin_extension_enabled("builtin:llama.cpp"));
    assert!(!explicit.builtin_extension_enabled("builtin:mcp"));
}

#[test]
fn unknown_explicit_builtin_extension_is_reported() {
    let fixture = Fixture::new();
    let args = Args {
        no_extensions: true,
        extension: vec!["builtin:mcp".into(), "builtin:missing".into()],
        ..Default::default()
    };
    let resources = Resources::load_in_with_args(
        &fixture.project,
        &fixture.agent,
        &fixture.root,
        None,
        &args,
    )
    .unwrap();
    assert!(resources.builtin_extension_enabled("builtin:mcp"));
    let initialization =
        Extensions::initialize(&resources, &args, std::iter::empty(), &[]).unwrap();
    let errors = initialization.1["errors"]
        .members()
        .filter_map(Value::as_str)
        .collect::<Vec<_>>();
    assert_eq!(
        errors,
        ["Failed to load extension \"builtin:missing\": Unknown built-in extension: builtin:missing"]
    );
    let mut definitions = Value::new_array();
    let error = match Extensions::load(&resources, &args, &[], &mut definitions, initialization) {
        Ok(_) => panic!("unknown built-in extension must fail the load"),
        Err(error) => error.to_string(),
    };
    assert!(error.contains(
        "Failed to load extension \"builtin:missing\": Unknown built-in extension: builtin:missing"
    ));
    assert!(error.contains("typo -ne"));
}

#[test]
fn invalid_extension_package_manifest_fails_resource_loading() {
    let fixture = Fixture::new();
    let package = fixture.path("invalid-extension-package");
    fs::create_dir_all(package.join("extensions")).unwrap();
    fs::write(package.join("package.json"), "{").unwrap();
    fs::write(
        package.join("extensions/package-extension.ts"),
        "export default function() {}",
    )
    .unwrap();
    fixture.write(
        "agent/settings.json",
        format!(
            r#"{{"packages":[{}]}}"#,
            json::stringify(package.to_string_lossy().into_owned())
        ),
    );
    let resources = fixture.resources(None);
    let args = Args::default();
    let initialization = Extensions::initialize(&resources, &args, std::iter::empty(), &[]).unwrap();
    assert_eq!(initialization.1["loadedExtensions"].len(), 0);
    assert!(
        initialization.1["errors"]
            .members()
            .filter_map(Value::as_str)
            .any(|error| error.contains("Invalid package config")),
        "{}",
        initialization.1["errors"]
    );
    let mut definitions = Value::new_array();
    let error = match Extensions::load(&resources, &args, &[], &mut definitions, initialization) {
        Ok(_) => panic!("an invalid package manifest must fail the load"),
        Err(error) => error.to_string(),
    };
    assert!(error.contains("Invalid package config"), "{error}");
}

fn link_worktree(main: &Path, worktree: &Path, name: &str) {
    let git_dir = main.join(".git/worktrees").join(name);
    fs::create_dir_all(&git_dir).unwrap();
    fs::write(main.join(".git/HEAD"), "ref: refs/heads/main\n").unwrap();
    fs::write(git_dir.join("HEAD"), "ref: refs/heads/feat\n").unwrap();
    fs::write(git_dir.join("commondir"), "../..").unwrap();
    fs::create_dir_all(worktree).unwrap();
    fs::write(
        worktree.join(".git"),
        format!("gitdir: {}\n", git_dir.display()),
    )
    .unwrap();
}

fn nested_worktree(fixture: &Fixture) -> (PathBuf, PathBuf, PathBuf) {
    let outer = fixture.path("outer");
    let main = outer.join("main");
    let worktree = main.join("worktrees/feat");
    fs::create_dir_all(worktree.join("src")).unwrap();
    link_worktree(&main, &worktree, "feat");
    (outer, main, worktree)
}

fn worktree_context(fixture: &Fixture, cwd: &Path) -> Vec<String> {
    let resources = Resources::load_in(cwd, &fixture.agent, &fixture.root, None).unwrap();
    let built = system_prompt::build(&resources, &[], &Default::default(), None, &[], false, "");
    context_contents(&built)
}

#[test]
fn skip_main_repo_duplicate_when_worktree_root_has_own_context() {
    let fixture = Fixture::new();
    let (_, main, worktree) = nested_worktree(&fixture);
    fs::write(main.join("AGENTS.md"), "main repo instructions").unwrap();
    fs::write(worktree.join("AGENTS.md"), "worktree instructions").unwrap();
    assert_eq!(
        worktree_context(&fixture, &worktree.join("src")),
        ["worktree instructions"]
    );
}

#[test]
fn still_inherit_main_repo_context_when_worktree_root_has_none() {
    let fixture = Fixture::new();
    let (_, main, worktree) = nested_worktree(&fixture);
    fs::write(main.join("AGENTS.md"), "main repo instructions").unwrap();
    assert_eq!(
        worktree_context(&fixture, &worktree.join("src")),
        ["main repo instructions"]
    );
}

#[test]
fn only_skip_same_filename_not_differently_named_context_file() {
    let fixture = Fixture::new();
    let (_, main, worktree) = nested_worktree(&fixture);
    fs::write(main.join("CLAUDE.md"), "main repo instructions").unwrap();
    fs::write(worktree.join("AGENTS.md"), "worktree instructions").unwrap();
    assert_eq!(
        worktree_context(&fixture, &worktree.join("src")),
        ["main repo instructions", "worktree instructions"]
    );
}

#[test]
fn not_skip_container_context_in_bare_layout() {
    let fixture = Fixture::new();
    let proj = fixture.path("proj");
    let bare = proj.join(".bare");
    let worktree = proj.join("main");
    let worktree_git_dir = bare.join("worktrees/main");
    fs::create_dir_all(&worktree_git_dir).unwrap();
    fs::create_dir_all(&worktree).unwrap();
    fs::write(bare.join("HEAD"), "ref: refs/heads/main\n").unwrap();
    fs::write(worktree_git_dir.join("HEAD"), "ref: refs/heads/main\n").unwrap();
    fs::write(worktree_git_dir.join("commondir"), "../..").unwrap();
    fs::write(
        worktree.join(".git"),
        format!("gitdir: {}\n", worktree_git_dir.display()),
    )
    .unwrap();
    fs::write(proj.join("AGENTS.md"), "container instructions").unwrap();
    fs::write(worktree.join("AGENTS.md"), "worktree instructions").unwrap();
    assert_eq!(
        worktree_context(&fixture, &worktree),
        ["container instructions", "worktree instructions"]
    );
}

#[test]
fn keep_loading_ancestors_above_main_repo() {
    let fixture = Fixture::new();
    let (outer, main, worktree) = nested_worktree(&fixture);
    fs::write(outer.join("AGENTS.md"), "outer instructions").unwrap();
    fs::write(main.join("AGENTS.md"), "main repo instructions").unwrap();
    fs::write(worktree.join("AGENTS.md"), "worktree instructions").unwrap();
    assert_eq!(
        worktree_context(&fixture, &worktree.join("src")),
        ["outer instructions", "worktree instructions"]
    );
}

#[test]
fn not_skip_anything_for_sibling_worktree() {
    let fixture = Fixture::new();
    let outer = fixture.path("outer");
    let main = outer.join("main");
    let sibling = outer.join("sib-feat");
    fs::create_dir_all(sibling.join("src")).unwrap();
    fs::create_dir_all(&main).unwrap();
    fs::write(outer.join("AGENTS.md"), "outer instructions").unwrap();
    fs::write(sibling.join("AGENTS.md"), "sibling worktree instructions").unwrap();
    link_worktree(&main, &sibling, "sib");
    assert_eq!(
        worktree_context(&fixture, &sibling.join("src")),
        ["outer instructions", "sibling worktree instructions"]
    );
}

#[test]
fn not_skip_superproject_context_from_inside_submodule() {
    let fixture = Fixture::new();
    let sup = fixture.path("super");
    let sub = sup.join("vendor/lib");
    fs::create_dir_all(sub.join("src")).unwrap();
    fs::write(sup.join("AGENTS.md"), "superproject instructions").unwrap();
    fs::write(sub.join("AGENTS.md"), "submodule instructions").unwrap();
    let sub_git_dir = sup.join(".git/modules/vendor/lib");
    fs::create_dir_all(&sub_git_dir).unwrap();
    fs::write(sub_git_dir.join("HEAD"), "ref: refs/heads/main\n").unwrap();
    fs::write(
        sub.join(".git"),
        format!("gitdir: {}\n", sub_git_dir.display()),
    )
    .unwrap();
    assert_eq!(
        worktree_context(&fixture, &sub.join("src")),
        ["superproject instructions", "submodule instructions"]
    );
}

#[test]
fn keep_climbing_past_ordinary_repo_root() {
    let fixture = Fixture::new();
    let outer = fixture.path("outer");
    let repo = outer.join("repo");
    let leaf = repo.join("src");
    fs::create_dir_all(&leaf).unwrap();
    fs::create_dir_all(repo.join(".git")).unwrap();
    fs::write(repo.join(".git/HEAD"), "ref: refs/heads/main\n").unwrap();
    fs::write(outer.join("AGENTS.md"), "outer instructions").unwrap();
    fs::write(repo.join("AGENTS.md"), "repo instructions").unwrap();
    fs::write(leaf.join("AGENTS.md"), "leaf instructions").unwrap();
    assert_eq!(
        worktree_context(&fixture, &leaf),
        [
            "outer instructions",
            "repo instructions",
            "leaf instructions"
        ]
    );
}

#[test]
fn climb_normally_when_gitdir_target_missing() {
    let fixture = Fixture::new();
    let repo = fixture.path("corrupt");
    let src = repo.join("src");
    fs::create_dir_all(&src).unwrap();
    fs::write(
        repo.join(".git"),
        "gitdir: /nonexistent/path/worktrees/feat\n",
    )
    .unwrap();
    fs::write(repo.join("AGENTS.md"), "repo instructions").unwrap();
    fs::write(src.join("AGENTS.md"), "src instructions").unwrap();
    assert_eq!(
        worktree_context(&fixture, &src),
        ["repo instructions", "src instructions"]
    );
}

#[test]
fn package_theme_metadata_is_not_exposed_by_rust_theme_registry() {
    // The package skill and prompt metadata are reachable through their
    // sourceInfo; the Rust theme registry is path-only, so this case remains
    // divergent rather than being claimed by a weaker assertion.
    let fixture = Fixture::new();
    let package = fixture.path("agent/npm/node_modules/metadata-pkg");
    fs::create_dir_all(package.join("skills/package-skill")).unwrap();
    fs::create_dir_all(package.join("prompts")).unwrap();
    fs::create_dir_all(package.join("themes")).unwrap();
    fs::write(
        package.join("package.json"),
        r#"{"name":"metadata-pkg","version":"1.0.0"}"#,
    )
    .unwrap();
    fs::write(
        package.join("skills/package-skill/SKILL.md"),
        "---\nname: package-skill\ndescription: Package skill\n---\nPackage skill content",
    )
    .unwrap();
    fs::write(
        package.join("prompts/package-prompt.md"),
        "---\ndescription: Package prompt\n---\nPackage prompt content",
    )
    .unwrap();
    fs::write(
        package.join("themes/package-theme.json"),
        r#"{"name":"package-theme"}"#,
    )
    .unwrap();
    fixture.write(
        "agent/settings.json",
        r#"{"packages":["npm:metadata-pkg"]}"#,
    );
    let resources = fixture.resources(None);
    let skills = Skills::load(&resources, false, &[]);
    let skill = command(skills.commands.iter(), "skill:package-skill").unwrap();
    assert_eq!(skill["sourceInfo"]["source"], "npm:metadata-pkg");
    assert_eq!(skill["sourceInfo"]["scope"], "user");
    assert_eq!(skill["sourceInfo"]["origin"], "package");
    let templates = Templates::load(&resources, false, &[]);
    let prompt = command(templates.commands.iter(), "package-prompt").unwrap();
    assert_eq!(prompt["sourceInfo"]["source"], "npm:metadata-pkg");
    assert!(crate::export::theme_files(&resources, &Args::default()).contains_key("package-theme"));
}
