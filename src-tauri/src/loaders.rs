use crate::models::{LaunchProgressEvent, LoaderVersionInfo, ModLoader};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use tauri::{AppHandle, Emitter};

#[cfg(target_os = "windows")]
use std::os::windows::process::CommandExt;

#[cfg(target_os = "windows")]
const CREATE_NO_WINDOW: u32 = 0x08000000;

fn http_client() -> Result<reqwest::Client, String> {
    reqwest::Client::builder()
        .user_agent("KraftLauncher/0.1")
        .build()
        .map_err(|e| e.to_string())
}

pub async fn list_loader_versions(
    loader: &ModLoader,
    mc_version: &str,
) -> Result<Vec<LoaderVersionInfo>, String> {
    let client = http_client()?;
    match loader {
        ModLoader::Vanilla => Ok(vec![]),
        ModLoader::Fabric => {
            let url = format!(
                "https://meta.fabricmc.net/v2/versions/loader/{}",
                urlencoding::encode(mc_version)
            );
            let resp = client
                .get(&url)
                .send()
                .await
                .map_err(|e| format!("Fabric Meta API error: {}", e))?;
            if !resp.status().is_success() {
                return Ok(vec![]);
            }
            let arr: Vec<serde_json::Value> = resp.json().await.map_err(|e| e.to_string())?;
            let mut out = Vec::new();
            for item in arr.into_iter().take(25) {
                if let Some(l) = item.get("loader") {
                    if let Some(ver) = l.get("version").and_then(|v| v.as_str()) {
                        let stable = l.get("stable").and_then(|v| v.as_bool()).unwrap_or(false);
                        out.push(LoaderVersionInfo {
                            version: ver.to_string(),
                            stable,
                        });
                    }
                }
            }
            Ok(out)
        }
        ModLoader::Neoforge => {
            let url = "https://maven.neoforged.net/api/maven/versions/releases/net/neoforged/neoforge";
            let resp = client
                .get(url)
                .send()
                .await
                .map_err(|e| format!("NeoForge Maven API error: {}", e))?;
            let json: serde_json::Value = resp.json().await.map_err(|e| e.to_string())?;
            let versions = json
                .get("versions")
                .and_then(|v| v.as_array())
                .cloned()
                .unwrap_or_default();

            // NeoForge version prefix mapping:
            // For MC 26.x (e.g. 26.3, 26.4.1): prefix is "26.3." or "26.4.1." (or "26.4.")
            // For MC 1.21.1: prefix is "21.1." ; for 1.21: "21.0." ; for 1.20.4: "20.4."
            let prefix = neoforge_prefix_for_mc(mc_version);
            let mut matched: Vec<LoaderVersionInfo> = versions
                .into_iter()
                .filter_map(|v| v.as_str().map(|s| s.to_string()))
                .filter(|v| v.starts_with(&prefix))
                .map(|v| {
                    let stable = !v.contains("beta") && !v.contains("alpha");
                    LoaderVersionInfo { version: v, stable }
                })
                .collect();
            matched.reverse();
            matched.truncate(30);
            Ok(matched)
        }
        ModLoader::Forge => {
            let url = "https://files.minecraftforge.net/net/minecraftforge/forge/maven-metadata.xml";
            let resp = client
                .get(url)
                .send()
                .await
                .map_err(|e| format!("Forge Maven error: {}", e))?;
            let xml = resp.text().await.map_err(|e| e.to_string())?;
            let prefix = format!("{}-", mc_version);
            let mut matched = Vec::new();
            for chunk in xml.split("<version>").skip(1) {
                if let Some(ver) = chunk.split("</version>").next() {
                    if let Some(forge_ver) = ver.strip_prefix(&prefix) {
                        matched.push(LoaderVersionInfo {
                            version: forge_ver.to_string(),
                            stable: true,
                        });
                    }
                }
            }
            matched.reverse();
            matched.truncate(30);
            Ok(matched)
        }
    }
}

fn neoforge_prefix_for_mc(mc_version: &str) -> String {
    let parts: Vec<&str> = mc_version.split('.').collect();
    if let Some(first) = parts.first().and_then(|s| s.parse::<u32>().ok()) {
        if first >= 26 {
            // Year-based: 26.3 -> "26.3.", 26.4.1 -> "26.4.1."
            return format!("{}.", mc_version);
        }
        if first == 1 && parts.len() >= 2 {
            let minor = parts[1];
            let patch = parts.get(2).copied().unwrap_or("0");
            return format!("{}.{}.", minor, patch);
        }
    }
    format!("{}.", mc_version)
}

