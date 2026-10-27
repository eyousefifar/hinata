//! Strips `<think>…</think>` reasoning and stray think tags from streamed
//! content. With `tool_choice` forced, the distil occasionally closes a
//! think block inside the content stream; the raw tag must never reach TTS.
//! Holds back a possible partial tag at the buffer edge until the next
//! delta resolves it.

pub(crate) struct ThinkFilter {
    inside: bool,
    pending: String,
}

impl ThinkFilter {
    pub(crate) fn new() -> Self {
        Self { inside: false, pending: String::new() }
    }

    /// Returns the speakable text for this delta.
    pub(crate) fn push(&mut self, delta: &str) -> String {
        self.pending.push_str(delta);
        let buf = std::mem::take(&mut self.pending);
        let bytes = buf.as_bytes();
        let mut out = String::with_capacity(buf.len());
        let mut chars = buf.char_indices().peekable();
        while let Some((i, c)) = chars.next() {
            if c == '<' {
                let window = &bytes[i..];
                match window.iter().take(12).position(|&b| b == b'>') {
                    Some(off) => {
                        let tag = &buf[i..i + off + 1];
                        let lower = tag.to_ascii_lowercase();
                        if lower == "<think>" {
                            self.inside = true;
                        } else if lower == "</think>" {
                            self.inside = false;
                        } else if !self.inside {
                            out.push_str(tag);
                        }
                        for _ in 1..tag.chars().count() {
                            chars.next();
                        }
                    }
                    None if window.len() < 12 => {
                        // could complete on the next delta — hold it back
                        self.pending = buf[i..].to_string();
                        break;
                    }
                    None => {
                        if !self.inside {
                            out.push('<');
                        }
                    }
                }
                continue;
            }
            if !self.inside {
                out.push(c);
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn think_filter_strips_blocks_and_stray_tags() {
        let mut f = ThinkFilter::new();
        assert_eq!(f.push("<think>hidden</think>visible"), "visible");
        let mut f = ThinkFilter::new();
        // tags split across deltas
        let a = f.push("before <thi");
        let b = f.push("nk>reasoning</thi");
        let c = f.push("nk> after");
        assert_eq!(format!("{a}{b}{c}"), "before  after");
        let mut f = ThinkFilter::new();
        assert_eq!(f.push("stray </think> tail"), "stray  tail");
    }

    #[test]
    fn think_filter_passes_plain_text_and_angle_brackets() {
        let mut f = ThinkFilter::new();
        assert_eq!(f.push("5 < 10 and a <tag> stays"), "5 < 10 and a <tag> stays");
    }
}
