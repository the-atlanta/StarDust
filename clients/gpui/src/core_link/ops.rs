//! Действия пользователя: запуск, установка, остановка, выход, моды.

use tonic::transport::Channel;
use tonic::{Status, Streaming};

use super::account::{self, AuthStart};
use super::poll::{error_text, instance, request};
use super::proto::{self, *};
use super::*;

pub(crate) async fn run(shared: &Shared, channel: &Channel, command: Command) {
    shared.update(|s| s.action_error = None);
    let result = match command {
        Command::Play => play(shared, channel).await,
        Command::Stop => stop(shared, channel).await,
        Command::Logout => auth_service_client::AuthServiceClient::new(channel.clone())
            .logout(request(Empty {}, 15))
            .await
            .map(|_| ()),
        Command::SetMod { id, enabled } => set_mod(shared, channel, id, enabled).await,
        Command::Login { username, password } => {
            account::sign_in(shared, channel, AuthStart::Login, username, password).await;
            Ok(())
        }
        Command::Register { username, password } => {
            account::sign_in(shared, channel, AuthStart::Register, username, password).await;
            Ok(())
        }
        Command::Passwordless { username } => {
            account::sign_in(shared, channel, AuthStart::Passwordless, username, String::new()).await;
            Ok(())
        }
        Command::SubmitCode { operation_id, code } => {
            account::submit_code(shared, channel, operation_id, code).await;
            Ok(())
        }
        Command::CancelAuth { operation_id } => {
            account::cancel(shared, channel, operation_id).await;
            Ok(())
        }
        Command::Account(action) => {
            super::profile::run(shared, channel, action).await;
            Ok(())
        }
        Command::SetAnimations(animations) => set_animations(shared, channel, animations).await,
        Command::SetMemory(mb) => set_memory(shared, channel, mb).await,
        Command::SetJavaProvider(provider) => {
            patch_settings(shared, channel, SettingsPatch { java_provider: Some(provider), ..SettingsPatch::default() }).await
        }
        Command::SetJavaCustomPath(path) => {
            patch_settings(shared, channel, SettingsPatch { java_custom_path: Some(path), ..SettingsPatch::default() }).await
        }
        Command::SetProxy(proxy) => {
            patch_settings(shared, channel, SettingsPatch { proxy_type: Some(proxy), ..SettingsPatch::default() }).await
        }
        Command::SwitchDesign { force } => switch_design(shared, channel, force).await,
        Command::Refresh => {
            super::poll::slow(shared, channel).await;
            Ok(())
        }
        Command::ResetSettings => reset_settings(shared, channel).await,
        Command::CheckUpdate => {
            check_update(shared, channel).await;
            Ok(())
        }
    };
    if let Err(status) = result {
        let text = error_text(&status);
        shared.update(|s| s.action_error = Some(text));
    }
}

async fn play(shared: &Shared, channel: &Channel) -> Result<(), Status> {
    let state = shared.snapshot();
    let key = instance(state.manifest.as_ref());
    if state.installed() {
        let mut client = minecraft_service_client::MinecraftServiceClient::new(channel.clone());
        let message = LaunchRequest {
            server_id: key.server_id,
            build_key: key.build_key,
            loader: key.loader,
            channel: key.channel,
        };
        let started = client.launch(request(message, 30)).await?.into_inner();
        let stream = client.subscribe_operation(subscribe(started)).await?.into_inner();
        follow(shared, stream, false).await
    } else {
        // Повторное нажатие во время установки второй синк не запускает.
        let mut busy = false;
        shared.update(|s| {
            busy = s.sync.is_some();
            s.sync.get_or_insert(Progress { phase: String::new(), fraction: 0. });
        });
        if busy {
            return Ok(());
        }
        let mut client = modpack_service_client::ModpackServiceClient::new(channel.clone());
        let message = SyncNowRequest {
            server_id: key.server_id,
            build_key: key.build_key,
            loader: key.loader,
            channel: key.channel,
        };
        let result = async {
            let started = client.sync_now(request(message, 30)).await?.into_inner();
            let stream = client.subscribe_operation(subscribe(started)).await?.into_inner();
            follow(shared, stream, true).await
        }
        .await;
        shared.update(|s| s.sync = None);
        result
    }
}

