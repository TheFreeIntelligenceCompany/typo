//! Parse package source identities and map scopes to Pi's installation layout.
use crate::{Error, path_input};
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};

#[derive(Clone, Debug)]
pub(super) enum Source {
    Local(PathBuf),
    Npm {
        spec: String,
        name: String,
        version: Option<String>,
    },
    Git {
        repo: String,
        host: String,
        path: String,
        reference: Option<String>,
    },
}
fn valid_segment(s: &str) -> bool {
    !s.is_empty()
        && !matches!(s, "." | "..")
        && !s.starts_with('-')
        && !s.contains(['/', '\\', ':', '\0'])
        && !s.chars().any(char::is_control)
}
impl Source {
    pub(super) fn parse(source: &str) -> Result<Self, Error> {
        let source = source.trim();
        if source.is_empty() {
            return Err("Missing package source".into());
        }
        if let Some(spec) = source.strip_prefix("npm:") {
            let spec = spec.trim();
            let at = spec
                .char_indices()
                .skip(1)
                .find(|(_, c)| *c == '@')
                .map(|(i, _)| i);
            let (name, version) = at.map_or((spec, None), |i| {
                (&spec[..i], Some(spec[i + 1..].to_owned()))
            });
            let names: Vec<_> = name.split('/').collect();
            if names.len() != if name.starts_with('@') { 2 } else { 1 }
                || names.iter().any(|s| {
                    !valid_segment(s)
                        || s.chars()
                            .any(|c| !c.is_ascii_alphanumeric() && !".@_~-".contains(c))
                })
                || version.as_ref().is_some_and(String::is_empty)
            {
                return Err(format!("Invalid npm package source: {source}").into());
            }
            return Ok(Self::Npm {
                spec: spec.into(),
                name: name.into(),
                version,
            });
        }
        let raw = source
            .strip_prefix("git:")
            .filter(|_| !source.starts_with("git://"))
            .map(str::trim);
        if raw.is_none()
            && !["https://", "http://", "ssh://", "git://"]
                .iter()
                .any(|p| source.starts_with(p))
        {
            return Ok(Self::Local(path_input::normalize(source)?));
        }
        let url = raw.unwrap_or(source);
        let (base, fragment) = url
            .split_once('#')
            .map_or((url, None), |(base, r)| (base, Some(r)));
        let first_path = if let Some((scheme, rest)) = base.split_once("://") {
            scheme.len() + 3 + rest.find('/').ok_or("Missing Git repository path")? + 1
        } else if base.starts_with("git@") {
            base.find(':').ok_or("Invalid Git SSH source")? + 1
        } else {
            base.find('/').ok_or("Missing Git repository path")? + 1
        };
        let at = base[first_path..].find('@').map(|i| first_path + i);
        let reference = fragment
            .or_else(|| at.map(|i| &base[i + 1..]))
            .map(str::to_owned);
        if reference
            .as_ref()
            .is_some_and(|r| r.starts_with('-') || r.is_empty() || r.chars().any(char::is_control))
        {
            return Err("Invalid Git ref".into());
        }
        let base = &base[..at.unwrap_or(base.len())];
        let repo = if base.starts_with("git@") || base.contains("://") {
            base.to_owned()
        } else {
            format!("https://{base}")
        };
        let (host, path) = if let Some(s) = base.strip_prefix("git@") {
            let (host, path) = s.split_once(':').ok_or("Invalid Git SSH source")?;
            (host.into(), path)
        } else {
            let uri = url::Url::parse(&repo)?;
            if !matches!(uri.scheme(), "http" | "https" | "git" | "ssh") {
                return Err("Unsupported Git URL scheme".into());
            }
            (
                uri.host_str().ok_or("Missing Git hostname")?.to_owned(),
                &base[first_path..],
            )
        };
        let path = path.strip_suffix(".git").unwrap_or(path);
        let safe = |s: &str| {
            valid_segment(s)
                && percent_encoding::percent_decode_str(s)
                    .decode_utf8()
                    .is_ok_and(|x| valid_segment(&x))
        };
        if !safe(&host) || !path.contains('/') || !path.split('/').all(safe) {
            return Err("Invalid Git installation path".into());
        }
        Ok(Self::Git {
            repo,
            host,
            path: path.into(),
            reference,
        })
    }
    pub(super) fn identity(&self, base: &Path) -> Result<String, Error> {
        Ok(match self {
            Self::Local(p) => format!("local:{}", path_input::resolve(base, p)?.display()),
            Self::Npm { name, .. } => format!("npm:{name}"),
            Self::Git { host, path, .. } => format!("git:{host}/{path}"),
        })
    }
    pub(super) fn path(&self, agent: &Path, cwd: &Path, scope: &str) -> Result<PathBuf, Error> {
        let base = scope_dir(agent, cwd, scope)?;
        match self {
            Self::Local(p) => path_input::resolve(&base, p),
            Self::Npm { name, .. } => Ok(self
                .npm_root(agent, cwd, scope)?
                .join("node_modules")
                .join(name)),
            Self::Git {
                host,
                path,
                reference,
                ..
            } => Ok(if scope == "temporary" {
                temporary(agent, &format!("git-{host}"), path, reference.as_deref())
            } else {
                base.join("git").join(host).join(path)
            }),
        }
    }
    pub(super) fn npm_root(&self, agent: &Path, cwd: &Path, scope: &str) -> Result<PathBuf, Error> {
        Ok(if scope == "temporary" {
            temporary(agent, "npm", "", None)
        } else {
            scope_dir(agent, cwd, scope)?.join("npm")
        })
    }
}
pub(super) fn scope_dir(agent: &Path, cwd: &Path, scope: &str) -> Result<PathBuf, Error> {
    match scope {
        "user" => Ok(agent.into()),
        "project" => Ok(cwd.join(".pi")),
        "temporary" => Ok(cwd.into()),
        _ => Err("Unknown package scope".into()),
    }
}
fn temporary(agent: &Path, prefix: &str, suffix: &str, reference: Option<&str>) -> PathBuf {
    let key = format!(
        "{prefix}-{suffix}{}",
        reference.map(|r| format!("@{r}")).unwrap_or_default()
    );
    let hashed = format!("{:x}", Sha256::digest(key.as_bytes()));
    agent
        .join("tmp/extensions")
        .join(prefix)
        .join(&hashed[..8])
        .join(suffix)
}
pub(crate) fn relative(base: &Path, path: &Path) -> PathBuf {
    let mut result = PathBuf::new();
    let base: Vec<_> = base.components().collect();
    let path: Vec<_> = path.components().collect();
    let shared = base.iter().zip(&path).take_while(|(a, b)| a == b).count();
    if shared == 0 {
        return path.iter().collect();
    }
    for _ in &base[shared..] {
        result.push("..");
    }
    for c in &path[shared..] {
        result.push(c);
    }
    if result.as_os_str().is_empty() {
        result.push(".");
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn temporary_paths_separate_pins_and_settings_identity_ignores_git_transport() {
        let agent = Path::new("/agent");
        let cwd = Path::new("/project");
        let pinned = Source::parse("git:git@github.com:foo/bar.git@v1").unwrap();
        let https = Source::parse("https://github.com/foo/bar").unwrap();
        assert_eq!(pinned.identity(cwd).unwrap(), https.identity(cwd).unwrap());
        assert_eq!(
            pinned.path(agent, cwd, "temporary").unwrap(),
            agent.join("tmp/extensions/git-github.com/083e3137/foo/bar")
        );
        let npm = Source::parse("npm:@team/test@^2.0.0").unwrap();
        assert_eq!(
            npm.path(agent, cwd, "temporary").unwrap(),
            agent.join("tmp/extensions/npm/f35b2129/node_modules/@team/test")
        );
        for bad in [
            "git:git@example.org:../elsewhere",
            "git:https://example.org/team/%2e%2e/elsewhere",
            "npm:@team/..",
        ] {
            assert!(Source::parse(bad).is_err(), "{bad}");
        }
    }
}

#[cfg(test)]
pub(crate) fn upstream_parse(source: &str) -> Result<json::JsonValue, Error> {
    use json::object;
    Ok(match Source::parse(source)? {
        Source::Local(path) => object! {
            type: "local",
            path: path.to_string_lossy().as_ref()
        },
        Source::Npm {
            spec,
            name,
            version,
        } => {
            let pinned = version
                .as_deref()
                .is_some_and(|v| node_semver::Version::parse(v.trim()).is_ok());
            let mut value = object! {
                type: "npm", spec: spec, name: name, pinned: pinned
            };
            if let Some(version) = version {
                if let Ok(range) = node_semver::Range::parse(&version) {
                    value["range"] = range.to_string().into();
                }
                value["version"] = version.into();
            }
            value
        }
        Source::Git {
            repo,
            host,
            path,
            reference,
        } => {
            let mut value = object! {
                type: "git", repo: repo, host: host, path: path,
                pinned: reference.is_some()
            };
            if let Some(reference) = reference {
                value["ref"] = reference.into();
            }
            value
        }
    })
}

#[cfg(test)]
pub(crate) fn upstream_identity(
    agent: &Path,
    cwd: &Path,
    scope: &str,
    source: &str,
) -> Result<String, Error> {
    let source = Source::parse(source)?;
    source.identity(&scope_dir(agent, cwd, scope)?)
}

#[cfg(test)]
pub(crate) fn upstream_git_path(
    agent: &Path,
    cwd: &Path,
    scope: &str,
    host: &str,
    path: &str,
    reference: Option<&str>,
) -> Result<PathBuf, Error> {
    let safe = |value: &str| {
        valid_segment(value)
            && percent_encoding::percent_decode_str(value)
                .decode_utf8()
                .is_ok_and(|decoded| valid_segment(&decoded))
    };
    if !safe(host) || !path.contains('/') || !path.split('/').all(safe) {
        return Err("Refusing to use path outside package install root".into());
    }
    let base = scope_dir(agent, cwd, scope)?;
    let source = Source::Git {
        repo: String::new(),
        host: host.into(),
        path: path.into(),
        reference: reference.map(str::to_owned),
    };
    let target = source.path(agent, cwd, scope)?;
    let root = if scope == "temporary" {
        agent.join("tmp/extensions")
    } else {
        base
    };
    let resolved_root = crate::path_input::resolve(agent, &root)?;
    let resolved_target = crate::path_input::resolve(agent, &target)?;
    if resolved_target != resolved_root && !resolved_target.starts_with(&resolved_root) {
        return Err(format!(
            "Refusing to use path outside package install root: {}",
            target.display()
        )
        .into());
    }
    Ok(target)
}

#[cfg(test)]
pub(crate) fn upstream_npm_path(
    agent: &Path,
    cwd: &Path,
    scope: &str,
    name: &str,
    temporary: bool,
) -> Result<PathBuf, Error> {
    let source = Source::Npm {
        spec: name.into(),
        name: name.into(),
        version: None,
    };
    if temporary {
        let root = source.npm_root(agent, cwd, "temporary")?;
        let temp = agent.join("tmp/extensions");
        std::fs::create_dir_all(&temp)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&temp, std::fs::Permissions::from_mode(0o700))?;
        }
        Ok(root.join("node_modules").join(name))
    } else {
        Ok(source
            .npm_root(agent, cwd, scope)?
            .join("node_modules")
            .join(name))
    }
}

#[cfg(test)]
pub(crate) fn upstream_npm_root(
    agent: &Path,
    cwd: &Path,
    scope: &str,
    temporary: bool,
) -> Result<PathBuf, Error> {
    let source = Source::Npm {
        spec: String::new(),
        name: String::new(),
        version: None,
    };
    if temporary {
        let root = source.npm_root(agent, cwd, "temporary")?;
        let temp = agent.join("tmp/extensions");
        std::fs::create_dir_all(&temp)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&temp, std::fs::Permissions::from_mode(0o700))?;
        }
        Ok(root)
    } else {
        source.npm_root(agent, cwd, scope)
    }
}
