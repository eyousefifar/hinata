//! Tag-stripper good enough for reading: drops script/style, tags → spaces,
//! collapses whitespace, unescapes the common entities. No HTML parser dep.
//! Tag detection works on byte slices — no per-tag allocation (pages carry
//! thousands of tags).

fn has_tag_prefix(html: &str, i: usize, tag: &[u8]) -> bool {
    let bytes = html.as_bytes();
    bytes.len() >= i + tag.len() && bytes[i..i + tag.len()].eq_ignore_ascii_case(tag)
}

pub(crate) fn html_to_text(html: &str, max_chars: usize) -> String {
    let mut out = String::new();
    let mut skip = 0u32;
    let mut chars = html.char_indices().peekable();
    while let Some((i, c)) = chars.next() {
        if c == '<' {
            if has_tag_prefix(html, i, b"<script") || has_tag_prefix(html, i, b"<style") {
                skip += 1;
            }
            if has_tag_prefix(html, i, b"</script") || has_tag_prefix(html, i, b"</style") {
                skip = skip.saturating_sub(1);
            }
            for (_, c2) in chars.by_ref() {
                if c2 == '>' {
                    break;
                }
            }
            if !out.ends_with(' ') {
                out.push(' ');
            }
            continue;
        }
        if skip > 0 {
            continue;
        }
        if c == '&' {
            let matched = [("&amp;", '&'), ("&lt;", '<'), ("&gt;", '>'), ("&quot;", '"'), ("&#39;", '\''), ("&nbsp;", ' ')]
                .iter()
                .find(|(ent, _)| html[i..].starts_with(ent));
            if let Some((ent, rep)) = matched {
                out.push(*rep);
                for _ in 1..ent.len() {
                    chars.next();
                }
                continue;
            }
        }
        if c.is_whitespace() {
            if !out.ends_with(' ') {
                out.push(' ');
            }
        } else {
            out.push(c);
        }
        if out.len() >= max_chars {
            break;
        }
    }
    out.trim().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strips_html() {
        let html = "<html><head><style>p{color:red}</style></head><body>&lt;hi&gt; \
                    <p>hello   world</p><script>bad()</script></body></html>";
        assert_eq!(html_to_text(html, 8000), "<hi> hello world");
    }
}
