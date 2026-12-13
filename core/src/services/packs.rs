//! Паки с Modrinth: поиск, установка в инстанс и удаление.
//! Скачанное записывается в `launcher-packs.json`, иначе очистка сторонних
//! файлов (`minecraft/launch/external_scan.rs`) удалит пак при запуске игры.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use futures_util::future::join_all;
use tokio::sync::Mutex;
use tonic::{Request, Response, Status};

use crate::backend::BackendClient;
use crate::downloader::{DownloadPool, Downloader};
use crate::error::{DomainError, ErrorKind};
use crate::modpack::ModpackCore;
use crate::modrinth::{ModrinthClient, ModrinthMode, PackKind};
use crate::paths::{DataPaths, InstanceKey};
use crate::ports::clock::SystemClock;
use crate::ports::http::{collect_limited, HttpRequest};
use crate::ports::{RealFileSystem, SystemIdGen};
use crate::proto::pack_service_server::{PackService, PackServiceServer};
use crate::proto::{
    DeletePackRequest, Empty, InstallPackRequest, InstallPackResponse, PackHit,
    SearchPacksRequest, SearchPacksResponse,
};
use crate::services::error_map::domain_to_status;

const ICON_MAX_BYTES: u64 = 512 * 1024;

/// Серверный транспорт из частей `CoreDeps` (lib.rs держим ≤300 строк).
pub fn pack_server(
    modpack: &Arc<ModpackCore>,
    paths: &DataPaths,
    backend: &Arc<BackendClient>,
    server_url: &str,
    legacy: bool,
) -> PackServiceServer<PackServiceImpl> {
    let service = PackServiceImpl::new(modpack.clone(), paths.clone(), backend.clone(), server_url.to_string(), legacy);
    PackServiceServer::new(service)
}

pub struct PackServiceImpl {
    modpack: Arc<ModpackCore>,
    paths: DataPaths,
    backend: Arc<BackendClient>,
    modrinth: ModrinthClient,
    downloader: Downloader,
    server_url: String,
    legacy: bool,
    registry_lock: Mutex<()>,
}

impl PackServiceImpl {
    pub fn new(
        modpack: Arc<ModpackCore>,
        paths: DataPaths,
        backend: Arc<BackendClient>,
        server_url: String,
        legacy: bool,
    ) -> Self {
        let (base, mode, backend) = if legacy {
            (server_url.clone(), ModrinthMode::Legacy, backend)
        } else {
            let hosts = ["api.modrinth.com".to_string(), "cdn.modrinth.com".to_string()];
            ("https://api.modrinth.com/v2".to_string(), ModrinthMode::New, backend.with_extra_hosts(&hosts))
        };
        let downloader = Downloader::new(
            backend.clone(),
            Arc::new(RealFileSystem),
            Arc::new(SystemClock),
            Arc::new(SystemIdGen),
            Arc::new(DownloadPool::new(2)),
        );
        Self {
            modpack,
            paths,
            modrinth: ModrinthClient::new(backend.clone(), base, mode),
            backend,
            downloader,
            server_url: server_url.trim_end_matches('/').to_string(),
            legacy,
            registry_lock: Mutex::new(()),
        }
    }

    /// Значок по ссылке с CDN Modrinth; любая неудача — просто без значка.
    async fn icon(&self, kind: PackKind, url: &str) -> Vec<u8> {
        let allowed = url::Url::parse(url)
            .is_ok_and(|u| u.host_str() == Some(crate::modrinth::MODRINTH_ALLOWED_FILE_HOST));
        if !allowed {
            return Vec::new();
        }
        let url = if self.legacy {
            let encoded: String = url::form_urlencoded::byte_serialize(url.as_bytes()).collect();
            format!("{}/public/{}/download?url={encoded}", self.server_url, kind.proxy_segment())
        } else {
            url.to_string()
        };
        let request = HttpRequest { method: "GET".to_string(), url, headers: vec![], body: None };
        match self.backend.execute(request).await {
            Ok(response) if response.status == 200 => {
                collect_limited(response, ICON_MAX_BYTES).await.unwrap_or_default()
            }
            _ => Vec::new(),
        }
    }

    /// Добавить или убрать имя пака в реестре лаунчерных паков.
    async fn register(&self, kind: PackKind, name: &str, present: bool) -> Result<(), Status> {
        let _guard = self.registry_lock.lock().await;
        let path = self.paths.root.join("launcher-packs.json");
        let mut registry: serde_json::Value = tokio::fs::read(&path)
            .await
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .filter(serde_json::Value::is_object)
            .unwrap_or_else(|| serde_json::json!({ "shaders": [], "resourcepacks": [] }));
        let key = match kind {
            PackKind::Shader => "shaders",
            PackKind::ResourcePack => "resourcepacks",
        };
        let mut names: Vec<String> = serde_json::from_value(registry[key].clone()).unwrap_or_default();
        names.retain(|n| n != name);
        if present {
            names.push(name.to_string());
            names.sort();
        }
        registry[key] = serde_json::json!(names);
        let bytes = serde_json::to_vec_pretty(&registry).expect("реестр паков сериализуется");
        tokio::fs::write(&path, bytes).await.map_err(|_| Status::internal("packs.registry_write"))
    }

