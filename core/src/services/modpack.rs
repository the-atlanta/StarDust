//! Тонкий proto-адаптер modpack (read-часть): манифест из fetcher,
//! выборы/профиль — из `GameDirActor`. `queued` всегда false до Task 3b.

use std::pin::Pin;
use std::sync::Arc;

use futures_util::Stream;
use tonic::{Request, Response, Status};

use crate::modpack::actor::filter_manifest_for_profile;
use crate::modpack::manifest::{FileSide, ManifestSource, MANIFEST_FRESH_TTL_MS};
use crate::modpack::planner::is_enabled;
use crate::modpack::ModpackCore;
use crate::operations::OperationRegistry;
use crate::paths::InstanceKey;
use crate::proto::modpack_service_server::ModpackService;
use crate::proto::{
    Empty, GetInstanceRequest, ListPackFilesResponse, ManifestState, ModChoiceInfo,
    ModChoicesResponse, OperationSnapshot, OperationStarted, PackFileInfo, SelectProfileRequest,
    SetModEnabledRequest, SetModEnabledResponse, SubscribeOperationRequest, SyncNowRequest,
};
use crate::services::error_map::{domain_to_status, snapshot_to_proto};

#[derive(Clone)]
pub struct ModpackServiceImpl {
    core: Arc<ModpackCore>,
    registry: Arc<OperationRegistry>,
}

impl ModpackServiceImpl {
    pub fn new(core: Arc<ModpackCore>, registry: Arc<OperationRegistry>) -> Self {
        Self { core, registry }
    }
}

fn key_from(server_id: String, build_key: String, loader: String) -> InstanceKey {
    InstanceKey {
        server_id,
        build_key,
        loader,
    }
}

#[tonic::async_trait]
impl ModpackService for ModpackServiceImpl {
    async fn get_manifest_state(
        &self,
        request: Request<GetInstanceRequest>,
    ) -> Result<Response<ManifestState>, Status> {
        let req = request.into_inner();
        let key = key_from(req.server_id, req.build_key, req.loader);
        let info = self
            .core
            .fetcher
            .fetch(&key, &req.channel)
            .await
            .map_err(domain_to_status)?;
        // Праймим кэш манифеста актора (валидация в set_enabled/select_profile).
        let _ = self.core.actor.get_choices(&key, &info.manifest).await;
        let offline = info.source == ManifestSource::Cached
            && info.cache_age_ms > MANIFEST_FRESH_TTL_MS as u64;
        Ok(Response::new(ManifestState {
            server_id: if info.manifest.server_id.is_empty() {
                key.server_id.clone()
            } else {
                info.manifest.server_id.clone()
            },
            channel: info.manifest.channel.clone(),
            build_key: info.manifest.build_key.clone(),
            fetched_at_ms: info.fetched_at_ms.max(0) as u64,
            cache_age_ms: info.cache_age_ms,
            offline,
            loader: info.manifest.loader.as_str().to_string(),
            mc_version: info.manifest.mc_version.clone(),
        }))
    }

    async fn get_mod_choices(
        &self,
        request: Request<GetInstanceRequest>,
    ) -> Result<Response<ModChoicesResponse>, Status> {
        let req = request.into_inner();
        let key = key_from(req.server_id, req.build_key, req.loader);
        let info = self
            .core
            .fetcher
            .fetch(&key, &req.channel)
            .await
            .map_err(domain_to_status)?;
        let choices = self
            .core
            .actor
            .get_choices(&key, &info.manifest)
            .await
            .map_err(domain_to_status)?;
        let selected = self
            .core
            .actor
            .selected_profile(&key)
            .await
            .map_err(domain_to_status)?;
        let filtered = filter_manifest_for_profile(&info.manifest, selected.as_deref());
        let mut out = Vec::new();
        for file in &filtered.files {
            if file.side == FileSide::Server {
                continue;
            }
            let present = self
                .core
                .actor
                .is_present(&key, &file.path)
                .await
                .map_err(domain_to_status)?;
            // Jar читаем только у того, что игрок видит в списке
            // (опциональные моды): название/версию/описание.
            let (display_name, version, description, icon_png) = if file.optional {
                match self.core.actor.jar_meta_full(&key, &file.path).await
                    .or_else(|| crate::modpack::icons::cached_or_fetch(&info.manifest, file))
                {
                    Some(meta) => (meta.name, meta.version, meta.description, meta.icon),
                    None => Default::default(),
                }
            } else {
                Default::default()
            };
            // Размер: из манифеста, иначе фактический с диска.
            let size_bytes = if file.size > 0 {
                Some(file.size)
            } else if present {
                self.core.actor.disk_size(&key, &file.path).await
            } else {
                None
            };
            out.push(ModChoiceInfo {
                display_name,
                version,
                optional: file.optional,
                mod_id: file.mod_id.clone(),
                path: file.path.clone(),
                enabled: is_enabled(file, &choices),
                present,
                size_bytes,
                description,
                icon_png,
            });
        }
        Ok(Response::new(ModChoicesResponse {
            generation: choices.generation,
            choices: out,
        }))
    }

