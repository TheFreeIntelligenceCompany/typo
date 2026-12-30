//! Model scope resolution for startup, the terminal selector, and model cycling.
use crate::{catalog, thinking};
use json::JsonValue as Value;

#[derive(Clone)]
pub struct ScopedModel {
    pub model: Value,
    pub level: Option<&'static str>,
}

pub(crate) fn startup<'a>(
    scope: &'a [ScopedModel],
    provider: Option<&str>,
    model: Option<&str>,
    preference: Option<bool>,
    explicit_scope: bool,
    default_offered: bool,
) -> Option<&'a ScopedModel> {
    let mode = catalog::startup_mode(provider, preference);
    let mut eligible = scope.iter().filter(|s| {
        explicit_scope || mode.is_none_or(|free| {
            s.model["provider"].as_str().is_some_and(crate::freepi::is_freepi_provider) == free
        })
    });
    let preferred = eligible.clone().find(|s| {
        s.model["provider"].as_str() == provider
            && model.is_some_and(|id| crate::freepi::catalog::matches_id(&s.model, id))
    });
    // Favourites do not replace a saved default that can be used; a `--models` list does limit it.
    // A list alone is also not permission to drop confidential inference.
    if (default_offered && !explicit_scope) || provider == Some(crate::freepi::PRIVATE_PROVIDER_ID) {
        return preferred;
    }
    // Claude Code is a start model only as the saved default or in a list typed for this run.
    preferred.or_else(|| eligible.find(|s| explicit_scope || s.model["provider"] != crate::claude_code::PROVIDER))
}

/// The models a name or pattern may match: Claude Code's only when it is asked for by name.
fn by_name(models: &[Value], claude: bool) -> std::borrow::Cow<'_, [Value]> {
    if claude || !models.iter().any(|m| m["provider"] == crate::claude_code::PROVIDER) {
        return models.into();
    }
    models.iter().filter(|m| m["provider"] != crate::claude_code::PROVIDER).cloned().collect()
}

pub fn key(model: &Value) -> (&str, &str) {
    (
        model["provider"].as_str().unwrap_or(""),
        model["id"].as_str().unwrap_or(""),
    )
}

#[derive(Clone, Copy, PartialEq)]
pub enum Direction {
    Forward,
    #[cfg(any(unix, windows))]
    Backward,
}

pub fn cycle<'a>(
    available: &'a [Value],
    scope: &[ScopedModel],
    current: &Value,
    direction: Direction,
) -> Option<(&'a Value, Option<&'static str>)> {
    let choices: Vec<_> = if scope.is_empty() {
        // Without a list of favourites, cycling does not lead into Claude Code.
        let claude = current["provider"] == crate::claude_code::PROVIDER;
        available.iter().filter(|m| claude || m["provider"] != crate::claude_code::PROVIDER).map(|model| (model, None)).collect()
    } else {
        let by_id: std::collections::HashMap<_, _> =
            available.iter().map(|m| (key(m), m)).collect();
        scope
            .iter()
            .filter_map(|s| Some((*by_id.get(&key(&s.model))?, s.level)))
            .collect()
    };
    if choices.len() <= 1 {
        return None;
    }
    let index = choices
        .iter()
        .position(|(model, _)| key(model) == key(current))
        .unwrap_or(0);
    let next = match direction {
        Direction::Forward => (index + 1) % choices.len(),
        #[cfg(any(unix, windows))]
        Direction::Backward => (index + choices.len() - 1) % choices.len(),
    };
    Some(choices[next])
}

fn level(s: &str) -> Option<&'static str> {
    thinking::LEVELS.into_iter().find(|l| *l == s)
}

fn partial<'a>(models: &'a [Value], pattern: &str) -> Option<&'a Value> {
    if let Some(model) = catalog::exact_reference(models, pattern) {
        return Some(model);
    }
    let term = pattern.to_lowercase();
    let rank = |m: &Value| {
        let id = m["id"].as_str().unwrap_or_default();
        let dated = id.rsplit_once('-').is_some_and(|(_, suffix)| {
            suffix.len() == 8 && suffix.bytes().all(|b| b.is_ascii_digit())
        });
        (!dated, id.to_lowercase())
    };
    models
        .iter()
        .filter(|m| {
            ["id", "name"].iter().any(|k| {
                m[*k]
                    .as_str()
                    .is_some_and(|s| s.to_lowercase().contains(&term))
            })
        })
        .rev()
        .max_by_key(|m| rank(m))
}

