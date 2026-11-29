use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// A discovered `.env` or `.env.<profile>` file in a workspace folder.
#[non_exhaustive]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EnvProfile {
    pub name: String,
    pub path: PathBuf,
    pub vars: BTreeMap<String, String>,
}

impl EnvProfile {
    pub fn new(name: impl Into<String>, path: PathBuf, vars: BTreeMap<String, String>) -> Self {
        Self {
            name: name.into(),
            path,
            vars,
        }
    }
}

/// Parse `KEY=VALUE` pairs from a dotenv file.
pub fn parse_dotenv_str(content: &str) -> BTreeMap<String, String> {
    let mut vars = BTreeMap::new();
    for raw_line in content.lines() {
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let line = line.strip_prefix("export ").unwrap_or(line).trim();
        let Some((raw_key, raw_value)) = line.split_once('=') else {
            continue;
        };
        let key = raw_key.trim();
        if key.is_empty() {
            continue;
        }
        let mut value = raw_value.trim().to_string();
        if value.len() >= 2
            && ((value.starts_with('"') && value.ends_with('"'))
                || (value.starts_with('\'') && value.ends_with('\'')))
        {
            value = value[1..value.len() - 1].to_string();
        }
        vars.insert(key.to_string(), value);
    }
    vars
}

/// Load `KEY=VALUE` pairs from a single dotenv file path.
pub fn load_dotenv_path(path: &Path) -> BTreeMap<String, String> {
    let Ok(content) = std::fs::read_to_string(path) else {
        return BTreeMap::new();
    };
    parse_dotenv_str(&content)
}

/// Discover `.env` and `.env.<name>` profiles in `folder`, sorted with `.env` first.
pub fn discover_env_profiles(folder: &Path) -> Vec<EnvProfile> {
    let Ok(entries) = std::fs::read_dir(folder) else {
        return Vec::new();
    };

    let mut profiles = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_file() {
            continue;
        }
        let Some(file_name) = path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        if file_name == ".env" {
            profiles.push(EnvProfile::new(
                "default",
                path.clone(),
                load_dotenv_path(&path),
            ));
        } else if let Some(suffix) = file_name.strip_prefix(".env.")
            && !suffix.is_empty()
            && !matches!(suffix, "example" | "sample" | "template")
            && !suffix.ends_with(".example")
            && !suffix.ends_with(".sample")
        {
            profiles.push(EnvProfile::new(
                suffix,
                path.clone(),
                load_dotenv_path(&path),
            ));
        }
    }

    profiles.sort_by(|a, b| {
        let a_def = a.name == "default";
        let b_def = b.name == "default";
        b_def.cmp(&a_def).then_with(|| a.name.cmp(&b.name))
    });
    profiles
}

/// Replace `{{VAR}}` placeholders using `vars`, returning `(resolved_string, unresolved_keys)`.
/// Unknown keys remain literal `{{VAR}}` and are collected (deduplicated, in encounter order).
pub fn interpolate_with_diagnostics(
    input: &str,
    vars: &BTreeMap<String, String>,
) -> (String, Vec<String>) {
    if !input.contains("{{") {
        return (input.to_string(), Vec::new());
    }

    let mut out = String::with_capacity(input.len());
    let mut unresolved = Vec::new();
    let mut rest = input;

    while let Some(start) = rest.find("{{") {
        out.push_str(&rest[..start]);
        let after_open = &rest[start + 2..];
        if let Some(end) = after_open.find("}}") {
            let key = after_open[..end].trim();
            if !key.is_empty()
                && let Some(val) = vars.get(key)
            {
                out.push_str(val);
            } else {
                out.push_str("{{");
                out.push_str(&after_open[..end]);
                out.push_str("}}");
                if !key.is_empty() && !unresolved.iter().any(|u| u == key) {
                    unresolved.push(key.to_string());
                }
            }
            rest = &after_open[end + 2..];
        } else {
            out.push_str(&rest[start..]);
            return (out, unresolved);
        }
    }

    out.push_str(rest);
    (out, unresolved)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn discover_env_profiles_and_report_unresolved_vars() {
        let dir = tempfile::tempdir().expect("temp dir");
        std::fs::write(
            dir.path().join(".env"),
            "# comment\nBASE_URL=https://api.example.com\nexport API_TOKEN=\"secret-99\"\n",
        )
        .unwrap();
        std::fs::write(
            dir.path().join(".env.staging"),
            "BASE_URL=https://staging.example.com\n",
        )
        .unwrap();
        std::fs::write(dir.path().join(".env.example"), "BASE_URL=example\n").unwrap();

        let profiles = discover_env_profiles(dir.path());
        assert_eq!(profiles.len(), 2);
        assert_eq!(profiles[0].name, "default");
        assert_eq!(profiles[1].name, "staging");

        let (resolved, missing) = interpolate_with_diagnostics(
            "{{BASE_URL}}/users?token={{ API_TOKEN }}&m={{MISSING}}&m2={{MISSING}}",
            &profiles[0].vars,
        );
        assert_eq!(
            resolved,
            "https://api.example.com/users?token=secret-99&m={{MISSING}}&m2={{MISSING}}"
        );
        assert_eq!(missing, vec!["MISSING".to_string()]);
    }
}
