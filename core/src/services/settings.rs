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
    }
}

#[tonic::async_trait]
impl SettingsService for SettingsServiceImpl {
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
}
