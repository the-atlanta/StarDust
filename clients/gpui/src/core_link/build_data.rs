//! Данные сборки: манифест, выборы модов и файлы паков (ModpackService).

use tonic::transport::Channel;

use super::poll::{error_text, instance, request};
use super::proto::*;
use super::*;

pub(crate) async fn build(shared: &Shared, channel: &Channel) {
    let mut client = modpack_service_client::ModpackServiceClient::new(channel.clone())
        .max_decoding_message_size(32 << 20);
    let known = shared.snapshot().manifest;
    let manifest = client
        .get_manifest_state(request(instance(known.as_ref()), 30))
        .await;
    match manifest {
        Ok(response) => {
            let m = response.into_inner();
            let manifest = Manifest {
                server_id: m.server_id,
                build_key: m.build_key,
                loader: m.loader,
                channel: m.channel,
                mc_version: m.mc_version,
                offline: m.offline,
            };
            let key = instance(Some(&manifest));
            shared.update(|s| {
                s.manifest = Some(manifest);
                s.manifest_error = None;
            });
            match client.get_mod_choices(request(key, 30)).await {
                Ok(choices) => {
                    let content = content_from(choices.into_inner());
                    let mods: Vec<Mod> = content.iter().filter(|m| m.is_mod_jar()).cloned().collect();
                    shared.update(|s| {
                        s.content = Some(content);
                        s.mods = Some(mods);
                    });
                    let pack_key = instance(shared.snapshot().manifest.as_ref());
                    if let Ok(packs) = client.list_pack_files(request(pack_key, 30)).await {
                        let files: Vec<PackFile> = packs
                            .into_inner()
                            .files
                            .into_iter()
                            .map(|f| PackFile {
                                kind: f.kind,
                                path: f.path,
                                file_name: f.file_name,
                                size_bytes: f.size_bytes,
                                in_manifest: f.in_manifest,
                            })
                            .collect();
                        shared.update(|s| s.packs = Some(files));
                    }
                }
                Err(status) => shared.update(|s| s.manifest_error = Some(error_text(&status))),
            }
        }
        Err(status) => shared.update(|s| s.manifest_error = Some(error_text(&status))),
    }
}

/// Выбор покрывает все файлы сборки; модами считаются jar из mods/.
pub(crate) fn mods_from(response: ModChoicesResponse) -> Vec<Mod> {
    content_from(response).into_iter().filter(|m| m.is_mod_jar()).collect()
}

/// Все файлы сборки как есть (моды, шейдерпаки, ресурс-паки): вкладки
/// сборки раскладывают их по папке пути (`Mod::folder`).
pub(crate) fn content_from(response: ModChoicesResponse) -> Vec<Mod> {
    response
        .choices
        .into_iter()
        .map(|choice| {
            let path = if choice.path.is_empty() { choice.mod_id.clone() } else { choice.path };
            let file = path.rsplit('/').next().unwrap_or(&path).to_string();
            let fallback = file.strip_suffix(".jar").unwrap_or(&file).to_string();
            let name = if choice.display_name.is_empty() { fallback } else { choice.display_name };
            Mod {
                id: choice.mod_id,
                name,
                enabled: choice.enabled,
                present: choice.present,
                optional: choice.optional,
                version: choice.version,
                path,
                description: choice.description,
                size_bytes: choice.size_bytes,
            }
        })
        .collect()
}