fn ensure_launcher_profiles_json(mc_root: &Path) -> Result<(), String> {
    let p = mc_root.join("launcher_profiles.json");
    if !p.exists() {
        fs::create_dir_all(mc_root).map_err(|e| e.to_string())?;
        fs::write(&p, r#"{"profiles":{},"version":3}"#).map_err(|e| e.to_string())?;
    }
    Ok(())
}

/// Ensures the requested loader profile JSON exists under `<mc_root>/versions/<id>/<id>.json`
/// and returns that version ID.
pub async fn ensure_loader_installed(
    app: &AppHandle,
    mc_root: &Path,
    mc_version: &str,
    loader: &ModLoader,
    loader_version: Option<&str>,
    java_exe: &Path,
) -> Result<String, String> {
    match loader {
        ModLoader::Vanilla => Ok(mc_version.to_string()),
        ModLoader::Fabric => {
            let lv = match loader_version {
                Some(v) if !v.is_empty() => v.to_string(),
                _ => {
                    let list = list_loader_versions(&ModLoader::Fabric, mc_version).await?;
                    list.into_iter()
                        .next()
                        .map(|i| i.version)
                        .ok_or_else(|| format!("Нет версий Fabric для Minecraft {}", mc_version))?
                }
            };
            let version_id = format!("fabric-loader-{}-{}", lv, mc_version);
            let ver_dir = mc_root.join("versions").join(&version_id);
            let ver_json = ver_dir.join(format!("{}.json", version_id));
            if !ver_json.exists() {
                let _ = app.emit(
                    "launch-progress",
                    LaunchProgressEvent {
                        stage: "loader".into(),
                        message: format!("Установка Fabric {} для {}...", lv, mc_version),
                        current: 0,
                        total: 100,
                        percent: 25.0,
                    },
                );
                let url = format!(
                    "https://meta.fabricmc.net/v2/versions/loader/{}/{}/profile/json",
                    urlencoding::encode(mc_version),
                    urlencoding::encode(&lv)
                );
                let client = http_client()?;
                let resp = client
                    .get(&url)
                    .send()
                    .await
                    .map_err(|e| format!("Fabric profile download failed: {}", e))?;
                if !resp.status().is_success() {
                    return Err(format!("Fabric Meta returned HTTP {}", resp.status()));
                }
                let text = resp.text().await.map_err(|e| e.to_string())?;
                fs::create_dir_all(&ver_dir).map_err(|e| e.to_string())?;
                fs::write(&ver_json, text).map_err(|e| e.to_string())?;
            }
            Ok(version_id)
        }
        ModLoader::Neoforge => {
            let lv = match loader_version {
                Some(v) if !v.is_empty() => v.to_string(),
                _ => {
                    let list = list_loader_versions(&ModLoader::Neoforge, mc_version).await?;
                    list.into_iter()
                        .next()
                        .map(|i| i.version)
                        .ok_or_else(|| format!("Нет версий NeoForge для Minecraft {}", mc_version))?
                }
            };
            let version_id = format!("neoforge-{}", lv);
            let ver_json = mc_root
                .join("versions")
                .join(&version_id)
                .join(format!("{}.json", version_id));
            if !ver_json.exists() {
                ensure_launcher_profiles_json(mc_root)?;
                let _ = app.emit(
                    "launch-progress",
                    LaunchProgressEvent {
                        stage: "loader".into(),
                        message: format!("Загрузка установщика NeoForge {}...", lv),
                        current: 10,
                        total: 100,
                        percent: 10.0,
                    },
                );
                let installer_url = format!(
                    "https://maven.neoforged.net/releases/net/neoforged/neoforge/{}/neoforge-{}-installer.jar",
                    lv, lv
                );
                let cache_dir = mc_root.join(".kraft-cache");
                fs::create_dir_all(&cache_dir).map_err(|e| e.to_string())?;
                let installer_path = cache_dir.join(format!("neoforge-{}-installer.jar", lv));
                download_simple(&installer_url, &installer_path).await?;

                let _ = app.emit(
                    "launch-progress",
                    LaunchProgressEvent {
                        stage: "loader".into(),
                        message: format!("Установка NeoForge {} (это займёт 10–30 сек)...", lv),
                        current: 50,
                        total: 100,
                        percent: 50.0,
                    },
                );

                run_installer(java_exe, &installer_path, mc_root).await?;
                if !ver_json.exists() {
                    return Err(format!(
                        "Установщик NeoForge завершился, но {} не найден",
                        ver_json.display()
                    ));
                }
            }
            Ok(version_id)
        }
        ModLoader::Forge => {
            let lv = match loader_version {
                Some(v) if !v.is_empty() => v.to_string(),
                _ => {
                    let list = list_loader_versions(&ModLoader::Forge, mc_version).await?;
                    list.into_iter()
                        .next()
                        .map(|i| i.version)
                        .ok_or_else(|| format!("Нет версий Forge для Minecraft {}", mc_version))?
                }
            };
            let version_id = format!("{}-forge-{}", mc_version, lv);
            let ver_json = mc_root
                .join("versions")
                .join(&version_id)
                .join(format!("{}.json", version_id));
            if !ver_json.exists() {
                ensure_launcher_profiles_json(mc_root)?;
                let _ = app.emit(
                    "launch-progress",
                    LaunchProgressEvent {
                        stage: "loader".into(),
                        message: format!("Загрузка установщика Forge {}-{}...", mc_version, lv),
                        current: 10,
                        total: 100,
                        percent: 10.0,
                    },
                );
                let full = format!("{}-{}", mc_version, lv);
                let installer_url = format!(
                    "https://maven.minecraftforge.net/net/minecraftforge/forge/{}/forge-{}-installer.jar",
                    full, full
                );
                let cache_dir = mc_root.join(".kraft-cache");
                fs::create_dir_all(&cache_dir).map_err(|e| e.to_string())?;
                let installer_path = cache_dir.join(format!("forge-{}-installer.jar", full));
                download_simple(&installer_url, &installer_path).await?;

                let _ = app.emit(
                    "launch-progress",
                    LaunchProgressEvent {
                        stage: "loader".into(),
                        message: format!("Установка Forge {}...", full),
                        current: 50,
                        total: 100,
                        percent: 50.0,
                    },
                );
                run_installer(java_exe, &installer_path, mc_root).await?;
            }
            Ok(version_id)
        }
    }
}

async fn download_simple(url: &str, dest: &Path) -> Result<(), String> {
    let client = http_client()?;
    let resp = client
        .get(url)
        .send()
        .await
        .map_err(|e| format!("Download error ({}): {}", url, e))?;
    if !resp.status().is_success() {
        return Err(format!("HTTP {} while downloading {}", resp.status(), url));
    }
    let bytes = resp.bytes().await.map_err(|e| e.to_string())?;
    fs::write(dest, &bytes).map_err(|e| e.to_string())?;
    Ok(())
}

async fn run_installer(java_exe: &Path, installer_jar: &Path, mc_root: &Path) -> Result<(), String> {
    let java = java_exe.to_path_buf();
    let jar = installer_jar.to_path_buf();
    let root = mc_root.to_path_buf();

    tokio::task::spawn_blocking(move || -> Result<(), String> {
        let mut cmd = Command::new(&java);
        cmd.arg("-jar")
            .arg(&jar)
            .arg("--installClient")
            .arg(&root);
        #[cfg(target_os = "windows")]
        cmd.creation_flags(CREATE_NO_WINDOW);

        let out = cmd
            .output()
            .map_err(|e| format!("Не удалось запустить установщик: {}", e))?;
        if !out.status.success() {
            let stderr = String::from_utf8_lossy(&out.stderr);
            let stdout = String::from_utf8_lossy(&out.stdout);
            return Err(format!(
                "Ошибка установки загрузчика (код {:?}):\n{}\n{}",
                out.status.code(),
                stdout.lines().rev().take(8).collect::<Vec<_>>().join("\n"),
                stderr.lines().rev().take(8).collect::<Vec<_>>().join("\n")
            ));
        }
        Ok(())
    })
    .await
    .map_err(|e| e.to_string())?
}

pub fn version_json_path(mc_root: &Path, version_id: &str) -> PathBuf {
    mc_root
        .join("versions")
        .join(version_id)
        .join(format!("{}.json", version_id))
}
