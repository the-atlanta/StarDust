use super::*;
use crate::core_link::Session;

#[test]
fn playtime_matches_original_format() {
    assert_eq!(format_playtime(127_914), "35ч 31м");
    assert_eq!(format_playtime(90), "1м");
    assert_eq!(format_playtime(45), "45с");
}

#[test]
fn ping_thresholds_follow_ping_color() {
    assert_eq!(ping_color(Some(79)), crate::theme::emerald());
    assert_eq!(ping_color(Some(110)), crate::theme::amber());
    assert_eq!(ping_color(Some(250)), crate::theme::danger());
}

#[test]
fn loader_kind_is_capitalized() {
    assert_eq!(loader_label("fabric"), "Fabric");
    assert_eq!(loader_label("neoforge"), "NeoForge");
    assert_eq!(build_caption("26.2", "fabric", "0.20.1"), "Minecraft 26.2 · Fabric 0.20.1");
    assert_eq!(build_caption("1.21.1", "neoforge", ""), "Minecraft 1.21.1 · NeoForge");
}

#[test]
fn unknown_data_is_shown_as_dash_not_invented() {
    let down = CoreState { link: LinkStatus::Down("Ядро недоступно".into()), ..CoreState::default() };
    let profile = Profile::from_core(&down);
    assert_eq!(profile.username, "Нет связи с ядром");
    assert_eq!(profile.playtime_label, DASH);
    assert_eq!(profile.total_mods, None);
    assert_eq!(profile.server_status(), DASH);
    assert_eq!(profile.warnings, vec!["Ядро недоступно".to_string()]);
}

#[test]
fn session_comes_from_core() {
    let state = CoreState {
        link: LinkStatus::Up,
        session: Some(Session {
            authenticated: true,
            username: "player".into(),
            profile_id: "a9de8c42-0000-0000-0000-0000000081cf".into(),
            banned: false,
        }),
        playtime_seconds: Some(127_914),
        ..CoreState::default()
    };
    let profile = Profile::from_core(&state);
    assert_eq!(profile.username, "player");
    assert_eq!(profile.short_id, "a9de8c42…81cf");
    assert_eq!(profile.playtime_label, "35ч 31м");
}
