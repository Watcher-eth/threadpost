//! An owner fixes the vocabulary. The only variable output per check is one bit.
use serde_json::{Value, json};

pub fn names(policy: &str) -> Option<Vec<&str>> {
    let labels = policy.strip_prefix("checks-v1:")?;
    if labels.len() > 16 * 33 {
        return None;
    }
    let mut names = Vec::new();
    for label in labels.split(',') {
        if names.len() == 16
            || !(1..=32).contains(&label.len())
            || !label
                .bytes()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'-')
            || names.contains(&label)
        {
            return None;
        }
        names.push(label);
    }
    Some(names)
}

pub fn render(names: &[&str], results: &[bool], revision: i64) -> String {
    let mut checks = json!({});
    for (&name, &result) in names.iter().zip(results) {
        checks[name] = json!(result);
    }
    json!({"schema":"checks.v1","revision":revision,"checks":checks}).to_string()
}

pub(crate) fn valid(names: &[&str], body: &str, revision: i64, status: &str) -> bool {
    if body.len() > 8192 {
        return false;
    }
    let Ok(data) = serde_json::from_str::<Value>(body) else {
        return false;
    };
    let Some(results) = names
        .iter()
        .map(|&n| data["checks"][n].as_bool())
        .collect::<Option<Vec<_>>>()
    else {
        return false;
    };
    // Byte equality also rejects duplicate keys, alternate encodings and extra fields.
    (status == "pass") == results.iter().all(|&ok| ok) && render(names, &results, revision) == body
}
