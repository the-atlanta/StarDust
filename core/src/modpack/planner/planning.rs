use super::*;
use super::types::{hash_ok, on_platform};

/// Чистый план синка. Сначала валидация всех путей — ошибка до любого
/// действия. `BlockConflict` сюда не входит (см. `resolve_conflicts`).

pub fn plan(
    manifest: &Manifest,
    choices: &ModChoices,
    index: &IndexView,
    present_files: &BTreeSet<String>,
    platform_is_client: bool,
) -> Result<Vec<PlanAction>> {
    for file in &manifest.files {
        crate::modpack::manifest::validate_manifest_path(&file.path)?;
    }
    let mut owned: BTreeSet<String> = BTreeSet::new();
    for file in &manifest.files {
        owned.insert(file.path.clone());
        owned.insert(dis_path(&file.path));
    }

    let mut actions = Vec::new();
    let download = |manifest: &Manifest, file: &ManifestFile| PlanAction::Download {
        path: file.path.clone(),
        url: download_url(manifest, file),
        size: file.size,
        blake3: file.blake3.clone(),
        sha1: file.sha1.clone(),
        optional_disabled_absent: false,
    };

    for file in &manifest.files {
        if !on_platform(file, platform_is_client) {
            continue;
        }
        let dis = dis_path(&file.path);
        let fp_enabled = index.get(&file.path);
        let fp_dis = index.get(&dis);
        let present_enabled = present_files.contains(&file.path) || fp_enabled.is_some();
        let present_dis = present_files.contains(&dis) || fp_dis.is_some();
        let enabled = is_enabled(file, choices);

        if enabled {
            if present_enabled {
                match fp_enabled {
                    Some(fp) if hash_ok(file, Some(fp)) => {
                        actions.push(PlanAction::Keep { path: file.path.clone() })
                    }
                    Some(_) if !file.overwrite => {
                        actions.push(PlanAction::SkipUserFile { path: file.path.clone() })
                    }
                    None if !file.overwrite => {
                        actions.push(PlanAction::SkipUserFile { path: file.path.clone() })
                    }
                    _ => actions.push(download(manifest, file)),
                }
            } else if present_dis {
                match fp_dis {
                    Some(fp) if !file.overwrite && !hash_ok(file, Some(fp)) => {
                        actions.push(PlanAction::SkipUserFile { path: dis.clone() })
                    }
                    _ => actions.push(PlanAction::RenameEnable {
                        from: dis.clone(),
                        to: file.path.clone(),
                    }),
                }
            } else {
                actions.push(download(manifest, file));
            }
        } else {
            if present_enabled && present_dis {
                match fp_enabled {
                    Some(fp) if hash_ok(file, Some(fp)) || file.overwrite => {
                        actions.push(PlanAction::DeleteManaged {
                            path: file.path.clone(),
                            expect_blake3: fp.blake3.clone(),
                            expect_sha1: fp.sha1.clone(),
                        })
                    }
                    _ => actions.push(PlanAction::SkipUserFile { path: file.path.clone() }),
                }
            } else if present_enabled {
                match fp_enabled {
                    Some(fp) if !file.overwrite && !hash_ok(file, Some(fp)) => {
                        actions.push(PlanAction::SkipUserFile { path: file.path.clone() })
                    }
                    None if !file.overwrite => {
                        actions.push(PlanAction::SkipUserFile { path: file.path.clone() })
                    }
                    _ => actions.push(PlanAction::RenameDis {
                        from: file.path.clone(),
                        to: dis.clone(),
                    }),
                }
            } else if present_dis {
                // Уже отключён и лежит как .dis: при совпадении хэша — Keep
                // (executor зарегистрирует файл в managed), иначе не трогаем.
                match fp_dis {
                    Some(fp) if hash_ok(file, Some(fp)) => {
                        actions.push(PlanAction::Keep { path: dis.clone() })
                    }
                    _ => actions.push(PlanAction::SkipUserFile { path: dis.clone() }),
                }
            }
            // Отсутствующий выключенный (в т.ч. optional) — ничего: lazy (№10).
        }
    }

    for (path, fp) in index {
        if owned.contains(path) {
            continue;
        }
        actions.push(PlanAction::DeleteManaged {
            path: path.clone(),
            expect_blake3: fp.blake3.clone(),
            expect_sha1: fp.sha1.clone(),
        });
    }
    Ok(actions)
}

