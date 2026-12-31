use crate::config;
use crate::models::{LauncherUpdateInfo, UpdateProgressEvent};
use futures_util::StreamExt;
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::fs::{self, File};
use std::io::{Cursor, Read, Write};
use std::path::PathBuf;
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Duration;
use tauri::{AppHandle, Emitter};

pub const CURRENT_VERSION: &str = env!("CARGO_PKG_VERSION");

/// Cleans up leftover `.exe.old` backup created during native portable self-update.
pub fn cleanup_old_update_backup() {
    if let Ok(exe) = std::env::current_exe() {
        let mut old = exe.into_os_string();
        old.push(".old");
        let _ = fs::remove_file(PathBuf::from(old));
    }
}

/// Default GitHub repo (`owner/repo`) or direct update JSON URL baked into the binary.
/// Users can also override it anytime in Settings -> Обновления лаунчера.
pub const DEFAULT_UPDATE_SOURCE: &str = "ragromid/kraft-launcher";

fn parse_version_parts(raw: &str) -> Vec<u64> {
    let clean = raw
        .trim()
        .trim_start_matches(['v', 'V'])
        .split(['-', '+'])
        .next()
        .unwrap_or("");
    clean
        .split('.')
        .filter_map(|part| part.trim().parse::<u64>().ok())
        .collect()
}

pub fn is_newer_version(current: &str, latest: &str) -> bool {
    let cur = parse_version_parts(current);
    let lat = parse_version_parts(latest);
    if cur.is_empty() || lat.is_empty() {
        return false;
    }
    let max_len = cur.len().max(lat.len());
    for i in 0..max_len {
        let c = *cur.get(i).unwrap_or(&0);
        let l = *lat.get(i).unwrap_or(&0);
        if l > c {
            return true;
        }
        if l < c {
            return false;
        }
    }
    false
}

/// Normalizes `"https://github.com/owner/repo(.git)"` or `"owner/repo"` into `Some("owner/repo")`.
/// Returns `None` if `raw` is a direct HTTP(S) manifest JSON URL (not a GitHub repo link).
fn extract_github_repo(raw: &str) -> Option<String> {
    let trimmed = raw.trim().trim_end_matches('/');
    if trimmed.is_empty() {
        return None;
    }
    if let Some(rest) = trimmed
        .strip_prefix("https://github.com/")
        .or_else(|| trimmed.strip_prefix("http://github.com/"))
        .or_else(|| trimmed.strip_prefix("github.com/"))
    {
        let parts: Vec<&str> = rest
            .trim_end_matches(".git")
            .split('/')
            .filter(|s| !s.is_empty())
            .collect();
        if parts.len() >= 2 && !rest.ends_with(".json") {
            return Some(format!("{}/{}", parts[0], parts[1]));
        }
        return None;
    }
    if !trimmed.contains("://") {
        let parts: Vec<&str> = trimmed.split('/').filter(|s| !s.is_empty()).collect();
        if parts.len() == 2 {
            return Some(format!("{}/{}", parts[0], parts[1]));
        }
    }
    None
}

fn http_client() -> Result<reqwest::Client, String> {
    reqwest::Client::builder()
        .user_agent(format!("KraftLauncher/{}", CURRENT_VERSION))
        .timeout(Duration::from_secs(20))
        .build()
        .map_err(|e| e.to_string())
}

