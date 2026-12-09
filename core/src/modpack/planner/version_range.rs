use super::*;

fn bad_range() -> DomainError {
    DomainError::new(ErrorKind::InvalidInput, "manifest.bad_version_range", false)
}

fn parse_version(text: &str) -> Result<Vec<u64>> {
    let text = text.trim().trim_start_matches('v');
    if text.is_empty() {
        return Err(bad_range());
    }
    let mut segments = Vec::new();
    for part in text.split('.') {
        if part.is_empty() || !part.bytes().all(|b| b.is_ascii_digit()) {
            return Err(bad_range());
        }
        segments.push(part.parse::<u64>().map_err(|_| bad_range())?);
    }
    Ok(segments)
}

fn cmp_versions(a: &[u64], b: &[u64]) -> std::cmp::Ordering {
    let len = a.len().max(b.len());
    for i in 0..len {
        let av = a.get(i).copied().unwrap_or(0);
        let bv = b.get(i).copied().unwrap_or(0);
        match av.cmp(&bv) {
            std::cmp::Ordering::Equal => continue,
            other => return other,
        }
    }
    std::cmp::Ordering::Equal
}

/// Поддерживаются: точная, `>=v`, `<=v`, `>v`, `<v`, `[a,b]`, `[a,b)`,
/// `(a,b]`, `(a,b)`, пустой/`*` — всегда true. Непарсящийся диапазон —
/// `InvalidInput/manifest.bad_version_range`, не `false`.
pub fn eval_version_range(range: &str, version: &str) -> Result<bool> {
    use std::cmp::Ordering;
    let range = range.trim();
    if range.is_empty() || range == "*" {
        return Ok(true);
    }
    let actual = parse_version(version)?;
    if let Some(rest) = range.strip_prefix(">=") {
        return Ok(cmp_versions(&actual, &parse_version(rest)?) != Ordering::Less);
    }
    if let Some(rest) = range.strip_prefix("<=") {
        return Ok(cmp_versions(&actual, &parse_version(rest)?) != Ordering::Greater);
    }
    if let Some(rest) = range.strip_prefix('>') {
        return Ok(cmp_versions(&actual, &parse_version(rest)?) == Ordering::Greater);
    }
    if let Some(rest) = range.strip_prefix('<') {
        return Ok(cmp_versions(&actual, &parse_version(rest)?) == Ordering::Less);
    }
    let first = range.chars().next().unwrap_or(' ');
    if first == '[' || first == '(' {
        let last = range.chars().last().unwrap_or(' ');
        if last != ']' && last != ')' {
            return Err(bad_range());
        }
        let inner = &range[1..range.len() - 1];
        let parts: Vec<&str> = inner.split(',').collect();
        if parts.len() == 1 {
            return Ok(cmp_versions(&actual, &parse_version(parts[0])?) == Ordering::Equal);
        }
        if parts.len() != 2 {
            return Err(bad_range());
        }
        let lower = parse_version(parts[0])?;
        let upper = parse_version(parts[1])?;
        let lower_ok = if first == '[' {
            cmp_versions(&actual, &lower) != Ordering::Less
        } else {
            cmp_versions(&actual, &lower) == Ordering::Greater
        };
        let upper_ok = if last == ']' {
            cmp_versions(&actual, &upper) != Ordering::Greater
        } else {
            cmp_versions(&actual, &upper) == Ordering::Less
        };
        return Ok(lower_ok && upper_ok);
    }
    Ok(cmp_versions(&actual, &parse_version(range)?) == Ordering::Equal)
}

