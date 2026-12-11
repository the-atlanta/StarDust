
// ── Форматирование (повторяет MainScreen.tsx) ──────────────────────

/// `formatPlaytime`: «35ч 31м», «12м», «45с».
pub fn format_playtime(seconds: u64) -> String {
    if seconds < 60 {
        return format!("{seconds}с");
    }
    let hours = seconds / 3600;
    let minutes = (seconds % 3600) / 60;
    if hours == 0 {
        format!("{minutes}м")
    } else {
        format!("{hours}ч {minutes}м")
    }
}
