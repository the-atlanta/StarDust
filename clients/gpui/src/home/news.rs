//! Новости: баннер на главном и лента (`NewsScreen.tsx`).

use super::ui;
use super::*;
use crate::core_link::news::Post;

pub(crate) fn seen_path() -> std::path::PathBuf {
    crate::skin::cache_dir().with_file_name("gpui-news-seen.txt")
}

impl HomeView {
    /// `.hero__news-banner`: свежий пост или приглашение в ленту.
    pub(crate) fn news_banner(&self, cx: &mut Context<Self>) -> AnyElement {
        let latest = self.state.news.as_ref().and_then(|posts| {
            posts.iter().max_by(|a, b| a.created_at.cmp(&b.created_at))
        });
        let latest_at = latest.map(|post| post.created_at.clone());
        let unread = latest_at.is_some() && latest_at != self.news_seen;
        let (title, excerpt) = match latest {
            Some(post) => (post.title.clone(), plain(&post.markdown)),
            None => ("Все новости сервера".into(), "События, обновления и объявления".into()),
        };
        let line = |text: String| div().w_full().overflow_hidden().whitespace_nowrap().text_ellipsis().child(text);
        div()
            .id("news-banner")
            .track_focus(&self.focus_news)
            .focus(|s| s.border_color(theme::accent()))
            .flex()
            .flex_shrink_0()
            .items_center()
            .gap(px(18.))
            .px(px(18.))
            .py(px(15.))
            .rounded(px(theme::RADIUS))
            .border_1()
            .border_color(theme::glass_border())
            .bg(theme::glass())
            .cursor_pointer()
            .hover(|s| s.border_color(theme::accent_alpha(0.48)).bg(theme::accent_alpha(0.1)))
            .relative()
            .on_click(cx.listener(move |this, _, _, cx| {
                if let Some(at) = latest_at.clone() {
                    if let Err(error) = std::fs::write(seen_path(), &at) {
                        eprintln!("news-seen not saved: {error}");
                    }
                    this.news_seen = Some(at);
                }
                this.open(Screen::News, cx)
            }))
            .when(unread, |d| d.child(
                div().absolute().top(px(12.)).right(px(14.)).size(px(8.)).rounded_full().bg(theme::amber())
                    .shadow(vec![theme::glow_shadow(theme::amber_alpha(0.8), 0., 10., 0.)]),
            ))
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.))
                    .flex()
                    .flex_col()
                    .gap(px(3.))
                    .when(latest.is_none(), |d| d.child(div().text_size(px(10.)).font_weight(FontWeight::EXTRA_BOLD)
                        .text_color(theme::muted()).child("НОВОСТИ СЕРВЕРА")))
                    .child(line(title).text_size(px(16.)).line_height(px(20.)).font_weight(FontWeight::BOLD).text_color(theme::text()))
                    .child(line(excerpt).text_size(px(13.)).line_height(px(16.)).text_color(theme::muted())),
            )
            .child(
                div()
                    .flex()
                    .flex_shrink_0()
                    .items_center()
                    .justify_center()
                    .size(px(30.))
                    .rounded(px(9.))
                    .border_1()
                    .border_color(theme::glass_border())
                    .text_size(px(18.))
                    .text_color(theme::text())
                    .child("→"),
            )
            .into_any_element()
    }

    pub(crate) fn news_feed(&self) -> AnyElement {
        let note = |title: &'static str, text: String| {
            div()
                .flex()
                .flex_col()
                .items_center()
                .gap(px(6.))
                .p(px(30.))
                .rounded(px(18.))
                .border_1()
                .border_dashed()
                .border_color(theme::glass_border())
                .child(ui::heading(title))
                .child(ui::caption(text).text_size(px(15.)))
                .into_any_element()
        };
        let body: Vec<AnyElement> = match (&self.state.news, &self.state.news_error) {
            (Some(posts), _) if posts.is_empty() => {
                vec![note("Новостей пока нет", "Когда появится что-то важное, оно будет здесь.".into())]
            }
            (Some(posts), _) => posts.iter().enumerate().map(|(i, p)| post_card(i, p)).collect(),
            (None, Some(error)) => vec![note("Новости временно недоступны", error.clone())],
            (None, None) => vec![note("Загружаем новости…", String::new())],
        };
        div()
            .id("news-feed")
            .flex_1()
            .min_h(px(0.))
            .overflow_y_scroll()
            .px(px(78.))
            .py(px(36.))
            .flex()
            .flex_col()
            .gap(px(14.))
            .children(body)
            .into_any_element()
    }
}

