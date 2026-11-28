//! Prepare the provider index and extension worker assets at build time.
use std::collections::BTreeMap;
use std::fmt::Write;
use std::path::PathBuf;
use std::{env, fs, path::Path};

fn index(source: &str, name: &str, out: &Path, index: &mut String) {
    println!("cargo:rerun-if-changed={source}");
    let input = fs::read_to_string(source).expect("read bundled models");
    let mut groups = BTreeMap::new();
    for (position, line) in input.lines().enumerate() {
        let model = json::parse(line).expect("valid bundled model");
        let field = |key: &str| {
            model[key]
                .as_str()
                .expect("model metadata string")
                .to_owned()
        };
        let group = groups
            .entry((field("type"), field("provider")))
            .or_insert_with(BTreeMap::new);
        // The original registry keeps the last definition for a duplicate ID.
        let id = field("id");
        let position = group
            .get(&id)
            .map_or(position, |(first, _, _, _, _)| *first);
        let public = !model.has_key("headers") && !model.has_key("apiKey");
        group.insert(id, (position, field("name"), field("api"), line, public));
    }
    writeln!(index, "static {name}: [Group; {}] = [", groups.len()).unwrap();
    for (i, ((kind, provider), rows)) in groups.into_iter().enumerate() {
        let filename = format!("{name}-{i}.jsonl");
        let mut data = String::new();
        let public = rows.values().all(|(_, _, _, _, public)| *public);
        writeln!(index, "Group {{ kind:{kind:?}, provider:{provider:?}, source:include_str!({filename:?}), public:{public}, decoded:OnceLock::new(), summaries:&[").unwrap();
        let mut rows = rows.into_iter().collect::<Vec<_>>();
        rows.sort_by_key(|(_, (position, ..))| *position);
        for (id, (_, display_name, api, line, _)) in rows {
            writeln!(data, "{line}").unwrap();
            writeln!(index, "({id:?},{display_name:?},{api:?}),").unwrap();
        }
        fs::write(out.join(filename), data).expect("write provider catalog");
        writeln!(index, "] }},").unwrap();
    }
    writeln!(index, "];").unwrap();
}

// The extension module bundle embeds the pinned static model catalog. Keeping
// it here, rather than in the initialize request, avoids duplicating ~850 KB of
// JSON on the wire and keeps the generated module separate from runtime auth.
fn pack_builtin_catalog(out: &Path) -> PathBuf {
    let mut groups: BTreeMap<String, BTreeMap<String, Vec<String>>> = BTreeMap::new();
    for source in ["data/chat-models.jsonl", "data/additional-models.jsonl"] {
        println!("cargo:rerun-if-changed={source}");
        let input = fs::read_to_string(source).expect("read bundled models");
        for line in input.lines() {
            let model = json::parse(line).expect("valid bundled model");
            let kind = model["type"].as_str().expect("model type").to_owned();
            let provider = model["provider"]
                .as_str()
                .expect("model provider")
                .to_owned();
            groups
                .entry(kind)
                .or_default()
                .entry(provider)
                .or_default()
                .push(line.to_owned());
        }
    }
    let mut data = json::JsonValue::new_object();
    for (kind, providers) in groups {
        let mut by_provider = json::JsonValue::new_object();
        for (provider, lines) in providers {
            by_provider[&provider] = lines.join("\n").into();
        }
        data[&kind] = by_provider;
    }
    let path = out.join("builtin-catalog-data.mjs");
    fs::write(
        &path,
        format!("const __PI_BUILTIN_CATALOG_DATA__ = {};\n", data.dump()),
    )
    .expect("write builtin catalog data");
    path
}

// The Node worker receives its embedded modules together in its first request.
fn pack_extension_modules(out: &Path, builtin_catalog_data: &Path) {
    let modules: &[(&str, &[&str])] = &[
        ("themeApi", &["src/extensions/theme-api.mjs"]),
        ("coreApi", &["src/extensions/core-api.mjs"]),
        ("customUi", &["src/extensions/custom-ui.mjs"]),
        (
            "renderComponents",
            &[
                "vendor/pi-tui/text.mjs",
                "src/extensions/render-components.mjs",
                "vendor/pi-tui/keys.mjs",
                "src/extensions/terminal-image.mjs",
            ],
        ),
        ("transcriptHelpers", &["vendor/pi-ai/transcript.mjs"]),
        ("modelUtils", &["vendor/pi-ai/model-utils.mjs"]),
        ("toolValidation", &["vendor/typebox/validation.mjs"]),
        ("agentCore", &["src/extensions/agent-core.mjs"]),
        ("modelStream", &["src/extensions/model-stream.mjs"]),
        ("packageManager", &["src/extensions/package-manager.mjs"]),
        ("resourceLoader", &["src/extensions/resource-loader.mjs"]),
        ("typebox", &["vendor/typebox/index.mjs"]),
    ];
    let mut sources = json::JsonValue::new_object();
    for &(name, files) in modules {
        let mut source = String::new();
        for file in files {
            println!("cargo:rerun-if-changed={file}");
            source.push_str(&fs::read_to_string(file).expect("read extension module"));
            source.push('\n');
        }
        sources[name] = source.into();
    }
    let mut source =
        fs::read_to_string(builtin_catalog_data).expect("read generated builtin catalog");
    for file in [
        "vendor/pi-ai/models.mjs",
        "src/extensions/builtin-oauth.mjs",
        "src/extensions/builtin-catalog.mjs",
    ] {
        println!("cargo:rerun-if-changed={file}");
        source.push_str(&fs::read_to_string(file).expect("read builtin catalog module"));
        source.push('\n');
    }
    sources["builtinCatalog"] = source.into();
    let compressed = miniz_oxide::deflate::compress_to_vec(sources.dump().as_bytes(), 6);
    fs::write(out.join("extension-modules.deflate"), compressed).expect("write extension modules");
}

fn main() {
    let out = PathBuf::from(env::var_os("OUT_DIR").expect("Cargo output directory"));
    let builtin_catalog_data = pack_builtin_catalog(&out);
    pack_extension_modules(&out, &builtin_catalog_data);
    let mut generated = String::new();
    index("data/chat-models.jsonl", "CHAT", &out, &mut generated);
    index(
        "data/additional-models.jsonl",
        "ADDITIONAL",
        &out,
        &mut generated,
    );
    fs::write(out.join("catalog.rs"), generated).expect("write provider index");
}
