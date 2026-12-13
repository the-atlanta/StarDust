//! 2FA: код из бота и привязка Telegram на legacy-адаптере.

use super::tests::{hdr, legacy_harness, wait_finished};
use crate::ports::fake::FakeHttpClient;

const BASE: &str = "http://127.0.0.1:8080";

#[tokio::test]
async fn code_finishes_two_factor_login_and_link_needs_session() {
    let fake = FakeHttpClient::new();
    let route = |method: &str, path: &str, status: u16, body: &str| {
        fake.add_route(method, &format!("{BASE}{path}"), status, hdr(), vec![body.as_bytes().to_vec()]);
    };
    // FakeHttpClient матчит по префиксу: длинные маршруты первыми.
    route("POST", "/api/login/2fa/status", 200, r#"{"status":"pending"}"#);
    route("POST", "/api/login/2fa", 200, r#"{"profile":{"id":"u9","name":"Steve","ban":null},"token":"TOK"}"#);
    route("POST", "/api/login", 200, r#"{"status":"two_factor_required","challenge":"c1"}"#);
    route("POST", "/api/account/telegram/start", 200, r#"{"code":"ABCD2345","botUsername":"bot"}"#);
    route("GET", "/api/account", 200, r#"{"telegramLinked":true}"#);
    let h = legacy_harness(fake);

    assert_eq!(h.actor.telegram_link_start().await.unwrap_err().code, "auth.no_session");

    let op = h.actor.login("Steve".to_string(), "password123".to_string()).await.unwrap();
    // The code is accepted only once the flow is waiting for it.
    for _ in 0..400 {
        match h.actor.submit_code(&op, "123456").await {
            Err(err) if err.code == "auth.operation_not_found" => {
                tokio::time::sleep(std::time::Duration::from_millis(5)).await;
            }
            other => {
                other.unwrap();
                break;
            }
        }
    }
    assert_eq!(h.actor.submit_code(&op, "12ab").await.unwrap_err().code, "auth.invalid_code");
    assert_eq!(wait_finished(&h.registry, &op).await.state, "succeeded");
    assert_eq!(h.actor.access_token("launcher").await.unwrap(), Some("TOK".to_string()));

    assert_eq!(h.actor.telegram_link_start().await.unwrap().code, "ABCD2345");
    assert!(h.actor.telegram_linked().await.unwrap());
}

#[tokio::test]
async fn passwordless_code_finishes_login() {
    // Вход без пароля: бот шлёт и кнопку, и код-фолбэк. Код должен
    // приниматься так же, как в 2FA после входа по паролю (п.42 плана):
    // раньше await_code ставился только для FlowKind::Login, и
    // submit_code всегда отвечал auth.operation_not_found.
    let fake = FakeHttpClient::new();
    let route = |method: &str, path: &str, status: u16, body: &str| {
        fake.add_route(method, &format!("{BASE}{path}"), status, hdr(), vec![body.as_bytes().to_vec()]);
    };
    // Status-маршрут регистрируем первым: FakeHttpClient матчит по префиксу.
    route("POST", "/api/login/passwordless/status", 200, r#"{"status":"pending"}"#);
    route(
        "POST",
        "/api/login/passwordless",
        200,
        r#"{"status":"two_factor_required","challenge":"pw1","hint":"Подтвердите вход"}"#,
    );
    route("POST", "/api/login/2fa", 200, r#"{"profile":{"id":"u9","name":"LegacySteve","ban":null},"token":"TOK"}"#);
    let h = legacy_harness(fake);

    let op = h.actor.start_passwordless("LegacySteve".to_string()).await.unwrap();
    let mut submitted = false;
    for _ in 0..400 {
        match h.actor.submit_code(&op, "123456").await {
            Err(err) if err.code == "auth.operation_not_found" => {
                tokio::time::sleep(std::time::Duration::from_millis(5)).await;
            }
            other => {
                other.unwrap();
                submitted = true;
                break;
            }
        }
    }
    assert!(submitted, "passwordless code was never accepted: auth.operation_not_found");
    assert_eq!(wait_finished(&h.registry, &op).await.state, "succeeded");
    assert_eq!(h.actor.access_token("launcher").await.unwrap(), Some("TOK".to_string()));
}
