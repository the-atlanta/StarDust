//! Chat/log string assembly: heavy String use, joins, padding and a greedy
//! word-wrap pass. All inputs are deterministic so the exact bytes produced
//! match the Java port.

use crate::entity::Entity;
use crate::queries::NearHit;

/// One-line tick summary for the rolling log.
pub fn tick_log(t: u64, hub: Option<&Entity>, near_count: usize, first_name: &str, first_dsq: i64) -> String {
    let mut sb = String::with_capacity(96);
    sb.push('T');
    sb.push_str(&t.to_string());
    sb.push_str("|hub=");
    sb.push_str(match hub {
        Some(h) => &h.name,
        None => "-",
    });
    sb.push_str("|near=");
    sb.push_str(&near_count.to_string());
    sb.push_str("|first=");
    sb.push_str(first_name);
    sb.push_str("|d0=");
    sb.push_str(&first_dsq.to_string());
    sb
}

/// Chat lines "said" by the top neighbours, joined into one segment.
pub fn chat_segment(top: &[NearHit]) -> String {
    let mut sb = String::with_capacity(128);
    let n = std::cmp::min(3, top.len());
    for i in 0..n {
        if i > 0 {
            sb.push_str(" ; ");
        }
        let e = &top[i].entity;
        sb.push('<');
        sb.push_str(&e.name);
        sb.push('>');
        sb.push_str(" hp=");
        sb.push_str(&e.hp.to_string());
        sb.push_str(" p=");
        sb.push_str(&(e.pos.x as i64).to_string());
        sb.push(',');
        sb.push_str(&(e.pos.y as i64).to_string());
        sb.push(',');
        sb.push_str(&(e.pos.z as i64).to_string());
        sb.push_str(" tags=");
        sb.push_str(&join_tags(&e.tags));
    }
    if n == 0 {
        sb.push_str("<silence>");
    }
    sb
}

pub fn join_tags(tags: &[String]) -> String {
    if tags.is_empty() {
        return "[]".to_string();
    }
    let mut sb = String::with_capacity(32);
    sb.push('[');
    for (i, t) in tags.iter().enumerate() {
        if i > 0 {
            sb.push(',');
        }
        sb.push_str(t);
    }
    sb.push(']');
    sb
}

/// Greedy word wrap at the given column. Splits on single spaces; words
/// longer than width are hard-split. Mirrors the Java port byte-for-byte
/// (all inputs are ASCII, so byte indexing is safe).
pub fn word_wrap(text: &str, width: usize) -> String {
    let mut out = String::with_capacity(text.len() + 32);
    let mut col = 0usize;
    let bytes = text.as_bytes();
    let n = bytes.len();
    let mut i = 0usize;
    while i < n {
        let sp = find_space(bytes, i);
        let mut word: &[u8] = match sp {
            Some(p) => &bytes[i..p],
            None => &bytes[i..],
        };
        let mut wlen = word.len();
        while wlen > width {
            if col > 0 {
                out.push('\n');
                col = 0;
            }
            out.push_str(std::str::from_utf8(&word[..width]).unwrap());
            word = &word[width..];
            wlen -= width;
        }
        let word_str = std::str::from_utf8(word).unwrap();
        if col == 0 {
            out.push_str(word_str);
            col = wlen;
        } else if col + 1 + wlen <= width {
            out.push(' ');
            out.push_str(word_str);
            col += 1 + wlen;
        } else {
            out.push('\n');
            out.push_str(word_str);
            col = wlen;
        }
        match sp {
            Some(p) => i = p + 1,
            None => break,
        }
    }
    out
}

fn find_space(bytes: &[u8], from: usize) -> Option<usize> {
    let mut i = from;
    while i < bytes.len() {
        if bytes[i] == b' ' {
            return Some(i);
        }
        i += 1;
    }
    None
}

/// Left-pad a string to width with spaces (no-op when already longer).
#[allow(dead_code)]
pub fn pad_left(s: &str, width: usize) -> String {
    if s.len() >= width {
        return s.to_string();
    }
    let mut sb = String::with_capacity(width);
    for _ in s.len()..width {
        sb.push(' ');
    }
    sb.push_str(s);
    sb
}

/// Server-style MOTD banner assembled once at startup.
pub fn motd(ticks: u64, initial_entities: usize) -> String {
    let mut sb = String::with_capacity(256);
    sb.push_str("+--------------------------------------+\n");
    sb.push_str("|  STARDUST SPIKE 001 :: tick engine   |\n");
    sb.push_str("+--------------------------------------+\n");
    sb.push_str("ticks=");
    sb.push_str(&ticks.to_string());
    sb.push('\n');
    sb.push_str("initial_entities=");
    sb.push_str(&initial_entities.to_string());
    sb.push('\n');
    sb.push_str("mode=");
    sb.push_str("deterministic");
    sb.push('\n');
    sb
}

/// Compact "BOX" line summarising a box query.
pub fn box_line(bxs: &[Entity]) -> String {
    let mut sb = String::with_capacity(64);
    sb.push_str("BOX:");
    sb.push_str(&bxs.len().to_string());
    sb.push(':');
    for e in bxs {
        sb.push_str(&e.id.to_string());
        sb.push(',');
    }
    sb
}

/// Compact "TAG" line summarising a tag query.
pub fn tag_line(tag: &str, hits: &[Entity]) -> String {
    let mut sb = String::with_capacity(64);
    sb.push_str("TAG:");
    sb.push_str(tag);
    sb.push(':');
    sb.push_str(&hits.len().to_string());
    sb.push(':');
    for e in hits {
        sb.push_str(&e.id.to_string());
        sb.push('/');
        sb.push_str(&e.hp.to_string());
        sb.push(',');
    }
    sb
}
