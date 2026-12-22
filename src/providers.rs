//! Projections for already authorized provider sources. No folder scanning.
//! Route before supplying input. A matching string does not authorize an agent.
use serde_json::Value;
#[derive(Debug, PartialEq)]
pub enum Signal<'a> {
    Created { name: &'a str, body: &'a str },
    Edited,
    NeedsInput,
    Settled,
}

// Scope paths to one approved root. Never open a path taken from a tool.
pub fn claude_creation<'a>(
    session: &str,
    root: &std::path::Path,
    event: &'a Value,
) -> Option<Signal<'a>> {
    if session.is_empty()
        || event["session_id"] != session
        || !event["agent_id"].is_null()
        || event["hook_event_name"] != "PostToolUse"
        || event["tool_name"] != "Write"
        || event["tool_response"]["type"] != "create"
    {
        return None;
    }
    let path = event["tool_input"]["file_path"].as_str()?;
    if event["tool_response"]["filePath"] != path || !root.is_absolute() {
        return None;
    }
    let name = std::path::Path::new(path)
        .strip_prefix(root)
        .ok()?
        .to_str()?;
    let body = event["tool_input"]["content"].as_str()?;
    (crate::output_name(name) && crate::output_text(body)).then_some(Signal::Created { name, body })
}

// ArtifactMetadata does not prove a new file. Exclude child conversations,
// prompt, tool result and arguments from the emitted signal.
pub fn antigravity(conversation: &str, event: &Value) -> Option<Signal<'static>> {
    if conversation.is_empty()
        || event["conversationId"] != conversation
        || event["rootConversationId"] != conversation
        || event["hookEventName"] != "PostToolUse"
        || event.get("error").is_some_and(|e| e != "")
    {
        return None;
    }
    matches!(
        event["toolCall"]["name"].as_str(),
        Some("write_file" | "edit_file")
    )
    .then_some(Signal::Edited)
}

pub fn t3(project: &str, thread: &str, event: &Value) -> Option<Signal<'static>> {
    if project.is_empty()
        || thread.is_empty()
        || event["projectId"] != project
        || event["threadId"] != thread
        || event["isSubagentChild"] != false
        || !event["parentThreadId"].is_null()
    {
        return None;
    }
    match event["type"].as_str()? {
        "thread.run_settled" if event["outcome"] == "completed" => Some(Signal::Settled),
        "thread.needs_input" => Some(Signal::NeedsInput),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn projections_reject_siblings_and_overwrites() {
        let mut c = json!({"session_id":"one","hook_event_name":"PostToolUse","tool_name":"Write","tool_input":{"file_path":"/qa/new.md","content":"approved"},"tool_response":{"type":"create","filePath":"/qa/new.md"}});
        let root = std::path::Path::new("/qa");
        assert_eq!(
            claude_creation("one", root, &c),
            Some(Signal::Created {
                name: "new.md",
                body: "approved"
            })
        );
        assert_eq!(claude_creation("two", root, &c), None);
        c["tool_response"]["type"] = json!("update");
        assert_eq!(claude_creation("one", root, &c), None);
        let mut a = json!({"conversationId":"one","rootConversationId":"one","hookEventName":"PostToolUse","toolCall":{"name":"edit_file"},"lastUserInput":"PRIVATE"});
        assert_eq!(antigravity("one", &a), Some(Signal::Edited));
        assert_eq!(antigravity("two", &a), None);
        a["rootConversationId"] = json!("two");
        assert_eq!(antigravity("one", &a), None);
        let t = json!({"threadId":"one","isSubagentChild":false,"parentThreadId":null,"projectId":"team","type":"thread.run_settled","outcome":"completed"});
        assert_eq!(t3("team", "one", &t), Some(Signal::Settled));
        assert_eq!(t3("team", "two", &t), None);
    }
}