    fn pack_dir(&self, key: &InstanceKey, kind: PackKind) -> PathBuf {
        self.paths.instance_dir(key).join(kind.dir_name())
    }
}

fn kind_of(value: &str) -> Result<PackKind, Status> {
    match value {
        "shaderpacks" => Ok(PackKind::Shader),
        "resourcepacks" => Ok(PackKind::ResourcePack),
        _ => Err(Status::invalid_argument("packs.bad_kind")),
    }
}

/// Ключ инстанса из запроса: сегменты не должны выводить из каталога.
fn instance(server_id: String, build_key: String, loader: String) -> Result<InstanceKey, Status> {
    for segment in [&server_id, &build_key, &loader] {
        InstanceKey::validate_segment(segment).map_err(domain_to_status)?;
    }
    Ok(InstanceKey { server_id, build_key, loader })
}

fn plain_name(name: &str) -> bool {
    !name.starts_with('.') && Path::new(name).file_name().is_some_and(|f| f == name)
}

#[tonic::async_trait]
impl PackService for PackServiceImpl {
    async fn search_packs(
        &self,
        request: Request<SearchPacksRequest>,
    ) -> Result<Response<SearchPacksResponse>, Status> {
        let req = request.into_inner();
        let kind = kind_of(&req.kind)?;
        let found = self.modrinth.search(kind, Some(&req.query)).await.map_err(domain_to_status)?;
        let hits = join_all(found.into_iter().map(|hit| async move {
            let icon_url = hit.icon_url.unwrap_or_default();
            PackHit {
                icon_png: self.icon(kind, &icon_url).await,
                project_id: hit.project_id,
                title: hit.title,
                description: hit.description,
                downloads: hit.downloads,
                icon_url,
            }
        }))
        .await;
        Ok(Response::new(SearchPacksResponse { hits }))
    }

    async fn install_pack(
        &self,
        request: Request<InstallPackRequest>,
    ) -> Result<Response<InstallPackResponse>, Status> {
        let req = request.into_inner();
        let kind = kind_of(&req.kind)?;
        let key = instance(req.server_id, req.build_key, req.loader)?;
        let game = self
            .modpack
            .fetcher
            .state(&key)
            .await
            .map_err(domain_to_status)?
            .map(|info| info.manifest.mc_version.clone())
            .unwrap_or_default();
        let versions = self.modrinth.versions(kind, &req.project_id).await.map_err(domain_to_status)?;
        // Версии идут от новых к старым.
        let fitting = versions.iter().find(|v| v.game_versions.contains(&game));
        let matches_game = fitting.is_some();
        let version = fitting.or_else(|| versions.first());
        let (version, file) = version
            .and_then(|v| v.primary_file().map(|f| (v, f)))
            .ok_or_else(|| Status::not_found("packs.no_file"))?;
        // Без хеша не качаем: проверить файл было бы нечем.
        if file.hashes.sha1.as_deref().unwrap_or("").is_empty() {
            return Err(domain_to_status(DomainError::new(
                ErrorKind::IntegrityMismatch,
                "packs.no_hash",
                false,
            )));
        }
        if !plain_name(&file.filename) {
            return Err(Status::invalid_argument("packs.bad_filename"));
        }
        let dir = self.pack_dir(&key, kind);
        tokio::fs::create_dir_all(&dir).await.map_err(|_| Status::internal("packs.create_dir"))?;
        // Сначала реестр: пак на диске без записи в нём очистка сочла бы чужим.
        self.register(kind, &file.filename, true).await?;
        self.modrinth
            .download_pack(kind, file, dir.join(&file.filename), &self.downloader)
            .await
            .map_err(domain_to_status)?;
        let icon = self.icon(kind, &req.icon_url).await;
        if !icon.is_empty() {
            let _ = tokio::fs::write(dir.join(format!("{}.icon.png", file.filename)), icon).await;
        }
        Ok(Response::new(InstallPackResponse {
            file_name: file.filename.clone(),
            version_number: version.version_number.clone(),
            matches_game,
        }))
    }

    async fn delete_pack(
        &self,
        request: Request<DeletePackRequest>,
    ) -> Result<Response<Empty>, Status> {
        let req = request.into_inner();
        let kind = kind_of(&req.kind)?;
        let key = instance(req.server_id, req.build_key, req.loader)?;
        if !plain_name(&req.file_name) {
            return Err(Status::invalid_argument("packs.bad_filename"));
        }
        let dir = self.pack_dir(&key, kind);
        tokio::fs::remove_file(dir.join(&req.file_name))
            .await
            .map_err(|_| Status::failed_precondition("packs.delete_failed"))?;
        let _ = tokio::fs::remove_file(dir.join(format!("{}.icon.png", req.file_name))).await;
        self.register(kind, &req.file_name, false).await?;
        Ok(Response::new(Empty {}))
    }
}
