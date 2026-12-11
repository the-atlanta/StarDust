use super::*;

#[test]
fn customization_parses_backend_shape() {
    let json = r##"{"availableBadges":[{"id":3,"emoji":"*","label":"Star","color":"#fff"}],
        "availableGradients":[{"id":1,"label":"Dusk","colorStart":"#000","colorEnd":"#fff"}],
        "activeBadgeId":3,"activeGradientId":null}"##;
    let style: Customization = serde_json::from_str(json).unwrap();
    assert_eq!(style.available_badges[0].id, 3);
    assert_eq!(style.available_gradients[0].color_end, "#fff");
    assert_eq!(style.active_badge_id, Some(3));
    assert_eq!(style.active_gradient_id, None);
}

#[test]
fn last_joined_at_parses_stats_shape() {
    let joined = serde_json::json!({"playtimeSeconds": 3723, "lastJoinedAt": "2026-12-08T14:20:00+03:00"});
    assert_eq!(last_joined_at_of(&joined).as_deref(), Some("2026-12-08T14:20:00+03:00"));
    let never = serde_json::json!({"playtimeSeconds": 0, "lastJoinedAt": null});
    assert_eq!(last_joined_at_of(&never), None);
    let absent = serde_json::json!({});
    assert_eq!(last_joined_at_of(&absent), None);
}
