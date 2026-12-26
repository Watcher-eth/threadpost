//! Cursor's local hooks only. An edit is evidence of activity, never of file ownership.
use super::*;

#[derive(Deserialize)]
struct Hook {
    conversation_id: String,
    generation_id: String,
    hook_event_name: String,
    workspace_roots: Vec<PathBuf>,
    cwd: Option<PathBuf>,
    parent_conversation_id: Option<String>,
    subagent_id: Option<String>,
    agent_id: Option<String>,
    parent_id: Option<String>,
    subagent_type: Option<String>,
    is_subagent: Option<bool>,
    tool_name: Option<String>,
    tool_use_id: Option<String>,
    tool_input: Option<Value>,
}

impl Connection<'_> {
    pub(super) fn cursor_hook(&self, input: &mut impl Read, kind: &str) -> R<Value> {
        let (id, head) = desktop::route(input, b"conversation_id").ok_or(DENY)?;
        let key = self.key(&id);
        let path = self.consent(&key);
        let issued = match kind {
            "share" => None,
            "call" => Some(generation(&path)?),
            "notice" if mode(&path)? == "progress" => Some(generation(&path)?),
            _ => return Err(DENY.into()),
        };
        let mut reader = io::BufReader::new(head.as_slice().chain(input).take(262145));
        let event: Hook = serde_json::from_reader(&mut reader)?;
        check(
            reader.get_ref().limit() > 0
                && event.conversation_id == id
                && chat::uuid(&event.generation_id)
                && event.workspace_roots == std::slice::from_ref(&self.root)
                && event.cwd.as_ref().is_none_or(|p| p == &self.root)
                && event.parent_conversation_id.is_none()
                && event.subagent_id.is_none()
                && event.agent_id.is_none()
                && event.parent_id.is_none()
                && event.subagent_type.is_none()
                && !event.is_subagent.unwrap_or(false),
            DENY,
        )?;
        if let Some(before) = issued {
            check(generation(&path)? == before, DENY)?;
        }
        if kind == "notice" {
            check(
                event.hook_event_name == "afterFileEdit"
                    && mode(&path)? == "progress"
                    && !self.profile.join("read-only").try_exists()?,
                DENY,
            )?;
            self.verify()?;
            let request = digest(format!("{key}/edit/{}", event.generation_id));
            client::post_with_timeout(
                &self.origin,
                &self.grant,
                "v1/publish",
                json!({"request":request,"kind":"progress","key":key,"body":"Edit reported"}),
                client::roots(self.profile)?.as_deref(),
                Duration::from_secs(2),
            )?;
            return Ok(json!({}));
        }
        let name = event
            .tool_name
            .as_deref()
            .and_then(|n| n.strip_prefix("MCP:"))
            .ok_or(DENY)?;
        let prefix = cursor_prefix(&local::folder_id(&self.root));
        let op = name
            .strip_prefix("mcp_collab_")
            .unwrap_or(name)
            .strip_prefix(&prefix)
            .ok_or(DENY)?;
        let call = event.tool_use_id.ok_or(DENY)?;
        let args = event.tool_input.ok_or(DENY)?;
        check(
            event.hook_event_name == "preToolUse"
                && !call.is_empty()
                && call.len() <= 256
                && args.is_object()
                && args.get("collab_proof").is_none()
                && match op {
                    "share_chat" => kind == "share" && args == json!({}),
                    "leave_chat" | "query" | "publish" | "subscribe" => kind == "call",
                    _ => false,
                },
            DENY,
        )?;
        let proof = self.issue(&id, op, &args, &call)?;
        Ok(json!({"permission":"allow","updated_input":{"collab_proof":proof}}))
    }
}