pub(crate) fn parse_pattern<'a>(
    models: &'a [Value],
    pattern: &str,
    strict: bool,
) -> Option<(&'a Value, Option<&'static str>, Option<String>)> {
    let mut text = pattern;
    let mut thinking = None;
    let mut invalid = None;
    loop {
        if let Some(model) = partial(models, text) {
            let warning = invalid.map(|(pattern, suffix)| format!("Invalid thinking level \"{suffix}\" in pattern \"{pattern}\". Using default instead."));
            return Some((
                model,
                if warning.is_some() { None } else { thinking },
                warning,
            ));
        }
        let (base, suffix) = text.rsplit_once(':')?;
        match level(suffix) {
            Some(l) => {
                thinking.get_or_insert(l);
            }
            None if strict => return None,
            None => {
                invalid.get_or_insert((text, suffix));
            }
        }
        text = base;
    }
}

pub struct CliModel {
    pub provider: String,
    pub id: String,
    pub level: Option<&'static str>,
    pub fallback_template: Option<String>,
}

impl CliModel {
    fn known(model: &Value, level: Option<&'static str>) -> Self {
        let (provider, id) = key(model);
        Self {
            provider: provider.into(),
            id: id.into(),
            level,
            fallback_template: None,
        }
    }
}

pub fn cli_model(
    models: &[Value],
    authenticated: &std::collections::HashSet<String>,
    explicit: Option<&str>,
    input: &str,
    thinking: Option<&str>,
) -> Result<CliModel, crate::Error> {
    let models = by_name(models, explicit.is_some_and(crate::claude_code::is) || crate::claude_code::named(input));
    let models: &[Value] = &models;
    if models.is_empty() {
        return Err(
            "No models available. Check your installation or add models to models.json.".into(),
        );
    }
    let known_provider = |candidate: &str| {
        let normalized = crate::timp::normalize_provider_name(candidate);
        models
            .iter()
            .map(|m| key(m).0)
            .find(|p| p.eq_ignore_ascii_case(normalized))
    };
    let (prefix, tail) = input.split_once('/').unwrap_or(("", input));
    let provider = match explicit {
        Some(p) => Some(known_provider(p).ok_or_else(|| {
            format!(
                "Unknown provider \"{p}\". Use --list-models to see available providers/models."
            )
        })?),
        None => known_provider(prefix),
    };
    let raw: Vec<_> = models
        .iter()
        .filter(|m| key(m).1.eq_ignore_ascii_case(input))
        .collect();
    let authorized: Vec<_> = raw
        .iter()
        .copied()
        .filter(|m| authenticated.contains(key(m).0))
        .collect();
    if let Some(p) = provider {
        let pattern = if p.eq_ignore_ascii_case(prefix) {
            tail
        } else {
            input
        };
        // Each provider contributes one contiguous group in registration order.
        let start = models.iter().position(|m| key(m).0 == p).unwrap();
        let end = start + models[start..].iter().take_while(|m| key(m).0 == p).count();
        if let Some((m, l, _)) = parse_pattern(&models[start..end], pattern, true) {
            if explicit.is_none() && !authenticated.contains(p) && authorized.len() == 1 {
                return Ok(CliModel::known(authorized[0], None));
            }
            return Ok(CliModel::known(m, l));
        }
        if explicit.is_none()
            && let Some(model) = raw.first()
        {
            return Ok(CliModel::known(model, None));
        }
        if explicit.is_none()
            && let Some((m, l, _)) = parse_pattern(models, input, true)
        {
            return Ok(CliModel::known(m, l));
        }
        let (id, level) = if thinking.is_none() {
            pattern
                .rsplit_once(':')
                .and_then(|(id, s)| Some((id, Some(level(s)?))))
                .unwrap_or((pattern, None))
        } else {
            (pattern, None)
        };
        let candidates = &models[start..end];
        let template = catalog::default_model(p)
            .and_then(|id| candidates.iter().find(|m| key(m).1 == id))
            .unwrap_or(&candidates[0]);
        return Ok(CliModel {
            provider: p.into(),
            id: id.into(),
            level,
            fallback_template: Some(key(template).1.to_owned()),
        });
    }
    if raw.len() > 1 {
        if authorized.len() == 1 {
            return Ok(CliModel::known(authorized[0], None));
        }
        let mut names: Vec<_> = raw
            .iter()
            .map(|m| format!("{}/{}", key(m).0, key(m).1))
            .collect();
        names.sort();
        let reason = if authorized.is_empty() {
            "No matching provider is authenticated."
        } else {
            "More than one matching provider is authenticated."
        };
        return Err(format!(
            "Model \"{input}\" is ambiguous across providers: {}. {reason} Use --provider or provider/model.",
            names.join(", ")
        )
        .into());
    }
    parse_pattern(models, input, true)
        .map(|(m, l, _)| CliModel::known(m, l))
        .ok_or_else(|| {
            format!("Model \"{input}\" not found. Use --list-models to see available models.")
                .into()
        })
}

