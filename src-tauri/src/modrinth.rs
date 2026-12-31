use crate::models::{InstalledMod, ModLoader, ModrinthDep, ModrinthProjectHit, ModrinthVersionInfo};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

fn http_client() -> Result<reqwest::Client, String> {
    reqwest::Client::builder()
        .user_agent("KraftLauncher/0.1 (contact@kraftlauncher.local)")
        .build()
        .map_err(|e| e.to_string())
}

pub fn sha256_file(path: &Path) -> Result<String, String> {
    let bytes = fs::read(path).map_err(|e| e.to_string())?;
    let mut hasher = Sha256::new();
    hasher.update(&bytes);
    Ok(hex::encode(hasher.finalize()))
}

pub fn list_installed_mods(game_dir: &str, with_hashes: bool) -> Result<Vec<InstalledMod>, String> {
    let mods_dir = PathBuf::from(game_dir).join("mods");
    fs::create_dir_all(&mods_dir).map_err(|e| e.to_string())?;

    let mut mods = Vec::new();
    let entries = fs::read_dir(&mods_dir).map_err(|e| e.to_string())?;
    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_file() {
            continue;
        }
        let filename = entry.file_name().to_string_lossy().to_string();
        let lower = filename.to_lowercase();
        let enabled = if lower.ends_with(".jar") {
            true
        } else if lower.ends_with(".jar.disabled") {
            false
        } else {
            continue;
        };
        let size_bytes = entry.metadata().map(|m| m.len()).unwrap_or(0);
        let sha256 = if with_hashes {
            sha256_file(&path).ok()
        } else {
            None
        };
        mods.push(InstalledMod {
            filename,
            path: path.to_string_lossy().to_string(),
            size_bytes,
            enabled,
            sha256,
        });
    }
    mods.sort_by(|a, b| a.filename.to_lowercase().cmp(&b.filename.to_lowercase()));
    Ok(mods)
}

pub fn toggle_mod(mod_path: &str) -> Result<bool, String> {
    let p = PathBuf::from(mod_path);
    if !p.exists() {
        return Err("Файл мода не найден".into());
    }
    let name = p
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or_else(|| "Некорректное имя файла".to_string())?;

    if let Some(stripped) = name.strip_suffix(".disabled") {
        let new_path = p.with_file_name(stripped);
        fs::rename(&p, &new_path).map_err(|e| e.to_string())?;
        Ok(true)
    } else {
        let new_path = p.with_file_name(format!("{}.disabled", name));
        fs::rename(&p, &new_path).map_err(|e| e.to_string())?;
        Ok(false)
    }
}

pub fn delete_mod(mod_path: &str) -> Result<(), String> {
    let p = PathBuf::from(mod_path);
    if p.exists() {
        fs::remove_file(&p).map_err(|e| e.to_string())?;
    }
    Ok(())
}

