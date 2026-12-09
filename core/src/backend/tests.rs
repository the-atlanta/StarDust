use super::*;
use crate::ports::fake::{FakeDnsResolver, FakeHttpClient};
use crate::ports::http::collect_limited;
use std::net::IpAddr;

fn expect_err<T>(result: Result<T>) -> DomainError {
    match result {
        Ok(_) => panic!("ожидалась ошибка, а не успешный ответ"),
        Err(err) => err,
    }
}

fn get(url: &str) -> HttpRequest {
    HttpRequest {
        method: "GET".to_string(),
        url: url.to_string(),
        headers: vec![],
        body: None,
    }
}

fn setup(dev: bool) -> (FakeHttpClient, BackendClient) {
    let fake = FakeHttpClient::new();
    let resolver = FakeDnsResolver::new();
    resolver.add("allowed.example", vec!["93.184.216.34".parse::<IpAddr>().unwrap()]);
    let backend = BackendClient::new(
        Arc::new(fake.clone()),
        AllowlistPolicy {
            allowed_hosts: vec!["allowed.example".to_string()],
            allow_private_dev: dev,
        },
        Arc::new(resolver),
    );
    (fake, backend)
}

#[tokio::test]
async fn redirect_to_private_ip_is_blocked_at_hop() {
    let (fake, backend) = setup(false);
    fake.add_route(
        "GET",
        "https://allowed.example/start",
        302,
        vec![(
            "location".to_string(),
            "http://169.254.169.254/x".to_string(),
        )],
        vec![],
    );
    let err = expect_err(
        backend.execute(get("https://allowed.example/start")).await,
    );
    assert_eq!(err.kind, ErrorKind::NetworkPermanent);
    assert_eq!(err.code, "net.private_address");
    assert_eq!(
        fake.requests().len(),
        1,
        "второй запрос (на private IP) не должен уйти"
    );
}

#[tokio::test]
async fn redirect_to_loopback_blocked_unless_dev_override() {
    // Без dev-override: loopback-редирект заблокирован на DNS-проверке.
    let (fake, backend) = setup(false);
    fake.add_route(
        "GET",
        "https://allowed.example/start",
        302,
        vec![(
            "location".to_string(),
            "https://127.0.0.1:8080/x".to_string(),
        )],
        vec![],
    );
    let err = expect_err(
        backend.execute(get("https://allowed.example/start")).await,
    );
    assert_eq!(err.code, "net.private_address");
    assert_eq!(fake.requests().len(), 1);

    // С dev-override: тот же редирект доходит до 200.
    let (fake, backend) = setup(true);
    fake.add_route(
        "GET",
        "https://allowed.example/start",
        302,
        vec![(
            "location".to_string(),
            "http://127.0.0.1:8080/x".to_string(),
        )],
        vec![],
    );
    fake.add_route(
        "GET",
        "http://127.0.0.1:8080/x",
        200,
        vec![],
        vec![b"ok".to_vec()],
    );
    let resp = backend
        .execute(get("https://allowed.example/start"))
        .await
        .unwrap();
    assert_eq!(resp.status, 200);
    assert_eq!(fake.requests().len(), 2);
}

#[tokio::test]
async fn redirect_chain_over_5_hops_is_permanent_error() {
    let (fake, backend) = setup(false);
    fake.add_route(
        "GET",
        "https://allowed.example/loop",
        302,
        vec![(
            "location".to_string(),
            "https://allowed.example/loop".to_string(),
        )],
        vec![],
    );
    let err = expect_err(
        backend.execute(get("https://allowed.example/loop")).await,
    );
    assert_eq!(err.kind, ErrorKind::NetworkPermanent);
    assert_eq!(err.code, "net.too_many_redirects");
    assert_eq!(fake.requests().len(), 6, "начальный запрос + 5 редиректов");
}

#[tokio::test]
async fn http_url_rejected_outside_dev() {
    let (_fake, backend) = setup(false);
    let err = expect_err(backend.execute(get("http://allowed.example/x")).await);
    assert_eq!(err.kind, ErrorKind::InvalidInput);
    assert_eq!(err.code, "net.invalid_url");
}

#[tokio::test]
async fn body_over_limit_aborts_stream() {
    let (fake, backend) = setup(false);
    let chunks: Vec<Vec<u8>> = (0..10).map(|_| vec![b'x'; 100]).collect();
    fake.add_route("GET", "https://allowed.example/big", 200, vec![], chunks);
    let resp = backend
        .execute(get("https://allowed.example/big"))
        .await
        .unwrap();
    let err = collect_limited(resp, 250).await.unwrap_err();
    assert_eq!(err.code, "http.body_too_large");
    assert_eq!(fake.chunks_read(), 3, "чтение должно остановиться на 3-м чанке");
}
