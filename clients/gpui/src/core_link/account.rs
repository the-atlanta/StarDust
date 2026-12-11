//! Вход, регистрация, действия с аккаунтом и настройки.

use tonic::transport::Channel;
use tonic::{Status, Streaming};

use super::poll::{error_text, request};
use super::proto::{self, *};
use super::*;

/// Ход входа: что показывать на экране входа.
#[derive(Clone, Default, PartialEq, Debug)]
pub struct AuthFlow {
    pub busy: bool,
    pub error: Option<String>,
    /// Операция ждёт подтверждения в Telegram.
    pub waiting: Option<String>,
    pub hint: Option<String>,
}

pub(crate) enum AuthStart {
    Login,
    Register,
    Passwordless,
}

fn auth(channel: &Channel) -> auth_service_client::AuthServiceClient<Channel> {
    auth_service_client::AuthServiceClient::new(channel.clone())
}

pub(crate) async fn sign_in(shared: &Shared, channel: &Channel, kind: AuthStart, username: String, password: String) {
    shared.update(|s| s.auth = AuthFlow { busy: true, ..AuthFlow::default() });
    let result = async {
        let mut client = auth(channel);
        let started = match kind {
            AuthStart::Login => client.login(request(CredentialsRequest { username, password }, 30)).await?,
            AuthStart::Register => client.register(request(CredentialsRequest { username, password }, 30)).await?,
            AuthStart::Passwordless => client.start_passwordless(request(PasswordlessRequest { username }, 30)).await?,
        }
        .into_inner();
        let message = SubscribeOperationRequest { operation_id: started.operation_id, from_seq: 0 };
        let stream = client.subscribe_operation(tonic::Request::new(message)).await?.into_inner();
        follow(shared, stream).await
    }
    .await;
    shared.update(|s| {
        s.auth = AuthFlow { error: result.err().map(|e| readable(&error_text(&e))), ..AuthFlow::default() };
    });
}

async fn follow(shared: &Shared, mut stream: Streaming<proto::OperationSnapshot>) -> Result<(), Status> {
    while let Some(snapshot) = stream.message().await? {
        if snapshot.phase == "auth.awaiting_telegram" || snapshot.phase == "auth.awaiting_code" {
            shared.update(|s| {
                s.auth.waiting = Some(snapshot.operation_id.clone());
                s.auth.hint = snapshot.hint.clone();
            });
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

pub(crate) async fn submit_code(shared: &Shared, channel: &Channel, operation_id: String, code: String) {
    let message = SubmitCodeRequest { operation_id, code };
    if let Err(status) = auth(channel).submit_code(request(message, 30)).await {
        shared.update(|s| s.auth.error = Some(readable(&error_text(&status))));
    }
}

pub(crate) async fn cancel(shared: &Shared, channel: &Channel, operation_id: String) {
    let message = CancelOperationRequest { operation_id };
    if let Err(status) = auth(channel).cancel_operation(request(message, 15)).await {
        shared.update(|s| s.auth.error = Some(readable(&error_text(&status))));
    }
}

/// Код ошибки ядра -> текст для человека; незнакомый показываем как есть.
pub(crate) fn readable(code: &str) -> String {
    let known = match code {
        "auth.invalid_credentials" | "backend.unauthorized" => "Неверный логин или пароль",
        "auth.invalid_username" => "Недопустимый логин",
        "auth.invalid_password" => "Недопустимый пароль",
        "auth.challenge_expired" => "Срок подтверждения истёк, попробуйте снова",
        "auth.challenge_denied" => "Запрос отклонён в Telegram",
        _ => return code.to_string(),
    };
    known.to_string()
}
