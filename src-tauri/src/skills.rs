use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SkillParam {
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub required: bool,
    #[serde(default)]
    pub default: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SkillKind {
    Prompt,
    Script,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Skill {
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub params: Vec<SkillParam>,
    #[serde(default = "default_kind")]
    pub kind: SkillKind,
    #[serde(default)]
    pub body: String,
    #[serde(default)]
    pub command: String,
    #[serde(default)]
    pub args: Vec<String>,
    #[serde(default)]
    pub calls: Vec<String>,
    #[serde(default)]
    pub category: String,
    #[serde(skip)]
    pub path: PathBuf,
}

fn default_kind() -> SkillKind {
    SkillKind::Prompt
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SkillSummary {
    pub name: String,
    pub description: String,
    pub kind: SkillKind,
    pub category: String,
    pub params: Vec<SkillParam>,
    pub calls: Vec<String>,
    /// The command a script skill would run, shown before execution.
    pub command: String,
}

impl From<&Skill> for SkillSummary {
    fn from(s: &Skill) -> Self {
        Self {
            name: s.name.clone(),
            description: s.description.clone(),
            kind: s.kind,
            category: s.category.clone(),
            params: s.params.clone(),
            calls: s.calls.clone(),
            command: if s.command.is_empty() {
                String::new()
            } else {
                format!("{} {}", s.command, s.args.join(" "))
            },
        }
    }
}

pub struct SkillStore {
    dir: PathBuf,
    skills: parking_lot::RwLock<BTreeMap<String, Skill>>,
}

impl SkillStore {
    pub fn load(dir: &Path) -> anyhow::Result<Self> {
        std::fs::create_dir_all(dir)?;
        let store = Self {
            dir: dir.to_path_buf(),
            skills: parking_lot::RwLock::new(BTreeMap::new()),
        };
        store.reload()?;
        Ok(store)
    }

    pub fn reload(&self) -> anyhow::Result<()> {
        let mut map = BTreeMap::new();
        for entry in std::fs::read_dir(&self.dir)? {
            let entry = entry?;
            let path = entry.path();
            if path.extension().and_then(|e| e.to_str()) != Some("toml") {
                continue;
            }
            match parse_skill_file(&path) {
                Ok(skill) => {
                    map.insert(skill.name.clone(), skill);
                }
                Err(e) => eprintln!("skipping skill {}: {e}", path.display()),
            }
        }
        *self.skills.write() = map;
        Ok(())
    }

    pub fn list(&self) -> Vec<SkillSummary> {
        self.skills.read().values().map(SkillSummary::from).collect()
    }

    pub fn get(&self, name: &str) -> Option<Skill> {
        self.skills.read().get(name).cloned()
    }

    pub fn save(&self, skill: &Skill) -> anyhow::Result<()> {
        std::fs::create_dir_all(&self.dir)?;
        let body = toml::to_string_pretty(&SkillFile::from(skill))?;
        let path = self.dir.join(format!("{}.toml", sanitize(&skill.name)));
        std::fs::write(&path, body)?;
        self.reload()?;
        Ok(())
    }

    pub fn delete(&self, name: &str) -> anyhow::Result<()> {
        let path = self
            .skills
            .read()
            .get(name)
            .map(|s| s.path.clone())
            .ok_or_else(|| anyhow::anyhow!("skill '{name}' not found"))?;
        std::fs::remove_file(path)?;
        self.reload()?;
        Ok(())
    }

    pub fn import_file(&self, path: &Path) -> anyhow::Result<String> {
        let skill = parse_skill_file(path)?;
        self.save(&skill)?;
        Ok(skill.name)
    }

    /// Render a prompt skill body with `{{param}}` substitution.
    pub fn render(&self, name: &str, params: &BTreeMap<String, String>) -> anyhow::Result<String> {
        let skill = self
            .get(name)
            .ok_or_else(|| anyhow::anyhow!("skill '{name}' not found"))?;
        render_template(&skill.body, &skill.params, params)
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct SkillFile {
    name: String,
    #[serde(default)]
    description: String,
    #[serde(default)]
    params: Vec<SkillParam>,
    #[serde(default = "default_kind")]
    kind: SkillKind,
    #[serde(default)]
    body: String,
    #[serde(default)]
    command: String,
    #[serde(default)]
    args: Vec<String>,
    #[serde(default)]
    calls: Vec<String>,
    #[serde(default)]
    category: String,
}

impl From<&Skill> for SkillFile {
    fn from(s: &Skill) -> Self {
        Self {
            name: s.name.clone(),
            description: s.description.clone(),
            params: s.params.clone(),
            kind: s.kind,
            body: s.body.clone(),
            command: s.command.clone(),
            args: s.args.clone(),
            calls: s.calls.clone(),
            category: s.category.clone(),
        }
    }
}

fn parse_skill_file(path: &Path) -> anyhow::Result<Skill> {
    let raw = std::fs::read_to_string(path)?;
    let file: SkillFile = toml::from_str(&raw)?;
    if file.name.trim().is_empty() {
        anyhow::bail!("skill is missing a name");
    }
    Ok(Skill {
        name: file.name,
        description: file.description,
        params: file.params,
        kind: file.kind,
        body: file.body,
        command: file.command,
        args: file.args,
        calls: file.calls,
        category: file.category,
        path: path.to_path_buf(),
    })
}

pub fn render_template(
    body: &str,
    declared: &[SkillParam],
    provided: &BTreeMap<String, String>,
) -> anyhow::Result<String> {
    let mut out = body.to_string();
    for p in declared {
        let value = provided
            .get(&p.name)
            .cloned()
            .or_else(|| p.default.clone());
        let value = match value {
            Some(v) => v,
            None if p.required => anyhow::bail!("missing required parameter '{}'", p.name),
            None => String::new(),
        };
        out = out.replace(&format!("{{{{{}}}}}", p.name), &value);
        out = out.replace(&format!("{{{{{}}}}}", p.name), &value);
    }
    Ok(out)
}

fn sanitize(name: &str) -> String {
    name.chars()
        .map(|c| if c.is_alphanumeric() || c == '-' || c == '_' { c } else { '-' })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn renders_params_with_defaults() {
        let declared = vec![
            SkillParam { name: "url".into(), description: String::new(), required: true, default: None },
            SkillParam { name: "style".into(), description: String::new(), required: false, default: Some("brief".into()) },
        ];
        let mut provided = BTreeMap::new();
        provided.insert("url".to_string(), "https://x.test".to_string());
        let out = render_template("Summarize {{url}} in a {{style}} way.", &declared, &provided).unwrap();
        assert_eq!(out, "Summarize https://x.test in a brief way.");
    }

    #[test]
    fn missing_required_param_errors() {
        let declared = vec![SkillParam { name: "url".into(), description: String::new(), required: true, default: None }];
        let err = render_template("x {{url}}", &declared, &BTreeMap::new()).unwrap_err();
        assert!(err.to_string().contains("url"));
    }
}