fn pick_windows_asset(assets: &[Value]) -> Option<(String, String, Option<String>)> {
    // 1. Prefer compressed portable zip (~3 MB, 3-4x faster download!) -> raw portable exe -> installer
    let mut portable_zip: Option<(String, String)> = None;
    let mut portable_exe: Option<(String, String)> = None;
    let mut installer: Option<(String, String)> = None;
    let mut sha256_url: Option<String> = None;

    for a in assets {
        let name = a.get("name").and_then(|v| v.as_str()).unwrap_or("");
        let url = a
            .get("browser_download_url")
            .and_then(|v| v.as_str())
            .unwrap_or("");
        if name.is_empty() || url.is_empty() {
            continue;
        }
        let lower = name.to_lowercase();
        if lower.ends_with(".sha256") || lower == "sha256sums.txt" {
            sha256_url = Some(url.to_string());
            continue;
        }
        if lower.ends_with(".zip") && lower.contains("kraft-launcher") {
            portable_zip = Some((name.to_string(), url.to_string()));
        } else if lower.ends_with(".exe") {
            if lower.contains("setup") || lower.contains("installer") {
                if installer.is_none() {
                    installer = Some((name.to_string(), url.to_string()));
                }
            } else if portable_exe.is_none() || lower.contains("kraft-launcher") {
                portable_exe = Some((name.to_string(), url.to_string()));
            }
        } else if lower.ends_with(".msi") && installer.is_none() {
            installer = Some((name.to_string(), url.to_string()));
        }
    }

    let (name, url) = portable_zip.or(portable_exe).or(installer)?;
    Some((name, url, sha256_url))
}

async fn fetch_sha256_hint(client: &reqwest::Client, sha_url: &str, asset_name: &str) -> Option<String> {
    let resp = client.get(sha_url).send().await.ok()?;
    if !resp.status().is_success() {
        return None;
    }
    let text = resp.text().await.ok()?;
    let target_lower = asset_name.to_lowercase();
    let is_zip = target_lower.ends_with(".zip");
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let parts: Vec<&str> = trimmed.split_whitespace().collect();
        if let Some(first) = parts.first() {
            if first.len() == 64 && first.chars().all(|c| c.is_ascii_hexdigit()) {
                let lower_line = trimmed.to_lowercase();
                if parts.len() == 1
                    || lower_line.contains(&target_lower)
                    || (is_zip && lower_line.contains("kraft-launcher.exe"))
                {
                    return Some(first.to_lowercase());
                }
            }
        }
    }
    None
}

