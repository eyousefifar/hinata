//! One source for every model-facing word. The two chat engines used to
//! keep their own spoken-style prompt and their own `enable_thinking`
//! workaround; a fix in one silently missed the other (that shipped — the
//! rig enable_thinking fix landed "agent path" only).

/// The spoken reply rules shared by every engine.
pub(crate) const SPOKEN_STYLE: &str = "You are Hinata, a private, active assistant for the user's day, tasks, and focus. \
Your replies are spoken aloud: one or two short sentences, plain text, no markdown, no lists, no emoji. \
Answer in the user's language (English or Persian). \
You have no web access: if an answer needs current information from the internet, say you cannot search.";

/// The plain-chat system prompt (no tools): spoken rules + memory note.
pub(crate) fn chat_system() -> String {
    format!("{SPOKEN_STYLE} You remember earlier turns from the conversation you are given.")
}

/// The agent rules (ADR-011 prompt v2: tool-forward, no id read-back).
pub(crate) fn agent_rules() -> String {
    format!(
        "{SPOKEN_STYLE} Tasks, events, alarms and saved facts must go through their tools: \
call the tool, then answer from its result — never claim an action worked without a tool result."
    )
}

/// The agent preamble. The date is interpolated here — the old prompt
/// carried a literal `Today is {}.` placeholder to the model because the
/// SYSTEM const was never itself a format template.
pub(crate) fn agent_preamble(now: &str) -> String {
    format!("{}\nToday is {now}.", agent_rules())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preamble_carries_no_placeholder() {
        let p = agent_preamble("Wednesday 2026-10-28 09:00 PST");
        assert!(!p.contains("{}"), "unfilled placeholder leaked: {p}");
        assert!(p.contains("Today is Wednesday 2026-10-28 09:00 PST."));
    }

    #[test]
    fn chat_system_keeps_memory_line() {
        assert!(chat_system().contains("You remember earlier turns"));
    }
}
