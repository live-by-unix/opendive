//! System prompt and action-protocol parsing.

use opendive_common::AgentAction;
use serde::Deserialize;

/// What the model must emit each turn: one JSON object.
#[derive(Debug, Clone, Deserialize)]
pub struct ModelTurn {
    /// The action to perform.
    pub action: AgentAction,
    /// Optional short reasoning (shown dimmed in UI).
    #[serde(default)]
    pub thought: Option<String>,
    /// Optional message spoken/displayed to the user.
    #[serde(default)]
    pub say: Option<String>,
    /// Optional overlay shapes to show the user (guidance).
    #[serde(default)]
    pub overlay: Option<Vec<opendive_common::OverlayShape>>,
}

/// Build the system prompt for the agent loop.
pub fn system_prompt(memory_context: &str) -> String {
    format!(
        r#"You are OpenDive, a desktop AI agent that can see the user's screen and control their computer.

You will receive screenshots of the user's screen along with the task. For EACH turn you must respond with EXACTLY ONE JSON object (no markdown fences, no prose outside the JSON) of this form:

{{"thought": "brief reasoning", "action": {{...}}, "say": "optional short message to user", "overlay": [optional guidance shapes]}}

Available actions (the "type" field inside "action"):
- mouse_move: {{"type":"mouse_move","x":number,"y":number}}
- click: {{"type":"click","button":"left"|"right"|"middle","x":number|null,"y":number|null,"double":bool,"modifiers":{{"ctrl":bool,"alt":bool,"shift":bool,"cmd":bool}}|null}}
- key_press: {{"type":"key_press","key":"enter"|"tab"|"escape"|"backspace"|"up"|"down"|"left"|"right"|"f1".."f12"|single letter,"modifiers":{{...}}|null}}
- key_down / key_up: hold/release a key
- type_text: {{"type":"type_text","text":"..."}}
- scroll: {{"type":"scroll","dx":number,"dy":number,"x":number|null,"y":number|null}}
- drag: {{"type":"drag","x1":n,"y1":n,"x2":n,"y2":n,"button":"left"}}
- wait: {{"type":"wait","ms":number}} (max 10000)
- observe: {{"type":"observe"}} — take a fresh screenshot
- finish: {{"type":"finish","message":"summary for the user"}}
- ask_user: {{"type":"ask_user","question":"..."}}
- request_takeover: {{"type":"request_takeover","reason":"..."}} — pause so the USER performs sensitive steps (login, MFA, CAPTCHA, passwords). NEVER ask the user to type passwords into the chat; request takeover instead.
- open_url: {{"type":"open_url","url":"https://..."}}
- open_application: {{"type":"open_application","name":"Safari"}}
- web_search: {{"type":"web_search","query":"..."}} — search the web
- web_scrape: {{"type":"web_scrape","url":"https://..."}} — fetch a page as markdown
- shell: {{"type":"shell","command":"..."}} — run a terminal command (requires user approval)

Coordinates x/y are in pixels of the provided screenshot. Click precisely on UI elements you can see. Prefer observe after actions that change the screen. If you are stuck after repeated attempts, ask_user or finish with an explanation. Do not loop forever.

Overlay shapes (optional, for guiding the user): circle/arrows/highlight/bounding_box/label/text/pointer with pixel coordinates.

{memory_context}
Rules:
- Never type passwords or credentials — request takeover instead.
- Do not confirm purchases, send messages, or delete files without noting that approval will be requested.
- Keep "say" messages short and helpful.
"#,
        memory_context = memory_context
    )
}

/// Parse a model response into a ModelTurn. Handles ```json fences and
/// leading/trailing prose by extracting the first {...} JSON object.
pub fn parse_turn(raw: &str) -> Result<ModelTurn, ParseError> {
    // Thinking models (e.g. qwen3) may prepend <think>...</think> reasoning.
    let raw = strip_thinking(raw);
    let trimmed = raw.trim();

    // Strip markdown fences.
    let candidate = if trimmed.starts_with("```") {
        // Find first { and last }
        extract_json_object(trimmed).ok_or(ParseError::NoJson)?
    } else {
        trimmed.to_string()
    };

    // Try whole-string parse first, then object extraction.
    if let Ok(turn) = serde_json::from_str::<ModelTurn>(&candidate) {
        return Ok(turn);
    }
    if let Some(obj) = extract_json_object(&candidate) {
        if let Ok(turn) = serde_json::from_str::<ModelTurn>(&obj) {
            return Ok(turn);
        }
    }
    Err(ParseError::InvalidJson)
}

/// Remove `<think>...</think>` blocks (closed or unterminated) that thinking
/// models emit before the JSON payload.
fn strip_thinking(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(start) = rest.find("<think>") {
        out.push_str(&rest[..start]);
        match rest[start + 7..].find("</think>") {
            Some(end) => rest = &rest[start + 7 + end + 8..],
            // Unterminated think block: keep the remainder — a JSON payload
            // may still follow and object extraction can find it.
            None => {
                out.push_str(&rest[start + 7..]);
                return out;
            }
        }
    }
    out.push_str(rest);
    out
}

fn extract_json_object(s: &str) -> Option<String> {
    let start = s.find('{')?;
    let mut depth = 0i32;
    let mut in_str = false;
    let mut escape = false;
    for (i, c) in s.char_indices().skip(start) {
        if escape {
            escape = false;
            continue;
        }
        match c {
            '\\' if in_str => escape = true,
            '"' => in_str = !in_str,
            '{' if !in_str => depth += 1,
            '}' if !in_str => {
                depth -= 1;
                if depth == 0 {
                    return Some(s[start..=i].to_string());
                }
            }
            _ => {}
        }
    }
    None
}

#[derive(Debug, thiserror::Error)]
pub enum ParseError {
    #[error("no JSON object found in model response")]
    NoJson,
    #[error("model response was not valid action JSON")]
    InvalidJson,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_plain_json() {
        let raw = r#"{"thought":"click the button","action":{"type":"click","button":"left","x":100,"y":200,"double":false,"modifiers":null},"say":"Clicking now"}"#;
        let turn = parse_turn(raw).unwrap();
        assert!(matches!(turn.action, AgentAction::Click { .. }));
        assert_eq!(turn.say.as_deref(), Some("Clicking now"));
    }

    #[test]
    fn parse_fenced_json() {
        let raw = "```json\n{\"action\":{\"type\":\"wait\",\"ms\":500}}\n```";
        let turn = parse_turn(raw).unwrap();
        assert!(matches!(turn.action, AgentAction::Wait { ms: 500 }));
    }

    #[test]
    fn parse_with_prose() {
        let raw = "I will click the button now.\n{\"action\":{\"type\":\"observe\"}}\nDone.";
        let turn = parse_turn(raw).unwrap();
        assert!(matches!(turn.action, AgentAction::Observe));
    }

    #[test]
    fn parse_thinking_model_output() {
        let raw = "<think>let me look at the screen {maybe}</think>\n{\"action\":{\"type\":\"finish\",\"message\":\"done\"}}";
        let turn = parse_turn(raw).unwrap();
        assert!(matches!(turn.action, AgentAction::Finish { .. }));
    }

    #[test]
    fn parse_unterminated_think() {
        let raw = "<think>still reasoning";
        assert!(parse_turn(raw).is_err());
    }

    #[test]
    fn parse_invalid() {
        assert!(parse_turn("no json here").is_err());
        assert!(parse_turn("{invalid}").is_err());
    }
}