fn subscribe(started: OperationStarted) -> SubscribeOperationRequest {
    SubscribeOperationRequest { operation_id: started.operation_id, from_seq: 0 }
}

/// Дочитать операцию до конца; ход запуска виден и через GetGameState.
async fn follow(
    shared: &Shared,
    mut stream: Streaming<proto::OperationSnapshot>,
    sync: bool,
) -> Result<(), Status> {
    while let Some(snapshot) = stream.message().await? {
        if sync {
            let progress = Progress { phase: snapshot.phase.clone(), fraction: snapshot.progress as f32 };
            shared.update(|s| s.sync = Some(progress));
        }
        match snapshot.state.as_str() {
            "succeeded" | "cancelled" => return Ok(()),
            "failed" => {
                let code = snapshot.error.map(|e| e.code).unwrap_or(snapshot.phase);
                return Err(Status::unknown(code));
            }
            _ => {}
        }
    }
    Err(Status::unknown("поток операции оборвался"))
}

async fn stop(shared: &Shared, channel: &Channel) -> Result<(), Status> {
    let Some(operation_id) = shared.snapshot().game.operation_id else {
        return Ok(());
    };
    minecraft_service_client::MinecraftServiceClient::new(channel.clone())
        .cancel_launch(request(CancelLaunchRequest { operation_id }, 15))
        .await
        .map(|_| ())
}

async fn set_mod(shared: &Shared, channel: &Channel, id: String, enabled: bool) -> Result<(), Status> {
    let key = instance(shared.snapshot().manifest.as_ref());
    let message = SetModEnabledRequest {
        server_id: key.server_id,
        build_key: key.build_key,
        loader: key.loader,
        mod_id: id.clone(),
        enabled,
    };
    modpack_service_client::ModpackServiceClient::new(channel.clone())
        .set_mod_enabled(request(message, 30))
        .await?;
    shared.update(|s| {
        if let Some(found) = s.mods.iter_mut().flatten().find(|m| m.id == id) {
            found.enabled = enabled;
        }
        if let Some(found) = s.content.iter_mut().flatten().find(|m| m.id == id) {
            found.enabled = enabled;
        }
    });
    Ok(())
}

/// Обратная смена дизайна: сначала фиксируем legacy_design=false в
/// настройках ядра (запись переживёт остановку этого процесса), затем
/// просим ядро остановить трекаемый лаунчер и запустить macOS-вариант.
/// Ответ может не прийти: ядро останавливает нас по ходу switch —
/// это успех по построению, а не ошибка.
async fn switch_design(_shared: &Shared, channel: &Channel, force: bool) -> Result<(), Status> {
    let mut settings = settings_service_client::SettingsServiceClient::new(channel.clone());
    let previous = settings
        .get_settings(request(Empty {}, 15))
        .await
        .map(|s| s.into_inner().legacy_design)
        .unwrap_or(true);
    let patch = |value| SettingsPatch { legacy_design: Some(value), ..SettingsPatch::default() };
    let _ = settings.update_settings(request(patch(false), 15)).await;
    let message = SwitchLauncherRequest {
        variant: native_variant() as i32,
        force,
    };
    let result = launcher_service_client::LauncherServiceClient::new(channel.clone())
        .switch_launcher(request(message, 15))
        .await;
    // Явный отказ ядра — выбор не состоялся, возвращаем настройку.
    // Обрыв связи не откатываем: это может быть наша же остановка.
    if let Err(status) = &result {
        if status.message().starts_with("launcher.") || status.code() == tonic::Code::Unimplemented {
            let _ = settings.update_settings(request(patch(previous), 15)).await;
        }
    }
    result.map(|_| ())
}

