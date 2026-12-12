//! Действия с аккаунтом: ник, пароль, Telegram, удаление, скин.

use tonic::transport::Channel;
use tonic::Status;

use super::account::readable;
use super::poll::{error_text, request};
use super::proto::{self, *};
use super::*;

#[derive(Clone, Debug, PartialEq)]
pub enum AccountAction {
    Rename(String),
    Password { current: String, new: String },
    Unlink(String),
    Delete(String),
    LinkTelegram,
    UploadSkin { png: Vec<u8>, slim: bool },
    ImportSkin { source: String, keep_synced: bool },
    NameStyle { badge: Option<i32>, gradient: Option<i32> },
}

#[derive(Clone, PartialEq, Debug)]
pub struct Badge {
    pub id: i32,
    pub emoji: String,
    pub label: String,
    /// "#rrggbb"
    pub color: String,
}

#[derive(Clone, PartialEq, Debug)]
pub struct Gradient {
    pub id: i32,
    pub label: String,
    pub start: String,
    pub end: String,
}

#[derive(Clone, Default, PartialEq, Debug)]
pub struct AccountState {
    pub is_admin: Option<bool>,
    pub uuid: String,
    pub busy: bool,
    /// Итог последнего действия: (раздел, успех, текст).
    pub note: Option<(Section, bool, String)>,
    /// (код, ссылка на бота) для привязки Telegram.
    pub tg_link: Option<(String, String)>,
    pub badges: Vec<Badge>,
    pub gradients: Vec<Gradient>,
    pub badge: Option<i32>,
    pub gradient: Option<i32>,
    pub playtime_secs: Option<u64>,
    pub last_joined_at: Option<String>,
}

impl AccountState {
    pub fn badge_by(&self, id: Option<i32>) -> Option<&Badge> {
        self.badges.iter().find(|b| Some(b.id) == id)
    }

    pub fn gradient_by(&self, id: Option<i32>) -> Option<&Gradient> {
        self.gradients.iter().find(|g| Some(g.id) == id)
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Section {
    Name,
    Password,
    Telegram,
    Delete,
    Skin,
    Nick,
}

pub(crate) async fn poll(shared: &Shared, channel: &Channel) {
    let mut client = account_service_client::AccountServiceClient::new(channel.clone())
        .max_decoding_message_size(8 << 20);
    if let Ok(value) = client.get_profile(request(Empty {}, 10)).await {
        let profile = value.into_inner();
        shared.update(|s| {
            s.account.is_admin = Some(profile.is_admin);
            s.account.playtime_secs = profile.playtime_secs.and_then(|v| u64::try_from(v).ok());
            s.account.last_joined_at = profile.last_joined_at;
            s.account.uuid = profile.uuid;
            s.account.badge = profile.active_badge_id;
            s.account.gradient = profile.active_gradient_id;
            s.account.badges = profile
                .badges
                .into_iter()
                .map(|b| Badge { id: b.id, emoji: b.emoji, label: b.label, color: b.color })
                .collect();
            s.account.gradients = profile
                .gradients
                .into_iter()
                .map(|g| Gradient { id: g.id, label: g.label, start: g.color_start, end: g.color_end })
                .collect();
            if profile.telegram_linked {
                s.account.tg_link = None;
            }
        });
    }
}

pub(crate) async fn run(shared: &Shared, channel: &Channel, action: AccountAction) {
    use AccountAction as A;
    let (section, done) = match &action {
        A::Rename(_) => (Section::Name, "Ник обновлён"),
        A::Password { .. } => (Section::Password, "Пароль изменён"),
        A::Unlink(_) => (Section::Telegram, "Telegram отвязан"),
        A::LinkTelegram => (Section::Telegram, ""),
        A::Delete(_) => (Section::Delete, "Аккаунт удалён"),
        A::UploadSkin { .. } => (Section::Skin, "Скин сохранён"),
        A::ImportSkin { .. } => (Section::Skin, "Скин импортирован"),
        A::NameStyle { .. } => (Section::Nick, "Сохранено"),
    };
    shared.update(|s| {
        s.account.busy = true;
        s.account.note = None;
    });
    let result = perform(shared, channel, action).await;
    shared.update(|s| {
        s.account.busy = false;
        s.account.note = match result {
            Ok(()) if done.is_empty() => None,
            Ok(()) => Some((section, true, done.to_string())),
            Err(status) => Some((section, false, readable(&error_text(&status)))),
        };
    });
}

async fn perform(shared: &Shared, channel: &Channel, action: AccountAction) -> Result<(), Status> {
    let mut client = account_service_client::AccountServiceClient::new(channel.clone())
        .max_decoding_message_size(8 << 20);
    match action {
        AccountAction::Rename(new_username) => {
            client.change_username(request(ChangeUsernameRequest { new_username }, 30)).await?;
        }
        AccountAction::Password { current, new } => {
            let message = ChangePasswordRequest { current_password: current, new_password: new };
            client.change_password(request(message, 30)).await?;
        }
        AccountAction::Unlink(password) => {
            client.unlink_telegram(request(PasswordRequest { password }, 30)).await?;
            shared.update(|s| s.telegram_linked = Some(false));
        }
        AccountAction::Delete(password) => {
            client.delete_account(request(PasswordRequest { password }, 30)).await?;
        }
        AccountAction::LinkTelegram => {
            let mut auth = auth_service_client::AuthServiceClient::new(channel.clone());
            let link = auth.start_telegram_link(request(Empty {}, 30)).await?.into_inner();
            shared.update(|s| s.account.tg_link = Some((link.code, link.deep_link)));
        }
        AccountAction::UploadSkin { png, slim } => {
            let model = if slim { SkinModel::Slim } else { SkinModel::Classic };
            let message = UploadSkinRequest { png, model: model.into() };
            client.upload_skin(request(message, 60)).await?;
            // Следующий опрос заберёт новый скин.
            shared.update(|s| s.skin = None);
        }
        AccountAction::ImportSkin { source, keep_synced } => {
            client.import_skin(request(ImportSkinRequest { source, keep_synced }, 60)).await?;
            shared.update(|s| s.skin = None);
        }
        AccountAction::NameStyle { badge, gradient } => {
            let message = SetNameStyleRequest { badge_id: badge, gradient_id: gradient };
            client.set_name_style(request(message, 30)).await?;
        }
    }
    Ok(())
}
