use std::sync::Arc;

use super::*;
use crate::backend::AllowlistPolicy;
use crate::ports::fake::{FakeDnsResolver, FakeHttpClient};

fn stats(fake: FakeHttpClient) -> SiteStats {
    let backend = Arc::new(BackendClient::new(
        Arc::new(fake),
        AllowlistPolicy { allowed_hosts: vec![], allow_private_dev: true },
        Arc::new(FakeDnsResolver::new()),
    ));
    SiteStats::new(backend, "http://127.0.0.1:8080".to_string())
}

#[tokio::test]
async fn parses_boards_caches_them_and_checks_avatar_names() {
    let fake = FakeHttpClient::new();
    fake.add_route_sequence(
        "GET",
        "http://127.0.0.1:8080/admin/public/leaderboards",
        vec![(
            200,
            vec![],
            vec![br#"{"playtime":[{"rank":1,"username":"a","value":3600}],"blocksMined":[]}"#.to_vec()],
        )],
    );
    let site = stats(fake);
    let (boards, stale) = site.leaderboards().await.unwrap();
    assert_eq!(boards.playtime[0].value, 3600);
    assert!(boards.deaths.is_empty() && !stale);
    assert_eq!(site.leaderboards().await.unwrap().0, boards);
    assert_eq!(site.avatar("../etc").await.unwrap_err().code, "stats.invalid_username");
}