/// Нативный клиент этой системы.
fn native_variant() -> LauncherVariant {
    if cfg!(windows) {
        LauncherVariant::Winui
    } else {
        LauncherVariant::Macos
    }
}

/// Регистрация себя в супервизоре ядра при первом соединении: ядро
/// сверяет pid с allowlist-бинарём и только потом трекает нас для
/// switch. Ошибки игнорируем (старое ядро без LauncherService).
pub(crate) async fn register_self(channel: &Channel) {
    let message = RegisterLauncherRequest {
        pid: std::process::id() as i64,
        variant: LauncherVariant::Gpui as i32,
    };
    let _ = launcher_service_client::LauncherServiceClient::new(channel.clone())
        .register_launcher(request(message, 5))
        .await;
}

/// Память для Minecraft: поле `memory_mb` настроек ядра (0 — решает
/// пресет; явное значение перекрывает пресет при запуске).
async fn set_memory(shared: &Shared, channel: &Channel, mb: u32) -> Result<(), Status> {
    let patch = SettingsPatch { memory_mb: Some(mb), ..SettingsPatch::default() };
    patch_settings(shared, channel, patch).await?;
    shared.update(|s| s.memory_mb_setting = mb);
    Ok(())
}

/// Общая заплата настроек: ответ ядра целиком обновляет снимок полей.
async fn patch_settings(shared: &Shared, channel: &Channel, patch: SettingsPatch) -> Result<(), Status> {
    let settings = settings_service_client::SettingsServiceClient::new(channel.clone())
        .update_settings(request(patch, 15))
        .await?
        .into_inner();
    apply_settings(shared, settings);
    Ok(())
}

fn apply_settings(shared: &Shared, settings: proto::Settings) {
    shared.update(|s| {
        s.animations = Some(settings.animations);
        s.jvm_preset = Some(settings.jvm_preset);
        s.jvm_custom_args = settings.jvm_custom_args;
        s.memory_mb_setting = settings.memory_mb;
        s.java_provider = Some(settings.java_provider);
        s.java_custom_path = settings.java_custom_path;
        s.proxy_type = Some(settings.proxy_type);
    });
}

async fn reset_settings(shared: &Shared, channel: &Channel) -> Result<(), Status> {
    let settings = settings_service_client::SettingsServiceClient::new(channel.clone())
        .reset_settings(request(Empty {}, 15))
        .await?
        .into_inner();
    apply_settings(shared, settings);
    Ok(())
}

/// Ставить обновление отсюда не предлагаем: ядро обновляет только себя и
/// само не перезапускается.
async fn check_update(shared: &Shared, channel: &Channel) {
    shared.update(|s| s.update_check = Some(UpdateCheck::Checking));
    let answer = update_service_client::UpdateServiceClient::new(channel.clone())
        .check_update(request(Empty {}, 30))
        .await;
    let result = match answer.map(|r| r.into_inner().update) {
        Ok(Some(update)) => UpdateCheck::Available(update.version),
        Ok(None) => UpdateCheck::Latest,
        Err(status) if status.message().contains("update.legacy_unsupported") => {
            UpdateCheck::Failed("сервер пока не поддерживает проверку обновлений".into())
        }
        Err(status) => UpdateCheck::Failed(error_text(&status)),
    };
    shared.update(|s| s.update_check = Some(result));
}

async fn set_animations(shared: &Shared, channel: &Channel, animations: bool) -> Result<(), Status> {
    let patch = SettingsPatch { animations: Some(animations), ..SettingsPatch::default() };
    let settings = settings_service_client::SettingsServiceClient::new(channel.clone())
        .update_settings(request(patch, 15))
        .await?
        .into_inner();
    shared.update(|s| s.animations = Some(settings.animations));
    Ok(())
}