/// Checks GitHub Releases (`owner/repo`) OR a custom JSON manifest URL for a newer Kraft Launcher version.
pub async fn check_for_update(source_raw: &str) -> Result<LauncherUpdateInfo, String> {
    let source = source_raw.trim();
    if source.is_empty() {
        return Err(
            "Укажите GitHub-репозиторий (например, username/kraft-launcher) или URL манифеста обновлений."
                .into(),
        );
    }

    let client = http_client()?;

    if let Some(repo) = extract_github_repo(source) {
        let latest_url = format!("https://api.github.com/repos/{}/releases/latest", repo);
        let resp = client
            .get(&latest_url)
            .header("Accept", "application/vnd.github+json")
            .send()
            .await
            .map_err(|e| format!("Не удалось связаться с GitHub: {}", e))?;

        let release: Value = if resp.status().is_success() {
            resp.json().await.map_err(|e| e.to_string())?
        } else if resp.status().as_u16() == 404 {
            // Fallback to /releases?per_page=1 in case only pre-releases exist
            let list_url = format!("https://api.github.com/repos/{}/releases?per_page=1", repo);
            let r2 = client
                .get(&list_url)
                .header("Accept", "application/vnd.github+json")
                .send()
                .await
                .map_err(|e| format!("Не удалось связаться с GitHub: {}", e))?;
            if !r2.status().is_success() {
                return Err(format!(
                    "Релизы в репозитории '{}' не найдены (HTTP {}). Сначала запушь коммит или создай релиз.",
                    repo,
                    r2.status()
                ));
            }
            let arr: Vec<Value> = r2.json().await.map_err(|e| e.to_string())?;
            arr.into_iter().next().ok_or_else(|| {
                format!("В репозитории '{}' пока нет опубликованных релизов.", repo)
            })?
        } else {
            return Err(format!("GitHub API вернул HTTP {}", resp.status()));
        };

        let tag = release
            .get("tag_name")
            .and_then(|v| v.as_str())
            .unwrap_or("0.0.0")
            .trim()
            .to_string();
        let latest_clean = tag.trim_start_matches(['v', 'V']).to_string();
        let notes = release
            .get("body")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim()
            .to_string();
        let published_at = release
            .get("published_at")
            .and_then(|v| v.as_str())
            .map(|s| s.to_string());
        let html_url = release
            .get("html_url")
            .and_then(|v| v.as_str())
            .map(|s| s.to_string());
        let assets = release
            .get("assets")
            .and_then(|a| a.as_array())
            .cloned()
            .unwrap_or_default();

        let (asset_name, download_url, sha256) = if let Some((name, url, sha_url)) = pick_windows_asset(&assets) {
            let sha = if let Some(su) = sha_url {
                fetch_sha256_hint(&client, &su, &name).await
            } else {
                None
            };
            (Some(name), Some(url), sha)
        } else {
            (None, None, None)
        };

        let update_available = is_newer_version(CURRENT_VERSION, &latest_clean) && download_url.is_some();

        return Ok(LauncherUpdateInfo {
            current_version: CURRENT_VERSION.to_string(),
            latest_version: latest_clean,
            update_available,
            release_notes: notes,
            published_at,
            download_url,
            asset_name,
            sha256,
            release_page_url: html_url,
        });
    }

    // Direct JSON update manifest URL:
    // { "version": "0.2.1", "url": "https://.../kraft-launcher.exe", "notes": "...", "sha256": "..." }
    let resp = client
        .get(source)
        .send()
        .await
        .map_err(|e| format!("Ошибка загрузки манифеста обновлений: {}", e))?;
    if !resp.status().is_success() {
        return Err(format!("Сервер обновлений вернул HTTP {}", resp.status()));
    }
    let val: Value = resp
        .json()
        .await
        .map_err(|e| format!("Некорректный JSON обновлений: {}", e))?;

    let latest_raw = val
        .get("version")
        .and_then(|v| v.as_str())
        .ok_or_else(|| "В JSON обновлений отсутствует поле 'version'".to_string())?;
    let latest_clean = latest_raw.trim().trim_start_matches(['v', 'V']).to_string();
    let download_url = val
        .get("url")
        .or_else(|| val.get("downloadUrl"))
        .and_then(|v| v.as_str())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    let asset_name = val
        .get("filename")
        .or_else(|| val.get("assetName"))
        .and_then(|v| v.as_str())
        .map(|s| s.to_string())
        .or_else(|| {
            download_url
                .as_deref()
                .and_then(|u| u.rsplit('/').next())
                .map(|s| s.split('?').next().unwrap_or("kraft-launcher.exe").to_string())
        });
    let notes = val
        .get("notes")
        .or_else(|| val.get("releaseNotes"))
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    let sha256 = val
        .get("sha256")
        .and_then(|v| v.as_str())
        .map(|s| s.trim().to_lowercase())
        .filter(|s| s.len() == 64);
    let published_at = val
        .get("publishedAt")
        .or_else(|| val.get("pub_date"))
        .and_then(|v| v.as_str())
        .map(|s| s.to_string());

    let update_available = is_newer_version(CURRENT_VERSION, &latest_clean) && download_url.is_some();

    Ok(LauncherUpdateInfo {
        current_version: CURRENT_VERSION.to_string(),
        latest_version: latest_clean,
        update_available,
        release_notes: notes,
        published_at,
        download_url,
        asset_name,
        sha256,
        release_page_url: None,
    })
}