pub fn resolve(models: &[Value], patterns: &[&str]) -> (Vec<ScopedModel>, Vec<String>) {
    let mut selected = Vec::new();
    let mut warnings = Vec::new();
    let mut seen = std::collections::HashSet::new();
    let others = by_name(models, false);
    for &pattern in patterns {
        let models = if crate::claude_code::named(pattern) { models } else { &others };
        let mut matches = Vec::new();
        if pattern.contains(['*', '?', '[']) {
            let (text, thinking) = pattern
                .rsplit_once(':')
                .and_then(|(base, suffix)| Some((base, Some(level(suffix)?))))
                .unwrap_or((pattern, None));
            if let Some(model) = catalog::exact_reference(models, text) {
                matches.push((model, thinking));
            } else if let Ok(glob) = glob::Pattern::new(text) {
                let options = glob::MatchOptions {
                    case_sensitive: false,
                    require_literal_separator: true,
                    require_literal_leading_dot: true,
                };
                for model in models {
                    if glob.matches_with(model["id"].as_str().unwrap_or(""), options)
                        || glob.matches_with(
                            &format!("{}/{}", model["provider"], model["id"]),
                            options,
                        )
                    {
                        matches.push((model, thinking));
                    }
                }
            }
        } else if let Some((model, thinking, warning)) = parse_pattern(models, pattern, false) {
            warnings.extend(warning);
            matches.push((model, thinking));
        }
        if matches.is_empty() {
            warnings.push(format!("No models match pattern \"{pattern}\""));
        }
        for (model, level) in matches {
            if seen.insert(key(model)) {
                selected.push(ScopedModel {
                    model: model.clone(),
                    level,
                });
            }
        }
    }
    (selected, warnings)
}

#[cfg(test)]
mod tests {
    use super::*;
    use json::object;

    #[test]
    fn private_default_does_not_fall_through_to_public_scope() {
        let public = ScopedModel { model: object! {provider:"free-pi", id:"public"}, level: None };
        let private = ScopedModel { model: object! {provider:"free-pi-private", id:"sealed"}, level: None };
        let scope = [public, private];
        let provider = Some("free-pi-private");
        assert!(startup(&scope[..1], provider, Some("sealed"), Some(true), false, false).is_none());
        assert!(startup(&scope, provider, Some("missing"), Some(true), false, false).is_none());
        assert!(startup(&scope, provider, Some("missing"), Some(true), true, false).is_none());
        assert_eq!(startup(&scope, provider, Some("sealed"), Some(true), false, false).unwrap().model["id"], "sealed");
        assert_eq!(startup(&scope, Some("free-pi"), Some("missing"), Some(true), false, false).unwrap().model["id"], "public");
    }

    #[test]
    fn favourites_do_not_replace_a_saved_default_that_can_be_used() {
        let scope = [ScopedModel { model: object! {provider:"a", id:"favourite"}, level: None }];
        let start = |explicit, offered| startup(&scope, Some("b"), Some("saved"), None, explicit, offered);
        assert!(start(false, true).is_none());
        // `--models` limits the run, and a default that is gone gives way to the first favourite.
        assert!(start(true, true).is_some());
        assert!(start(false, false).is_some());
    }

    // Cases from Pi 1.0.0's model-resolver.test.ts, plus ordering and deduplication.
    #[test]
    fn scope_resolves_patterns_levels_and_literal_model_suffixes() {
        let models: Vec<_> = [
            "sonnet-4",
            "sonnet-4-20250929",
            "qwen/coder:exacto",
            "bracket[1m]",
            "bracket1",
        ]
        .into_iter()
        .map(|id| object! {id:id,name:id,provider:"example"})
        .collect();
        for level in thinking::LEVELS {
            let (scope, warnings) = resolve(&models, &[&format!("sonnet:{level}")]);
            assert!(warnings.is_empty());
            assert_eq!(scope[0].model["id"], "sonnet-4");
            assert_eq!(scope[0].level, Some(level));
        }
        let (scope, warnings) = resolve(
            &models,
            &[
                "example/qwen/coder:exacto:low",
                "bracket[1m]:high",
                "EXAMPLE/SONNET-?:off",
                "sonnet:bad",
                "missing",
            ],
        );
        assert_eq!(
            scope
                .iter()
                .map(|m| (m.model["id"].as_str().unwrap(), m.level))
                .collect::<Vec<_>>(),
            [
                ("qwen/coder:exacto", Some("low")),
                ("bracket[1m]", Some("high")),
                ("sonnet-4", Some("off"))
            ]
        );
        assert_eq!(warnings.len(), 2);
        assert!(warnings[0].contains("Invalid thinking level"));
        assert!(warnings[1].contains("No models match"));
        let (scope, warnings) = resolve(&models, &["qwen/coder:exacto:wrong:high"]);
        assert_eq!(scope[0].level, None);
        assert_eq!(warnings.len(), 1);
    }
}
