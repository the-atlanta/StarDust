use super::*;

pub fn resolve_conflicts(manifest: &Manifest, choices: &ModChoices) -> Vec<PlanAction> {
    let mut actions = Vec::new();
    let enabled_files: Vec<&ManifestFile> = manifest
        .files
        .iter()
        .filter(|f| is_enabled(f, choices))
        .collect();

    for i in 0..enabled_files.len() {
        for j in (i + 1)..enabled_files.len() {
            let (a, b) = (enabled_files[i], enabled_files[j]);
            if a.mod_id == b.mod_id {
                continue;
            }
            let conflict = a.conflicts_with.contains(&b.mod_id)
                || b.conflicts_with.contains(&a.mod_id);
            if conflict {
                actions.push(PlanAction::BlockConflict {
                    mod_id: a.mod_id.clone(),
                    reason: format!("conflict: {} conflicts with {}", a.mod_id, b.mod_id),
                });
            }
        }
    }

    for file in &enabled_files {
        for dep in &file.dependencies {
            let target = manifest.files.iter().find(|f| f.mod_id == dep.mod_id);
            match target {
                None => actions.push(PlanAction::BlockConflict {
                    mod_id: file.mod_id.clone(),
                    reason: format!(
                        "dependency: {} requires missing {}",
                        file.mod_id, dep.mod_id
                    ),
                }),
                Some(target) if !is_enabled(target, choices) => {
                    actions.push(PlanAction::BlockConflict {
                        mod_id: file.mod_id.clone(),
                        reason: format!(
                            "dependency: {} requires disabled {}",
                            file.mod_id, dep.mod_id
                        ),
                    })
                }
                Some(_) => {
                    if let Some(version) = &dep.version {
                        match eval_version_range(&dep.version_range, version) {
                            Ok(true) => {}
                            Ok(false) => actions.push(PlanAction::BlockConflict {
                                mod_id: file.mod_id.clone(),
                                reason: format!(
                                    "dependency: {} requires {} {}, found {}",
                                    file.mod_id, dep.mod_id, dep.version_range, version
                                ),
                            }),
                            Err(_) => actions.push(PlanAction::BlockConflict {
                                mod_id: file.mod_id.clone(),
                                reason: format!(
                                    "dependency: {} bad version range {}",
                                    file.mod_id, dep.version_range
                                ),
                            }),
                        }
                    }
                }
            }
        }
    }
    actions
}

