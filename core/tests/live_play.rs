//! Живой сквозной прогон против уже запущенного ядра и настоящего сервера:
//! регистрация тестового аккаунта -> Play -> игра запущена -> стоп.
//! Только вручную, на ядре с ОТДЕЛЬНЫМ data dir:
//! `STARDUST_LIVE_ADDR=http://127.0.0.1:47961 cargo test --test live_play -- --ignored --nocapture`

use std::time::{Duration, Instant};

use stardust_core::proto::auth_service_client::AuthServiceClient;
use stardust_core::proto::minecraft_service_client::MinecraftServiceClient;
use stardust_core::proto::modpack_service_client::ModpackServiceClient;
use stardust_core::proto::{
    CredentialsRequest, Empty, GetInstanceRequest, LaunchRequest, SubscribeOperationRequest,
};

#[tokio::test]
#[ignore = "нужны живое ядро и сервер"]
async fn register_and_play() {
    let addr = std::env::var("STARDUST_LIVE_ADDR").expect("STARDUST_LIVE_ADDR");
    let mut auth = AuthServiceClient::connect(addr.clone()).await.unwrap();
    let session = auth.get_session(Empty {}).await.unwrap().into_inner();
    if !session.authenticated {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let username = format!("lt_{}", nanos / 1_000_000 % 100_000_000);
        // Пароль одноразовый, нигде не печатается и не сохраняется.
        let password = format!("Pw-{:x}", nanos.wrapping_mul(0x9E37_79B9_7F4A_7C15));
        println!("register {username}");
        let op = auth
            .register(CredentialsRequest { username, password })
            .await
            .unwrap()
            .into_inner();
        let request = SubscribeOperationRequest { operation_id: op.operation_id, from_seq: 0 };
        let mut stream = auth.subscribe_operation(request).await.unwrap().into_inner();
        while let Some(snap) = stream.message().await.unwrap() {
            if snap.state != "running" {
                assert_eq!(snap.state, "succeeded", "{:?}", snap.error);
                break;
            }
        }
    }

    let mut modpack = ModpackServiceClient::connect(addr.clone()).await.unwrap();
    let state = modpack
        .get_manifest_state(GetInstanceRequest {
            server_id: "stardust".to_string(),
            build_key: "main".to_string(),
            loader: "neoforge".to_string(),
            channel: "stable".to_string(),
        })
        .await
        .expect("manifest")
        .into_inner();
    println!("build {} {} {}", state.build_key, state.loader, state.mc_version);

    let mut game = MinecraftServiceClient::connect(addr).await.unwrap();
    let request = LaunchRequest {
        server_id: state.server_id,
        build_key: state.build_key,
        loader: state.loader,
        channel: state.channel,
    };
    game.launch(request).await.expect("launch");
    let (started, mut last, mut running_since) = (Instant::now(), String::new(), None);
    loop {
        let now = game.get_game_state(Empty {}).await.unwrap().into_inner();
        let line = format!("{} {} {:.0}%", now.state, now.phase, now.progress * 100.0);
        if line != last {
            println!("{:>4}s {line}", started.elapsed().as_secs());
            last = line;
        }
        match now.state.as_str() {
            "running" => {
                let since = *running_since.get_or_insert_with(Instant::now);
                if since.elapsed() > Duration::from_secs(90) {
                    println!("pid {} жив 90 с", now.pid);
                    return;
                }
            }
            "failed" | "crashed" | "exited_normal" | "cancelled" => {
                panic!("игра не держится: {} {:?}", now.state, now.error);
            }
            _ => {}
        }
        assert!(started.elapsed() < Duration::from_secs(1500), "слишком долго");
        tokio::time::sleep(Duration::from_secs(1)).await;
    }
}
