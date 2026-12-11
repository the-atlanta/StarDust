use super::*;

pub(crate) fn class_matches(cls: &[char], ch: char) -> bool {
    // cls без внешних скобок; форма: [^]a-z0-9_
    let (neg, body) = match cls.first() {
        Some('^') => (true, &cls[1..]),
        _ => (false, cls),
    };
    let mut hit = false;
    let mut i = 0;
    while i < body.len() {
        if i + 2 < body.len() && body[i + 1] == '-' {
            if body[i] <= ch && ch <= body[i + 2] {
                hit = true;
            }
            i += 3;
        } else {
            if body[i] == ch {
                hit = true;
            }
            i += 1;
        }
    }
    hit != neg
}

/// Один атом: (совпал, съел_паттерна, съел_текста).
pub(crate) fn atom_match(pat: &[char], text: &[char]) -> Option<(bool, usize, usize)> {
    match pat.first()? {
        '.' => {
            let ok = !text.is_empty();
            Some((ok, 1, usize::from(ok)))
        }
        '\\' => {
            let esc = *pat.get(1)?;
            let ok = match esc {
                'd' => text.first().is_some_and(|c| c.is_ascii_digit()),
                'w' => text.first().is_some_and(|c| c.is_alphanumeric() || *c == '_'),
                's' => text.first().is_some_and(|c| c.is_whitespace()),
                other => text.first() == Some(&other),
            };
            Some((ok, 2, usize::from(ok)))
        }
        '[' => {
            let end = pat.iter().position(|&c| c == ']')?;
            let cls = &pat[1..end];
            let ok = text.first().is_some_and(|c| class_matches(cls, *c));
            Some((ok, end + 1, usize::from(ok)))
        }
        c => {
            let ok = text.first() == Some(c);
            Some((ok, 1, usize::from(ok)))
        }
    }
}

pub(crate) fn match_at(pat: &[char], text: &[char]) -> bool {
    if pat.is_empty() {
        return true;
    }
    if pat[0] == '$' && pat.len() == 1 {
        return text.is_empty();
    }
    let Some((_, plen, _)) = atom_match(pat, text) else {
        return false;
    };
    let (min_rep, max_one, rest) = match pat.get(plen) {
        Some('*') => (0usize, false, plen + 1),
        Some('+') => (1usize, false, plen + 1),
        Some('?') => (0usize, true, plen + 1),
        _ => (1usize, true, plen),
    };
    // Считаем повторы атома подряд.
    let mut reps = 0usize;
    let mut consumed = 0usize;
    let mut per = 0usize;
    loop {
        let Some((ok, _, tlen)) = atom_match(&pat[..plen], &text[consumed..]) else {
            break;
        };
        if !ok || tlen == 0 {
            break;
        }
        per = tlen;
        reps += 1;
        consumed += tlen;
        if max_one || consumed >= text.len() {
            break;
        }
    }
    if reps < min_rep {
        return false;
    }
    if max_one && min_rep == 1 && pat.get(plen).is_none() {
        return match_at(&pat[rest..], &text[consumed..]);
    }
    // Жадный перебор от reps вниз до min_rep.
    let mut r = reps;
    loop {
        let skip = consumed - (reps - r) * per;
        if match_at(&pat[rest..], &text[skip..]) {
            return true;
        }
        if r == min_rep {
            break;
        }
        r -= 1;
    }
    false
}

/// Мини-regex для превью: альтернативы через `|`, регистронезависимо.
pub fn mini_regex_match(pattern: &str, text: &str) -> bool {
    let pat_l = pattern.to_lowercase();
    let text_l = text.to_lowercase();
    let text_chars: Vec<char> = text_l.chars().collect();
    for alt in pat_l.split('|') {
        let pat_chars: Vec<char> = alt.chars().collect();
        let anchor_start = pat_chars.first() == Some(&'^');
        let body: &[char] = if anchor_start { &pat_chars[1..] } else { &pat_chars[..] };
        if anchor_start {
            if match_at(body, &text_chars) {
                return true;
            }
        } else {
            for start in 0..=text_chars.len() {
                if match_at(body, &text_chars[start..]) {
                    return true;
                }
            }
        }
    }
    false
}

pub(crate) fn entry_matches(e: &LogEntry, query: &str, use_regex: bool) -> bool {
    let q = query.trim();
    if q.is_empty() {
        return true;
    }
    let hay = format!("{} {} {} {} {}", e.time, e.origin, e.thread, e.level.label(), e.message);
    if use_regex {
        mini_regex_match(q, &hay)
    } else {
        hay.to_lowercase().contains(&q.to_lowercase())
    }
}

// ── Вью ─────────────────────────────────────────────────────────────
