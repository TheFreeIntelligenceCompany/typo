//! Exact resource overrides accepted by Pi's package and top-level settings.
use super::Item;
use crate::Error;
use json::{JsonValue as Value, object};
use std::path::Path;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum State {
    Inherit,
    Load,
    Unload,
}
impl State {
    pub fn next(self, inherited: bool) -> Self {
        match (self, inherited) {
            (Self::Inherit, true) | (Self::Load, false) => Self::Unload,
            (Self::Inherit, false) | (Self::Unload, true) => Self::Load,
            _ => Self::Inherit,
        }
    }
}
pub(super) fn relative(base: &Path, path: &Path) -> String {
    crate::packages::relative(base, path)
        .to_string_lossy()
        .into_owned()
}
fn source(v: &Value) -> Option<&str> {
    v.as_str().or_else(|| v["source"].as_str())
}
/// What a local package's source names: the file itself, or the folder.
fn root(item: &Item) -> &Path {
    if item.file_package { &item.path } else { &item.base }
}
fn pkg_index(settings: &Value, item: &Item, base: &Path) -> Option<usize> {
    settings["packages"].members().position(|p| {
        source(p).is_some_and(|s| {
            s == item.source
                || item.local_package
                    && crate::path_input::normalize(s)
                        .and_then(|v| crate::path_input::resolve(base, &v))
                        .is_ok_and(|p| {
                            p == root(item)
                                || p.canonicalize()
                                    .ok()
                                    .zip(root(item).canonicalize().ok())
                                    .is_some_and(|(p, q)| p == q)
                        })
        })
    })
}
fn target(entry: &str) -> &str {
    entry.strip_prefix(['!', '+', '-']).unwrap_or(entry)
}
fn patterns(item: &Item, base: &Path) -> Vec<String> {
    let pattern = item.pattern();
    if item.package {
        vec![pattern]
    } else {
        vec![
            pattern,
            item.path.to_string_lossy().into_owned(),
            relative(base, &item.path),
        ]
    }
}
pub(super) fn state(settings: &Value, item: &Item, base: &Path) -> State {
    let field = if item.package {
        let Some(index) = pkg_index(settings, item, base) else {
            return State::Inherit;
        };
        let package = &settings["packages"][index];
        let v = &package[item.kind];
        if v.is_array() && v.is_empty() && package["autoload"] != false {
            return State::Unload;
        }
        v
    } else {
        &settings[item.kind]
    };
    let paths = patterns(item, base);
    field
        .members()
        .filter_map(Value::as_str)
        .filter(|s| paths.iter().any(|p| p == target(s)))
        .map(|s| {
            if s.starts_with(['!', '-']) {
                State::Unload
            } else {
                State::Load
            }
        })
        .next_back()
        .unwrap_or(State::Inherit)
}
pub(super) fn update(
    settings: &mut Value,
    item: &Item,
    base: &Path,
    project: bool,
    state: State,
    inherited: bool,
) -> Result<(), Error> {
    let paths = patterns(item, base);
    let path = if project && inherited && !item.package {
        item.path.to_string_lossy().into_owned()
    } else {
        item.pattern()
    };
    let mut index = None;
    let object = if item.package {
        if !settings["packages"].is_array() {
            settings["packages"] = Value::new_array()
        }
        let i = if let Some(i) = pkg_index(settings, item, base) {
            i
        } else if project && state != State::Inherit {
            let origin = if item.local_package {
                relative(base, root(item))
            } else {
                item.source.clone()
            };
            settings["packages"].push(object! {source:origin.as_str(),autoload:false})?;
            settings["packages"].len() - 1
        } else {
            return Ok(());
        };
        index = Some(i);
        let p = &mut settings["packages"][i];
        if let Some(s) = p.as_str() {
            *p = object! {source:s}
        }
        p
    } else {
        &mut *settings
    };
    let mut entries: Vec<Value> = object[item.kind]
        .members()
        .filter(|v| {
            let Some(s) = v.as_str() else { return true };
            if !paths.iter().any(|p| p == target(s)) {
                return true;
            }
            if !project || item.package {
                return false;
            }
            !(s.starts_with(['!', '+', '-']) || state == State::Inherit && inherited && s == path)
        })
        .cloned()
        .collect();
    if state != State::Inherit {
        if project
            && !item.package
            && inherited
            && item.source != "builtin"
            && !entries.iter().any(|v| v.as_str() == Some(&path))
        {
            entries.push(path.as_str().into());
        }
        let sign = if state == State::Load { '+' } else { '-' };
        entries.push(format!("{sign}{path}").into());
    }
    if entries.is_empty() && item.package {
        object.remove(item.kind);
    } else {
        object[item.kind] = Value::Array(entries)
    }
    if let Some(i) = index
        && !super::KINDS.iter().any(|k| object.has_key(k))
    {
        if object["autoload"] == false {
            settings["packages"].array_remove(i);
        } else {
            *object = object["source"].clone();
        }
    }
    Ok(())
}
