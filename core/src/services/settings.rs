//! Тонкий proto-адаптер настроек: вся сериализация мутаций — в
//! `SettingsActor` (гонки load→patch→save прототипа больше нет).

use std::sync::Arc;

use tonic::{Request, Response, Status};

use crate::proto::settings_service_server::SettingsService;
use crate::proto::{Empty, Settings as SettingsProto, SettingsPatch};
use crate::services::error_map::domain_to_status;
use crate::settings::{Settings, SettingsActor, SettingsPatchDomain};

#[derive(Clone)]
pub struct SettingsServiceImpl {
    actor: Arc<SettingsActor>,
}

impl SettingsServiceImpl {
    pub fn new(actor: Arc<SettingsActor>) -> Self {
        Self { actor }
    }
}

impl From<Settings> for SettingsProto {
    fn from(settings: Settings) -> Self {
        Self {
            dynamic_color: settings.dynamic_color,
            legacy_design: settings.legacy_design,
            animations: settings.animations,
            download_concurrency: settings.download_concurrency,
            preload_disabled_mods: settings.preload_disabled_mods,
            jvm_collector: settings.jvm_collector,
            jvm_preset: settings.jvm_preset,
            jvm_custom_args: settings.jvm_custom_args,
            update_channel: settings.update_channel,
            memory_mb: settings.memory_mb,
            java_provider: settings.java_provider,
            java_custom_path: settings.java_custom_path,
            proxy_type: settings.proxy_type,
        }
    }
}

fn to_domain_patch(patch: SettingsPatch) -> SettingsPatchDomain {
    SettingsPatchDomain {
        dynamic_color: patch.dynamic_color,
        legacy_design: patch.legacy_design,
        animations: patch.animations,
        download_concurrency: patch.download_concurrency,
        preload_disabled_mods: patch.preload_disabled_mods,
        jvm_collector: patch.jvm_collector,
        jvm_preset: patch.jvm_preset,
        update_channel: patch.update_channel,
        jvm_custom_args: if patch.jvm_custom_args.is_empty() {
            None
        } else {
            Some(patch.jvm_custom_args)
        },
        // В proto Settings поля карты пока нет — только конфиг ядра.
        map_url: None,
        memory_mb: patch.memory_mb,
        java_provider: patch.java_provider,
        // Пустая строка в патче = очистить сохранённый путь.
        java_custom_path: patch.java_custom_path.map(|path| {
            if path.is_empty() {
                None
            } else {
                Some(path)
            }
        }),
        proxy_type: patch.proxy_type,
    }
}

/// Заплата «всё по умолчанию». `map_url` и `legacy_design` не входят:
/// это не пользовательская настройка игры, а выбор сервера и дизайна.
fn defaults_patch() -> SettingsPatchDomain {
    let defaults = Settings::default();
    SettingsPatchDomain {
        dynamic_color: Some(defaults.dynamic_color),
        animations: Some(defaults.animations),
        download_concurrency: Some(defaults.download_concurrency),
        preload_disabled_mods: Some(defaults.preload_disabled_mods),
        jvm_collector: Some(defaults.jvm_collector),
        jvm_preset: Some(defaults.jvm_preset),
        jvm_custom_args: Some(defaults.jvm_custom_args),
        update_channel: Some(defaults.update_channel),
        memory_mb: Some(defaults.memory_mb),
        java_provider: Some(defaults.java_provider),
        java_custom_path: Some(defaults.java_custom_path),
        proxy_type: Some(defaults.proxy_type),
        ..SettingsPatchDomain::default()
    }
}

#[tonic::async_trait]
impl SettingsService for SettingsServiceImpl {
    async fn reset_settings(
        &self,
        _request: Request<Empty>,
    ) -> Result<Response<SettingsProto>, Status> {
        let reset = self.actor.patch(defaults_patch()).await.map_err(domain_to_status)?;
        Ok(Response::new(reset.into()))
    }