pub async fn search_modrinth(
    query: &str,
    mc_version: &str,
    loader: &ModLoader,
    limit: u32,
) -> Result<Vec<ModrinthProjectHit>, String> {
    let client = http_client()?;
    let mut facet_groups = vec![
        r#"["project_type:mod"]"#.to_string(),
        format!(r#"["versions:{}"]"#, mc_version),
    ];
    if let Some(l) = loader.as_modrinth_str() {
        facet_groups.push(format!(r#"["categories:{}"]"#, l));
    }
    let facets = format!("[{}]", facet_groups.join(","));
    let url = format!(
        "https://api.modrinth.com/v2/search?query={}&facets={}&limit={}",
        urlencoding::encode(query),
        urlencoding::encode(&facets),
        limit.clamp(1, 50)
    );

    let resp = client
        .get(&url)
        .send()
        .await
        .map_err(|e| format!("Ошибка Modrinth API: {}", e))?;
    if !resp.status().is_success() {
        return Err(format!("Modrinth API вернул HTTP {}", resp.status()));
    }
    let val: Value = resp.json().await.map_err(|e| e.to_string())?;
    let hits = val
        .get("hits")
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default();

    let mut out = Vec::new();
    for h in hits {
        out.push(ModrinthProjectHit {
            project_id: h.get("project_id").and_then(|v| v.as_str()).unwrap_or("").to_string(),
            slug: h.get("slug").and_then(|v| v.as_str()).unwrap_or("").to_string(),
            title: h.get("title").and_then(|v| v.as_str()).unwrap_or("").to_string(),
            description: h.get("description").and_then(|v| v.as_str()).unwrap_or("").to_string(),
            author: h.get("author").and_then(|v| v.as_str()).unwrap_or("").to_string(),
            icon_url: h.get("icon_url").and_then(|v| v.as_str()).filter(|s| !s.is_empty()).map(|s| s.to_string()),
            downloads: h.get("downloads").and_then(|v| v.as_u64()).unwrap_or(0),
            categories: h
                .get("categories")
                .and_then(|v| v.as_array())
                .map(|a| a.iter().filter_map(|x| x.as_str().map(|s| s.to_string())).collect())
                .unwrap_or_default(),
            latest_version: h.get("latest_version").and_then(|v| v.as_str()).map(|s| s.to_string()),
        });
    }
    Ok(out)
}

pub async fn get_project_versions(
    project_id_or_slug: &str,
    mc_version: &str,
    loader: &ModLoader,
) -> Result<Vec<ModrinthVersionInfo>, String> {
    let client = http_client()?;
    let mut url = format!(
        "https://api.modrinth.com/v2/project/{}/version?game_versions={}",
        urlencoding::encode(project_id_or_slug),
        urlencoding::encode(&format!(r#"["{}"]"#, mc_version))
    );
    if let Some(l) = loader.as_modrinth_str() {
        url.push_str(&format!(
            "&loaders={}",
            urlencoding::encode(&format!(r#"["{}"]"#, l))
        ));
    }

    let resp = client
        .get(&url)
        .send()
        .await
        .map_err(|e| format!("Ошибка Modrinth API: {}", e))?;
    if !resp.status().is_success() {
        return Err(format!("Modrinth API вернул HTTP {}", resp.status()));
    }
    let arr: Vec<Value> = resp.json().await.map_err(|e| e.to_string())?;
    let mut out = Vec::new();
    for v in arr {
        let files = v.get("files").and_then(|f| f.as_array());
        let primary = files.and_then(|fs| {
            fs.iter()
                .find(|f| f.get("primary").and_then(|p| p.as_bool()).unwrap_or(false))
                .or_else(|| fs.first())
        });
        let Some(file) = primary else { continue };

        let deps = v
            .get("dependencies")
            .and_then(|d| d.as_array())
            .map(|a| {
                a.iter()
                    .map(|d| ModrinthDep {
                        project_id: d.get("project_id").and_then(|x| x.as_str()).map(|s| s.to_string()),
                        version_id: d.get("version_id").and_then(|x| x.as_str()).map(|s| s.to_string()),
                        dependency_type: d
                            .get("dependency_type")
                            .and_then(|x| x.as_str())
                            .unwrap_or("optional")
                            .to_string(),
                    })
                    .collect()
            })
            .unwrap_or_default();

        out.push(ModrinthVersionInfo {
            id: v.get("id").and_then(|x| x.as_str()).unwrap_or("").to_string(),
            name: v.get("name").and_then(|x| x.as_str()).unwrap_or("").to_string(),
            version_number: v.get("version_number").and_then(|x| x.as_str()).unwrap_or("").to_string(),
            game_versions: v
                .get("game_versions")
                .and_then(|x| x.as_array())
                .map(|a| a.iter().filter_map(|s| s.as_str().map(|t| t.to_string())).collect())
                .unwrap_or_default(),
            loaders: v
                .get("loaders")
                .and_then(|x| x.as_array())
                .map(|a| a.iter().filter_map(|s| s.as_str().map(|t| t.to_string())).collect())
                .unwrap_or_default(),
            filename: file.get("filename").and_then(|x| x.as_str()).unwrap_or("").to_string(),
            download_url: file.get("url").and_then(|x| x.as_str()).unwrap_or("").to_string(),
            size: file.get("size").and_then(|x| x.as_u64()).unwrap_or(0),
            dependencies: deps,
        });
    }
    Ok(out)
}

/// Returns true if `ver` looks like a real semantic/numeric version (contains a digit and a dot, e.g. "3.26.32" or "1.5.55")
pub fn is_semantic_version(ver: &str) -> bool {
    let t = ver.trim().trim_start_matches(['v', 'V']);
    t.len() >= 3 && t.contains('.') && t.chars().any(|c| c.is_ascii_digit())
}

/// Checks whether a candidate Modrinth `version_number` or `.jar` filename matches a server's required `target` version
/// with digit-boundary safety (so "1.5.5" will NOT falsely match "1.5.56", while "3.26.32" WILL match "26.3-3.26.32.2314").
pub fn version_matches_target(candidate: &str, target: &str) -> bool {
    let tgt = target.trim().trim_start_matches(['v', 'V']).to_lowercase();
    if !is_semantic_version(&tgt) {
        return true;
    }
    let cand = candidate.trim().to_lowercase();
    let cand_bytes = cand.as_bytes();
    let mut start = 0;
    while let Some(rel) = cand[start..].find(&tgt) {
        let idx = start + rel;
        let end = idx + tgt.len();
        let before_ok = idx == 0 || !cand_bytes[idx - 1].is_ascii_digit();
        let after_ok = end >= cand_bytes.len() || !cand_bytes[end].is_ascii_digit();
        if before_ok && after_ok {
            return true;
        }
        start = idx + 1;
    }
    false
}

/// Downloads a Modrinth mod version (optionally matching `preferred_version`) + optional recursive required dependencies
pub async fn install_modrinth_mod_versioned(
    game_dir: &str,
    project_id: &str,
    mc_version: &str,
    loader: &ModLoader,
    install_deps: bool,
    preferred_version: Option<&str>,
) -> Result<Vec<String>, String> {
    let mods_dir = PathBuf::from(game_dir).join("mods");
    fs::create_dir_all(&mods_dir).map_err(|e| e.to_string())?;

    let client = http_client()?;
    let mut visited = HashSet::new();
    let mut queue = vec![(project_id.to_string(), preferred_version.map(|s| s.to_string()))];
    let mut installed_files = Vec::new();

    while let Some((pid, pref_ver)) = queue.pop() {
        if !visited.insert(pid.clone()) {
            continue;
        }
        let versions = get_project_versions(&pid, mc_version, loader).await?;
        let chosen = if let Some(ref pv) = pref_ver {
            if is_semantic_version(pv) {
                versions
                    .iter()
                    .find(|v| {
                        version_matches_target(&v.version_number, pv)
                            || version_matches_target(&v.filename, pv)
                    })
                    .cloned()
                    .or_else(|| versions.into_iter().next())
            } else {
                versions.into_iter().next()
            }
        } else {
            versions.into_iter().next()
        };

        let Some(best) = chosen else {
            if installed_files.is_empty() {
                return Err(format!(
                    "Нет совместимой версии мода '{}' для {} ({:?})",
                    pid, mc_version, loader
                ));
            }
            continue;
        };

        let dest = mods_dir.join(&best.filename);
        if !dest.exists() {
            let resp = client
                .get(&best.download_url)
                .send()
                .await
                .map_err(|e| format!("Ошибка загрузки {}: {}", best.filename, e))?;
            if !resp.status().is_success() {
                return Err(format!("HTTP {} при загрузке {}", resp.status(), best.filename));
            }
            let bytes = resp.bytes().await.map_err(|e| e.to_string())?;
            fs::write(&dest, &bytes).map_err(|e| e.to_string())?;
        }
        installed_files.push(best.filename.clone());

        if install_deps {
            for dep in best.dependencies {
                if dep.dependency_type == "required" {
                    if let Some(dep_pid) = dep.project_id {
                        if !visited.contains(&dep_pid) {
                            queue.push((dep_pid, None));
                        }
                    }
                }
            }
        }
    }

    Ok(installed_files)
}

/// Downloads a Modrinth mod version + recursively installs required dependencies
pub async fn install_modrinth_mod(
    game_dir: &str,
    project_id: &str,
    mc_version: &str,
    loader: &ModLoader,
    install_deps: bool,
) -> Result<Vec<String>, String> {
    install_modrinth_mod_versioned(game_dir, project_id, mc_version, loader, install_deps, None).await
}

/// Installs the best compatible client-safe FPS optimization mods from Modrinth for a profile
pub async fn install_fps_pack(
    game_dir: &str,
    mc_version: &str,
    loader: &ModLoader,
) -> Result<Vec<String>, String> {
    if matches!(loader, ModLoader::Vanilla) {
        return Err("Для установки FPS-модов выберите профиль с Fabric, NeoForge или Forge.".into());
    }

    let slugs: &[&str] = match loader {
        ModLoader::Fabric | ModLoader::Neoforge => &[
            "sodium",
            "lithium",
            "ferrite-core",
            "immediatelyfast",
            "entityculling",
            "badoptimizations",
        ],
        ModLoader::Forge => &[
            "embeddium",
            "ferrite-core",
            "entityculling",
            "modernfix",
            "radium",
        ],
        ModLoader::Vanilla => &[],
    };

    let mut installed_all = Vec::new();
    for slug in slugs {
        if let Ok(files) = install_modrinth_mod(game_dir, slug, mc_version, loader, true).await {
            for f in files {
                if !installed_all.contains(&f) {
                    installed_all.push(f);
                }
            }
        }
    }

    if installed_all.is_empty() {
        return Err(format!(
            "Не найдено доступных FPS-модов на Modrinth для {} ({:?})",
            mc_version, loader
        ));
    }

    Ok(installed_all)
}
