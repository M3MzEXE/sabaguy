//! The always-on user profile: durable personal facts injected into every
//! system prompt and editable by the user or the agent.

use serde_json::{json, Value};

use crate::store::MemoryStore;

pub const KV_KEY: &str = "profile";

pub fn load(store: &MemoryStore) -> Value {
    store
        .kv_get(KV_KEY)
        .ok()
        .flatten()
        .and_then(|raw| serde_json::from_str(&raw).ok())
        .unwrap_or_else(|| json!({}))
}

pub fn save(store: &MemoryStore, profile: &Value) -> anyhow::Result<()> {
    store.kv_set(KV_KEY, &serde_json::to_string(profile)?)?;
    Ok(())
}

/// Shallow-merge `patch` into the stored profile. Array values replace,
/// string values replace, `null` removes a key.
pub fn merge(store: &MemoryStore, patch: &Value) -> anyhow::Result<Value> {
    let mut profile = load(store);
    let obj = profile.as_object_mut().ok_or_else(|| anyhow::anyhow!("profile is not an object"))?;
    if let Some(patch_obj) = patch.as_object() {
        for (key, value) in patch_obj {
            if value.is_null() {
                obj.remove(key);
            } else {
                obj.insert(key.clone(), value.clone());
            }
        }
    }
    let profile = Value::Object(obj.clone());
    save(store, &profile)?;
    Ok(profile)
}

/// Render the profile as short prompt lines.
pub fn summary(profile: &Value) -> String {
    let mut lines = Vec::new();
    let Some(obj) = profile.as_object() else {
        return String::new();
    };
    for (key, value) in obj {
        match value {
            Value::String(s) if !s.trim().is_empty() => {
                lines.push(format!("- {key}: {}", s.trim()));
            }
            Value::Array(items) => {
                let items: Vec<String> = items
                    .iter()
                    .filter_map(|v| v.as_str())
                    .filter(|s| !s.trim().is_empty())
                    .map(|s| s.trim().to_string())
                    .collect();
                if !items.is_empty() {
                    lines.push(format!("- {key}: {}", items.join("; ")));
                }
            }
            Value::Number(n) => lines.push(format!("- {key}: {n}")),
            _ => {}
        }
    }
    lines.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn merge_and_summarize() {
        let store = MemoryStore::open_in_memory().unwrap();
        merge(&store, &json!({ "name": "Ada", "reminders": ["call mom"] })).unwrap();
        merge(&store, &json!({ "birthdate": "1815-12-10", "name": null })).unwrap();
        let profile = load(&store);
        assert!(profile.get("name").is_none());
        assert_eq!(profile["birthdate"], "1815-12-10");
        let text = summary(&profile);
        assert!(text.contains("birthdate"));
        assert!(text.contains("call mom"));
        assert!(!text.contains("name"));
    }
}