    async fn get_settings(
        &self,
        _request: Request<Empty>,
    ) -> Result<Response<SettingsProto>, Status> {
        let settings = self.actor.get().await.map_err(domain_to_status)?;
        Ok(Response::new(settings.into()))
    }

    async fn update_settings(
        &self,
        request: Request<SettingsPatch>,
    ) -> Result<Response<SettingsProto>, Status> {
        let updated = self
            .actor
            .patch(to_domain_patch(request.into_inner()))
            .await
            .map_err(domain_to_status)?;
        Ok(Response::new(updated.into()))
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;
    use std::sync::Arc;

    use super::*;
    use crate::ports::fake::FakeFileSystem;
    use crate::ports::FileSystem;

    fn test_service() -> SettingsServiceImpl {
        let fs: Arc<dyn FileSystem> = Arc::new(FakeFileSystem::new());
        let actor = SettingsActor::spawn(fs, PathBuf::from("settings.json"));
        SettingsServiceImpl::new(Arc::new(actor))
    }

    #[tokio::test]
    async fn reset_returns_defaults_and_keeps_design_choice() {
        let service = test_service();
        let patch = SettingsPatch {
            memory_mb: Some(8192),
            java_custom_path: Some("C:/java/bin/java.exe".into()),
            jvm_custom_args: vec!["-Xss2m".into()],
            legacy_design: Some(true),
            ..Default::default()
        };
        service.update_settings(Request::new(patch)).await.unwrap();

        let reset = service.reset_settings(Request::new(Empty {})).await.unwrap().into_inner();

        assert_eq!(reset.memory_mb, 0);
        assert_eq!(reset.java_custom_path, None);
        assert!(reset.jvm_custom_args.is_empty());
        assert!(reset.legacy_design);
    }

    #[tokio::test]
    async fn update_persists_patch_and_get_returns_it() {
        let service = test_service();

        let before = service
            .get_settings(Request::new(Empty {}))
            .await
            .unwrap()
            .into_inner();
        assert!(!before.legacy_design);

        let patch = SettingsPatch {
            legacy_design: Some(true),
            ..Default::default()
        };
        let after = service
            .update_settings(Request::new(patch))
            .await
            .unwrap()
            .into_inner();
        assert!(after.legacy_design);
        assert_eq!(after.dynamic_color, before.dynamic_color);

        let again = service
            .get_settings(Request::new(Empty {}))
            .await
            .unwrap()
            .into_inner();
        assert!(again.legacy_design);
    }

    #[tokio::test]
    async fn memory_java_and_proxy_persist_and_validate() {
        let service = test_service();
        let patch = SettingsPatch {
            memory_mb: Some(6144),
            java_provider: Some("custom".to_string()),
            java_custom_path: Some("/opt/java/bin/java".to_string()),
            proxy_type: Some("builtin_socks".to_string()),
            ..Default::default()
        };
        let after = service
            .update_settings(Request::new(patch))
            .await
            .unwrap()
            .into_inner();
        assert_eq!(after.memory_mb, 6144);
        assert_eq!(after.java_provider, "custom");
        assert_eq!(after.java_custom_path.as_deref(), Some("/opt/java/bin/java"));
        assert_eq!(after.proxy_type, "builtin_socks");

        // Пустая строка очищает кастомный путь; 0 возвращает память пресету.
        let cleared = service
            .update_settings(Request::new(SettingsPatch {
                memory_mb: Some(0),
                java_custom_path: Some(String::new()),
                ..Default::default()
            }))
            .await
            .unwrap()
            .into_inner();
        assert_eq!(cleared.memory_mb, 0);
        assert_eq!(cleared.java_custom_path, None);

        let bad = service
            .update_settings(Request::new(SettingsPatch {
                java_provider: Some("oracle".to_string()),
                ..Default::default()
            }))
            .await;
        assert!(bad.is_err(), "неизвестный java_provider обязан отклоняться");
    }
}
