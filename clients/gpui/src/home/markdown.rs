//! Markdown постов новостей (`Markdown`/`formatInline` из `NewsScreen.tsx`):
//! заголовки, списки, абзацы, **жирный**, *курсив*, `код`, [ссылки](https://…).

use std::ops::Range;

use gpui::{
    div, prelude::*, px, AnyElement, FontStyle, FontWeight, HighlightStyle, InteractiveText, StyledText,
    UnderlineStyle,
};

use crate::theme;

#[derive(Default)]
pub(crate) struct Inline {
    pub text: String,
    pub marks: Vec<(Range<usize>, HighlightStyle)>,
    pub links: Vec<(Range<usize>, String)>,
}

/// Разбор строки: порядок токенов и правила как в регулярке оригинала
/// (`[^*]+` внутри звёздочек, только http(s)-ссылки).
pub(crate) fn parse_inline(src: &str) -> Inline {
    let mut out = Inline::default();
    let mut i = 0;
    while i < src.len() {
        let rest = &src[i..];
        let tok = if let Some(r) = rest.strip_prefix("**") {
            r.find('*').filter(|&e| e > 0 && r[e..].starts_with("**")).map(|e| (4 + e, &r[..e], 'b'))
        } else if let Some(r) = rest.strip_prefix('*') {
            r.find('*').filter(|&e| e > 0).map(|e| (2 + e, &r[..e], 'i'))
        } else if let Some(r) = rest.strip_prefix('`') {
            r.find('`').filter(|&e| e > 0).map(|e| (2 + e, &r[..e], 'c'))
        } else {
            None
        };
        let link = rest.strip_prefix('[').and_then(|r| {
            let mid = r.find("](")?;
            let label = &r[..mid];
            let url = &r[mid + 2..];
            let end = url.find(')')?;
            let url = &url[..end];
            (!label.is_empty() && !label.contains(']') && (url.starts_with("http://") || url.starts_with("https://")) && !url.contains(char::is_whitespace))
                .then(|| (mid + end + 4, label, url))
        });
        if let Some((len, label, url)) = link {
            let at = out.text.len();
            out.text.push_str(label);
            let range = at..out.text.len();
            let style = HighlightStyle {
                color: Some(gpui::rgb(0xb6a9ff).into()),
                underline: Some(UnderlineStyle { thickness: px(1.), color: Some(gpui::rgb(0xb6a9ff).into()), wavy: false }),
                ..Default::default()
            };
            out.marks.push((range.clone(), style));
            out.links.push((range, url.to_string()));
            i += len;
        } else if let Some((len, inner, kind)) = tok {
            let at = out.text.len();
            out.text.push_str(inner);
            let style = match kind {
                'b' => HighlightStyle { font_weight: Some(FontWeight::BOLD), ..Default::default() },
                'i' => HighlightStyle { font_style: Some(FontStyle::Italic), ..Default::default() },
                _ => HighlightStyle { background_color: Some(theme::white_alpha(0.09)), ..Default::default() },
            };
            out.marks.push((at..out.text.len(), style));
            i += len;
        } else {
            let ch = rest.chars().next().unwrap_or(' ');
            out.text.push(ch);
            i += ch.len_utf8();
        }
    }
    out
}

fn text_el(inl: Inline, id: (&'static str, usize), size: f32, bold: bool) -> AnyElement {
    let styled = StyledText::new(inl.text).with_highlights(inl.marks);
    let body = if inl.links.is_empty() {
        styled.into_any_element()
    } else {
        let (ranges, urls): (Vec<_>, Vec<_>) = inl.links.into_iter().unzip();
        InteractiveText::new(id, styled)
            .on_click(ranges, move |ix, _, cx| if !super::fixture::enabled() { cx.open_url(&urls[ix]) })
            .into_any_element()
    };
    div().text_size(px(size)).line_height(px(size * 1.65)).when(bold, |d| d.font_weight(FontWeight::BOLD)).child(body).into_any_element()
}

fn list_marker(line: &str) -> Option<(Option<usize>, &str)> {
    let t = line.trim();
    if let Some(r) = t.strip_prefix("- ").or_else(|| t.strip_prefix("* ")) {
        return Some((None, r.trim_start()));
    }
    let dots = t.find(". ")?;
    t[..dots].parse::<usize>().ok().map(|n| (Some(n), t[dots + 2..].trim_start()))
}

/// Блоки поста: `seed` делает id ссылок уникальными между постами.
pub(crate) fn blocks(markdown: &str, seed: usize) -> Vec<AnyElement> {
    let lines: Vec<&str> = markdown.lines().map(str::trim).collect();
    let (mut out, mut i, mut n) = (Vec::new(), 0, seed * 1000);
    while i < lines.len() {
        let line = lines[i];
        n += 1;
        if line.is_empty() {
            i += 1;
        } else if let Some(h) = line.strip_prefix("###").or_else(|| line.strip_prefix("##")).or_else(|| line.strip_prefix('#')).filter(|h| h.starts_with(' ')) {
            out.push(div().mt(px(18.)).mb(px(8.)).child(text_el(parse_inline(h.trim()), ("md", n), 15., true)).into_any_element());
            i += 1;
        } else if list_marker(line).is_some() {
            let mut items = Vec::new();
            while i < lines.len() {
                let Some((num, text)) = list_marker(lines[i]) else { break };
                n += 1;
                let mark = num.map_or("•".to_string(), |v| format!("{v}."));
                items.push(
                    div().flex().gap(px(8.)).child(div().w(px(14.)).flex_shrink_0().text_size(px(14.)).line_height(px(23.)).child(mark))
                        .child(div().flex_1().child(text_el(parse_inline(text), ("md", n), 14., false))),
                );
                i += 1;
            }
            out.push(div().mt(px(10.)).ml(px(6.)).flex().flex_col().children(items).into_any_element());
        } else {
            let mut para = Vec::new();
            while i < lines.len() && !lines[i].is_empty() && list_marker(lines[i]).is_none() && !lines[i].starts_with('#') {
                para.push(lines[i]);
                i += 1;
            }
            out.push(div().mt(px(if out.is_empty() { 0. } else { 10. })).child(text_el(parse_inline(&para.join("\n")), ("md", n), 14., false)).into_any_element());
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn inline_marks_and_links() {
        let i = parse_inline("a **b** *c* `d` [e](https://x.y/z) [bad](ftp://q)");
        assert_eq!(i.text, "a b c d e [bad](ftp://q)");
        assert_eq!(i.marks.len(), 4);
        assert_eq!(i.links.len(), 1);
        assert_eq!(&i.text[i.links[0].0.clone()], "e");
        assert_eq!(i.links[0].1, "https://x.y/z");
    }

    #[test]
    fn unclosed_stays_literal() {
        assert_eq!(parse_inline("a *b `c").text, "a *b `c");
    }
}