    async fn set_mod_enabled(
        &self,
        request: Request<SetModEnabledRequest>,
    ) -> Result<Response<SetModEnabledResponse>, Status> {
        let req = request.into_inner();
        let key = key_from(req.server_id.clone(), req.build_key.clone(), req.loader.clone());
        if let Ok(Some(info)) = self.core.fetcher.state(&key).await {
            let _ = self.core.actor.get_choices(&key, &info.manifest).await;
        }
        let queued = self.core.actor.is_sync_active(&key).await;
        let choices = self
            .core
            .actor
            .set_enabled(&key, req.mod_id, req.enabled)
            .await
            .map_err(domain_to_status)?;
        Ok(Response::new(SetModEnabledResponse {
            generation: choices.generation,
            queued,
        }))
    }

    async fn select_profile(
        &self,
        request: Request<SelectProfileRequest>,
    ) -> Result<Response<Empty>, Status> {
        let req = request.into_inner();
        let key = key_from(req.server_id, req.build_key, req.loader);
        if let Ok(Some(info)) = self.core.fetcher.state(&key).await {
            let _ = self.core.actor.get_choices(&key, &info.manifest).await;
        }
        self.core
            .actor
            .select_profile(&key, req.profile_id)
            .await
            .map_err(domain_to_status)?;
        Ok(Response::new(Empty {}))
    }

    async fn sync_now(
        &self,
        request: Request<SyncNowRequest>,
    ) -> Result<Response<OperationStarted>, Status> {
        let req = request.into_inner();
        let key = key_from(req.server_id, req.build_key, req.loader);
        let op = self
            .core
            .actor
            .sync_now(key, req.channel)
            .await
            .map_err(domain_to_status)?;
        Ok(Response::new(OperationStarted { operation_id: op }))
    }

    async fn list_pack_files(
        &self,
        request: Request<GetInstanceRequest>,
    ) -> Result<Response<ListPackFilesResponse>, Status> {
        let req = request.into_inner();
        let key = key_from(req.server_id, req.build_key, req.loader);
        let info = match self.core.fetcher.state(&key).await.map_err(domain_to_status)? {
            Some(info) => info,
            None => self
                .core
                .fetcher
                .fetch(&key, &req.channel)
                .await
                .map_err(domain_to_status)?,
        };
        let mut files: Vec<PackFileInfo> = Vec::new();
        for file in &info.manifest.files {
            let kind = match file.path.split('/').next() {
                Some(kind @ ("shaderpacks" | "resourcepacks")) => kind.to_string(),
                _ => continue,
            };
            files.push(PackFileInfo {
                file_name: file.path.rsplit('/').next().unwrap_or(&file.path).to_string(),
                size_bytes: if file.size > 0 { Some(file.size) } else { None },
                kind,
                path: file.path.clone(),
                in_manifest: true,
                icon_png: Vec::new(),
            });
        }
        for disk in self.core.actor.list_pack_files_on_disk(&key).await {
            if files.iter().any(|f| f.path == disk.path) {
                continue;
            }
            files.push(PackFileInfo {
                file_name: disk.path.rsplit('/').next().unwrap_or(&disk.path).to_string(),
                size_bytes: Some(disk.size_bytes),
                kind: disk.kind,
                path: disk.path,
                in_manifest: false,
                icon_png: Vec::new(),
            });
        }
        files.sort_by(|a, b| a.path.cmp(&b.path));
        for file in &mut files {
            file.icon_png = self.core.actor.pack_icon(&key, &file.path).await;
        }
        Ok(Response::new(ListPackFilesResponse { files }))
    }

    type SubscribeOperationStream =
        Pin<Box<dyn Stream<Item = Result<OperationSnapshot, Status>> + Send>>;

    async fn subscribe_operation(
        &self,
        request: Request<SubscribeOperationRequest>,
    ) -> Result<Response<Self::SubscribeOperationStream>, Status> {
        let req = request.into_inner();
        let rx = self
            .registry
            .subscribe(&req.operation_id, req.from_seq)
            .map_err(domain_to_status)?;
        let stream = futures_util::stream::unfold(rx, |mut receiver| async move {
            receiver.recv().await.map(|snap| {
                (Ok(snapshot_to_proto(&snap)), receiver)
            })
        });
        Ok(Response::new(Box::pin(stream)))
    }
}
