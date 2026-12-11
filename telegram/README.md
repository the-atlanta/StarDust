# telegram/ - Telegram-сервис (Rust)

- Роль: доставка outbox-сообщений и документов, long-poll входящих команд,
  привязка Telegram к аккаунту, 2FA / passwordless / password reset,
  уведомления админам, callback-кнопки (`ok:`, `no:`, `ban1h:`).
- Стек: Rust, tokio, tracing. Токен бота - настройка в БД, не env.
- В old_source это был отдельный крейт `telegram-bot`; поведение и команды
  описаны в `docs/OLD_SOURCE_REVIEW.md`.

Сейчас: база - крейт собирается и логирует старт.