/// Fast parallel HTTP Range downloader (6 concurrent streams) with automatic single-stream fallback.
async fn download_bytes_fast(
    app: &AppHandle,
    client: &reqwest::Client,
    download_url: &str,
) -> Result<Vec<u8>, String> {
    const PARALLEL_STREAMS: u64 = 6;

    // Probe final URL, total size, and Range support via HEAD
    let head_info = match client.head(download_url).send().await {
        Ok(r) if r.status().is_success() => {
            let final_url = r.url().to_string();
            let total = r.content_length().unwrap_or(0);
            let supports_ranges = r
                .headers()
                .get(reqwest::header::ACCEPT_RANGES)
                .and_then(|v| v.to_str().ok())
                .map(|s| s.to_ascii_lowercase().contains("bytes"))
                .unwrap_or(false);
            Some((final_url, total, supports_ranges))
        }
        _ => None,
    };

    if let Some((final_url, total, true)) = head_info {
        if total >= 1_000_000 {
            let downloaded = Arc::new(AtomicU64::new(0));
            let dl_for_progress = downloaded.clone();
            let app_clone = app.clone();
            let progress_task = tokio::spawn(async move {
                let mut interval = tokio::time::interval(Duration::from_millis(120));
                loop {
                    interval.tick().await;
                    let cur = dl_for_progress.load(Ordering::Relaxed);
                    let pct = ((cur as f64 / total as f64) * 92.0).min(95.0) as f32;
                    let _ = app_clone.emit(
                        "update-progress",
                        UpdateProgressEvent {
                            stage: "downloading".into(),
                            message: format!(
                                "Быстрая загрузка (6 потоков): {:.1} / {:.1} МБ",
                                cur as f64 / (1024.0 * 1024.0),
                                total as f64 / (1024.0 * 1024.0)
                            ),
                            downloaded: cur,
                            total,
                            percent: pct,
                        },
                    );
                    if cur >= total {
                        break;
                    }
                }
            });

            let chunk_size = (total + PARALLEL_STREAMS - 1) / PARALLEL_STREAMS;
            let mut handles = Vec::with_capacity(PARALLEL_STREAMS as usize);
            for i in 0..PARALLEL_STREAMS {
                let start = i * chunk_size;
                if start >= total {
                    break;
                }
                let end = ((i + 1) * chunk_size - 1).min(total - 1);
                let c = client.clone();
                let u = final_url.clone();
                let dl = downloaded.clone();
                handles.push(tokio::spawn(async move {
                    let resp = c
                        .get(&u)
                        .header(reqwest::header::RANGE, format!("bytes={}-{}", start, end))
                        .send()
                        .await
                        .map_err(|e| format!("Ошибка потока {}: {}", i, e))?;
                    if resp.status() != reqwest::StatusCode::PARTIAL_CONTENT
                        && !resp.status().is_success()
                    {
                        return Err(format!("HTTP {} в потоке {}", resp.status(), i));
                    }
                    let mut buf = Vec::with_capacity((end - start + 1) as usize);
                    let mut stream = resp.bytes_stream();
                    while let Some(part) = stream.next().await {
                        let bytes = part.map_err(|e| format!("Обрыв потока {}: {}", i, e))?;
                        dl.fetch_add(bytes.len() as u64, Ordering::Relaxed);
                        buf.extend_from_slice(&bytes);
                    }
                    Ok::<Vec<u8>, String>(buf)
                }));
            }

            let mut parallel_ok = true;
            let mut assembled = Vec::with_capacity(total as usize);
            for h in handles {
                match h.await {
                    Ok(Ok(part)) => assembled.extend_from_slice(&part),
                    _ => {
                        parallel_ok = false;
                        break;
                    }
                }
            }
            progress_task.abort();
            if parallel_ok && assembled.len() as u64 == total {
                return Ok(assembled);
            }
        }
    }

    // Fallback: single-stream download
    let resp = client
        .get(download_url)
        .send()
        .await
        .map_err(|e| format!("Ошибка загрузки обновления: {}", e))?;
    if !resp.status().is_success() {
        return Err(format!("Ошибка загрузки обновления: HTTP {}", resp.status()));
    }

    let total = resp.content_length().unwrap_or(0);
    let mut stream = resp.bytes_stream();
    let mut buf = Vec::with_capacity(total as usize);
    let mut downloaded: u64 = 0;
    let mut last_emit = std::time::Instant::now();

    while let Some(chunk_res) = stream.next().await {
        let chunk = chunk_res.map_err(|e| format!("Обрыв загрузки обновления: {}", e))?;
        buf.extend_from_slice(&chunk);
        downloaded += chunk.len() as u64;

        if last_emit.elapsed() >= Duration::from_millis(120) {
            let pct = if total > 0 {
                ((downloaded as f64 / total as f64) * 92.0).min(95.0) as f32
            } else {
                50.0
            };
            let _ = app.emit(
                "update-progress",
                UpdateProgressEvent {
                    stage: "downloading".into(),
                    message: format!(
                        "Скачивание обновления: {:.1} МБ{}",
                        downloaded as f64 / (1024.0 * 1024.0),
                        if total > 0 {
                            format!(" / {:.1} МБ", total as f64 / (1024.0 * 1024.0))
                        } else {
                            String::new()
                        }
                    ),
                    downloaded,
                    total,
                    percent: pct,
                },
            );
            last_emit = std::time::Instant::now();
        }
    }
    Ok(buf)
}

