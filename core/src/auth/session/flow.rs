use super::*;

pub(super) async fn execute_flow(
    inner: Arc<SessionInner>,
    op_id: String,
    flow: FlowKind,
    username: String,
    password: Option<String>,
) {
    let device_id = match inner.device_id().await {
        Ok(id) => id,
        Err(err) => {
            inner.finish_failed(&op_id, err, "auth.failed");
            return;
        }
    };
    let start_result = match flow {
        FlowKind::Login => {
            inner
                .api
                .login(&username, password.as_deref().unwrap_or(""), &device_id)
                .await
        }
        FlowKind::Register => {
            inner
                .api
                .register(&username, password.as_deref().unwrap_or(""), &device_id)
                .await
        }
        FlowKind::Passwordless => inner.api.start_passwordless(&username, &device_id).await,
        FlowKind::PasswordReset => inner.api.start_password_reset(&username, &device_id).await,
    };
    let challenge = match start_result {
        Ok(challenge) => challenge,
        Err(err) => {
            inner.finish_failed(&op_id, err, "auth.failed");
            return;
        }
    };
    if !challenge.challenge_id.is_empty() {
        inner
            .challenges
            .lock()
            .expect("SessionActor challenges mutex отравлен")
            .insert(challenge.challenge_id.clone(), challenge.purpose.clone());
    }
    let is_reset = flow == FlowKind::PasswordReset;
    if !is_reset {
        if let Some(tokens) = &challenge.tokens {
            if inner.cancelled(&op_id) {
                inner.finish_cancelled(&op_id);
                return;
            }
            match inner.store_tokens(tokens).await {
                Ok(()) => {
                    inner.log(LogLevelDomain::Info, "auth: login succeeded".to_string());
                    inner.spawn_drain_after_login();
                    inner.finish_succeeded(&op_id);
                }
                Err(err) => inner.finish_failed(&op_id, err, "auth.failed"),
            }
            return;
        }
    }
    if challenge.challenge_id.is_empty() {
        inner.finish_failed(
            &op_id,
            DomainError::new(ErrorKind::IntegrityMismatch, "auth.challenge_missing_id", false),
            "auth.failed",
        );
        return;
    }
    // Код из бота принимают все входные флоу (login 2FA, passwordless,
    // register с challenge); сброс — через ConfirmPasswordReset, не сюда.
    if !is_reset {
        inner.await_code(&op_id, &challenge.challenge_id);
    }
    inner.set_phase(&op_id, "auth.awaiting_telegram", 0.2);
    inner.registry.set_hint(&op_id, challenge.hint.clone());
    if is_reset {
        // Клиент завершит сброс вызовом ConfirmPasswordReset с этим id
        // (бэкенд вернул его в поле challenge ответа на старт сброса).
        inner
            .registry
            .set_challenge_id(&op_id, challenge.challenge_id.clone());
    }
    let expected = match flow {
        FlowKind::Passwordless => ExpectedPurpose::Passwordless,
        FlowKind::PasswordReset => ExpectedPurpose::Reset,
        _ => ExpectedPurpose::Login,
    };
    match inner.poll_challenge(&op_id, &challenge, expected).await {
        Ok(PollOutcome::Approved(tokens)) => {
            if is_reset {
                // Подтверждение сброса не создаёт сессию.
                inner.finish_succeeded(&op_id);
                return;
            }
            if inner.cancelled(&op_id) {
                inner.finish_cancelled(&op_id);
                return;
            }
            match inner.store_tokens(&tokens).await {
                Ok(()) => {
                    inner.log(LogLevelDomain::Info, "auth: login succeeded".to_string());
                    inner.spawn_drain_after_login();
                    inner.finish_succeeded(&op_id);
                }
                Err(err) => inner.finish_failed(&op_id, err, "auth.failed"),
            }
        }
        Ok(PollOutcome::ApprovedNoTokens) => {
            if is_reset {
                inner.finish_succeeded(&op_id);
            } else {
                inner.finish_failed(
                    &op_id,
                    DomainError::new(ErrorKind::IntegrityMismatch, "auth.challenge_no_tokens", false),
                    "auth.failed",
                );
            }
        }
        Ok(PollOutcome::Denied) => inner.finish_failed(
            &op_id,
            DomainError::new(ErrorKind::Unauthorized, "auth.denied", false),
            "auth.denied",
        ),
        Ok(PollOutcome::Expired) => inner.finish_failed(
            &op_id,
            DomainError::new(ErrorKind::InvalidInput, "auth.challenge_expired", true),
            "auth.expired",
        ),
        Ok(PollOutcome::Cancelled) => inner.finish_cancelled(&op_id),
        Err(err) => inner.finish_failed(&op_id, err, "auth.failed"),
    }
}