fn post_card(seed: usize, post: &Post) -> AnyElement {
    let date = ru_date(&post.created_at);
    div()
        .flex()
        .flex_col()
        .flex_shrink_0()
        .gap(px(12.))
        .px(px(28.))
        .py(px(24.))
        .rounded(px(18.))
        .border_1()
        .border_color(theme::glass_border())
        .bg(gpui::rgba(0x1619287a))
        .child(
            div()
                .flex()
                .justify_between()
                .text_size(px(12.))
                .text_color(theme::muted())
                .child(
                    div()
                        .flex()
                        .gap(px(8.))
                        .when(post.pinned, |d| d.child(
                            div().px(px(7.)).rounded_full().bg(theme::accent_alpha(0.12)).text_size(px(10.))
                                .font_weight(FontWeight::EXTRA_BOLD).text_color(theme::gold()).child("ЗАКРЕПЛЕНО"),
                        ))
                        .child(post.author.clone()),
                )
                .child(date),
        )
        .child(div().text_size(px(22.)).line_height(px(26.)).font_weight(FontWeight::BOLD).text_color(theme::text()).child(post.title.clone()))
        .child(div().text_size(px(14.)).line_height(px(23.)).text_color(theme::text_alpha(0.9)).flex().flex_col().children(super::markdown::blocks(&post.markdown, seed)))
        .into_any_element()
}

/// Markdown без разметки: подписи ссылок, без `**`, `__`, `` ` ``.
pub(crate) fn plain(markdown: &str) -> String {
    let mut out = String::new();
    let mut rest = markdown;
    while let Some(start) = rest.find('[') {
        let link = rest[start + 1..].find("](").and_then(|mid| {
            let mid = start + 1 + mid;
            rest[mid + 2..].find(')').map(|end| (mid, mid + 2 + end))
        });
        let Some((mid, end)) = link else { break };
        out.push_str(rest[..start].trim_end_matches('!'));
        out.push_str(&rest[start + 1..mid]);
        rest = &rest[end + 1..];
    }
    out.push_str(rest);
    out.replace("**", "").replace("__", "").replace('`', "").replace('#', "").replace('\n', " ").trim().to_string()
}

/// RFC 3339 -> разобранное местное время.
pub(crate) fn local_date(value: &str) -> Option<libc::tm> {
    let part = |from: usize, to: usize| value.get(from..to).and_then(|v| v.parse::<i32>().ok());
    let (Some(year), Some(month), Some(day), Some(hour), Some(minute)) =
        (part(0, 4), part(5, 7), part(8, 10), part(11, 13), part(14, 16))
    else {
        return None;
    };
    // SAFETY: tm заполняется целиком нулями и нужными полями; обе функции потокобезопасны.
    let parsed = unsafe {
        let mut utc: libc::tm = std::mem::zeroed();
        (utc.tm_year, utc.tm_mon, utc.tm_mday) = (year - 1900, month - 1, day);
        (utc.tm_hour, utc.tm_min) = (hour, minute);
        let offset = value.get(19..).and_then(|tail| {
            let at = tail.find(['+', '-'])?;
            let sign = if tail.as_bytes()[at] == b'+' { 1 } else { -1 };
            let h: i64 = tail.get(at + 1..at + 3)?.parse().ok()?;
            let m: i64 = tail.get(at + 4..at + 6)?.parse().ok()?;
            Some(sign * (h * 3600 + m * 60))
        });
        let epoch = crate::platform::utc_epoch(&mut utc) - offset.unwrap_or(0);
        crate::platform::local_tm(epoch)
    };
    parsed
}

/// RFC 3339 -> «24 июл., 04:35» по местному времени, как `toLocaleString`.
pub(crate) fn ru_date(value: &str) -> String {
    let Some(local) = local_date(value) else {
        return value.to_string();
    };
    const MONTHS: [&str; 12] = ["янв.", "февр.", "мар.", "апр.", "мая", "июн.", "июл.", "авг.", "сент.", "окт.", "нояб.", "дек."];
    let name = MONTHS[local.tm_mon.clamp(0, 11) as usize];
    format!("{} {name}, {:02}:{:02}", local.tm_mday, local.tm_hour, local.tm_min)
}