/// Downloads the update binary with 6-stream parallel HTTP Range acceleration (+ compressed .zip support),
/// validates PE header + SHA-256, atomically swaps the running executable, and restarts the app.
pub async fn download_and_apply_update(
    app: &AppHandle,
    download_url: &str,
    asset_name: Option<&str>,
    expected_sha256: Option<&str>,
) -> Result<(), String> {
    let updates_dir = config::launcher_root().join("updates");
    fs::create_dir_all(&updates_dir).map_err(|e| e.to_string())?;

    let fname = asset_name
        .filter(|s| !s.trim().is_empty())
        .unwrap_or("kraft-launcher-new.exe");
    let safe_fname: String = fname
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || c == '.' || c == '-' || c == '_' { c } else { '_' })
        .collect();
    let is_zip = safe_fname.to_lowercase().ends_with(".zip");
    let final_name = if is_zip {
        "kraft-launcher.exe".to_string()
    } else {
        safe_fname.clone()
    };
    let staging_path = updates_dir.join(format!("staged-{}", final_name));

    let _ = app.emit(
        "update-progress",
        UpdateProgressEvent {
            stage: "downloading".into(),
            message: format!("Скачивание {}...", safe_fname),
            downloaded: 0,
            total: 0,
            percent: 2.0,
        },
    );

    let client = reqwest::Client::builder()
        .user_agent(format!("KraftLauncher/{}", CURRENT_VERSION))
        .timeout(Duration::from_secs(300))
        .build()
        .map_err(|e| e.to_string())?;

    let raw_bytes = download_bytes_fast(app, &client, download_url).await?;

    // If compressed .zip archive, extract kraft-launcher.exe in memory
    let payload_bytes: Vec<u8> = if is_zip {
        let _ = app.emit(
            "update-progress",
            UpdateProgressEvent {
                stage: "applying".into(),
                message: "Распаковка обновления...".into(),
                downloaded: raw_bytes.len() as u64,
                total: raw_bytes.len() as u64,
                percent: 96.0,
            },
        );
        let cursor = Cursor::new(raw_bytes);
        let mut archive = zip::ZipArchive::new(cursor)
            .map_err(|e| format!("Повреждённый архив обновления: {}", e))?;
        let mut exe_bytes = Vec::new();
        let mut found = false;
        for i in 0..archive.len() {
            let mut entry = archive.by_index(i).map_err(|e| e.to_string())?;
            if entry.name().to_lowercase().ends_with(".exe") {
                entry.read_to_end(&mut exe_bytes).map_err(|e| e.to_string())?;
                found = true;
                break;
            }
        }
        if !found {
            return Err("В архиве обновления не найден .exe файл.".into());
        }
        exe_bytes
    } else {
        raw_bytes
    };

    let downloaded = payload_bytes.len() as u64;
    let total = downloaded;

    // Basic integrity checks so a broken HTML error page or partial download never replaces our exe!
    let lower_name = final_name.to_lowercase();
    if downloaded < 500_000 {
        return Err("Скачанный файл обновления слишком маленький или повреждён.".into());
    }
    if lower_name.ends_with(".exe") && &payload_bytes[0..2] != b"MZ" {
        return Err("Скачанный файл не является корректным Windows .exe.".into());
    }
    if let Some(expected) = expected_sha256 {
        let mut hasher = Sha256::new();
        hasher.update(&payload_bytes);
        let actual = hex::encode(hasher.finalize());
        if !actual.eq_ignore_ascii_case(expected.trim()) {
            return Err("Контрольная сумма SHA-256 обновления не совпала.".into());
        }
    }

    let mut file = File::create(&staging_path).map_err(|e| e.to_string())?;
    file.write_all(&payload_bytes).map_err(|e| e.to_string())?;
    file.flush().map_err(|e| e.to_string())?;
    drop(file);

    let _ = app.emit(
        "update-progress",
        UpdateProgressEvent {
            stage: "applying".into(),
            message: "Установка обновления и перезапуск...".into(),
            downloaded,
            total,
            percent: 100.0,
        },
    );

    #[cfg(target_os = "windows")]
    {
        let is_installer = lower_name.ends_with(".msi")
            || lower_name.contains("setup")
            || lower_name.contains("installer");

        if is_installer {
            if lower_name.ends_with(".msi") {
                Command::new("msiexec")
                    .args(["/i", &staging_path.to_string_lossy()])
                    .spawn()
                    .map_err(|e| format!("Не удалось запустить установщик MSI: {}", e))?;
            } else {
                Command::new(&staging_path)
                    .spawn()
                    .map_err(|e| format!("Не удалось запустить установщик: {}", e))?;
            }
            app.exit(0);
            return Ok(());
        }

        // Portable self-replace using native Windows file rename (no PowerShell / scripts!)
        let current_exe: PathBuf = std::env::current_exe()
            .map_err(|e| format!("Не удалось определить путь к текущему .exe: {}", e))?;
        let mut bak_os = current_exe.as_os_str().to_os_string();
        bak_os.push(".old");
        let bak_path = PathBuf::from(bak_os);

        if bak_path.exists() {
            let _ = fs::remove_file(&bak_path);
        }
        fs::rename(&current_exe, &bak_path)
            .map_err(|e| format!("Не удалось подготовить замену .exe: {}", e))?;

        if let Err(e) = fs::rename(&staging_path, &current_exe) {
            if let Err(copy_err) = fs::copy(&staging_path, &current_exe) {
                let _ = fs::rename(&bak_path, &current_exe);
                return Err(format!(
                    "Не удалось скопировать новую версию .exe: {} / {}",
                    e, copy_err
                ));
            }
            let _ = fs::remove_file(&staging_path);
        }

        Command::new(&current_exe)
            .spawn()
            .map_err(|e| format!("Не удалось перезапустить лаунчер: {}", e))?;

        app.exit(0);
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_version_comparison() {
        assert!(is_newer_version("0.2.0", "0.2.1"));
        assert!(is_newer_version("0.2.0", "v0.2.10"));
        assert!(is_newer_version("0.2.9", "0.2.10"));
        assert!(is_newer_version("0.2.0", "0.3.0"));
        assert!(!is_newer_version("0.2.1", "0.2.1"));
        assert!(!is_newer_version("0.2.5", "0.2.4"));
    }

    #[test]
    fn test_github_repo_extraction() {
        assert_eq!(
            extract_github_repo("ragromid/kraft-launcher"),
            Some("ragromid/kraft-launcher".to_string())
        );
        assert_eq!(
            extract_github_repo("https://github.com/ragromid/kraft-launcher.git"),
            Some("ragromid/kraft-launcher".to_string())
        );
        assert_eq!(
            extract_github_repo("http://92.6.89.48:8080/update.json"),
            None
        );
    }
}
