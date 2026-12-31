use crate::config::runtimes_root;
use crate::models::{JavaInstallation, LaunchProgressEvent};
use futures_util::StreamExt;
use std::collections::HashSet;
use std::fs::{self, File};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::process::Command;
use tauri::{AppHandle, Emitter};
use zip::ZipArchive;

#[cfg(target_os = "windows")]
use std::os::windows::process::CommandExt;

#[cfg(target_os = "windows")]
const CREATE_NO_WINDOW: u32 = 0x08000000;

pub fn required_java_for_mc(mc_version: &str, json_java_major: Option<u32>) -> u32 {
    if let Some(m) = json_java_major {
        return m;
    }
    let parts: Vec<u32> = mc_version
        .split(|c: char| !c.is_ascii_digit())
        .filter(|s| !s.is_empty())
        .filter_map(|s| s.parse::<u32>().ok())
        .collect();

    if parts.is_empty() {
        return 21;
    }
    // Year-based 26.x+ requires Java 25
    if parts[0] >= 26 {
        return 25;
    }
    if parts[0] == 1 && parts.len() >= 2 {
        let minor = parts[1];
        let patch = parts.get(2).copied().unwrap_or(0);
        if minor >= 21 || (minor == 20 && patch >= 5) {
            return 21;
        } else if minor >= 18 {
            return 17;
        } else if minor == 17 {
            return 16;
        } else {
            return 8;
        }
    }
    21
}

pub fn probe_java_binary(java_exe: &Path, source: &str) -> Option<JavaInstallation> {
    if !java_exe.exists() {
        return None;
    }
    let mut cmd = Command::new(java_exe);
    cmd.arg("-version");
    #[cfg(target_os = "windows")]
    cmd.creation_flags(CREATE_NO_WINDOW);

    let out = cmd.output().ok()?;
    let stderr = String::from_utf8_lossy(&out.stderr);
    let stdout = String::from_utf8_lossy(&out.stdout);
    let combined = format!("{}\n{}", stderr, stdout);

    let first_line = combined.lines().next()?.trim().to_string();
    // Parse version inside quotes: java version "25.0.5" or openjdk version "1.8.0_402"
    let quoted = combined.split('"').nth(1)?;
    let major = if let Some(rest) = quoted.strip_prefix("1.") {
        rest.split('.').next()?.parse::<u32>().ok()?
    } else {
        quoted
            .split(|c: char| !c.is_ascii_digit())
            .next()?
            .parse::<u32>()
            .ok()?
    };

    Some(JavaInstallation {
        major,
        version_string: format!("{} ({})", quoted, first_line),
        path: java_exe.to_string_lossy().to_string(),
        source: source.to_string(),
    })
}

pub fn discover_java_installations() -> Vec<JavaInstallation> {
    let mut candidates: Vec<(PathBuf, &'static str)> = Vec::new();

    // 1. KraftLauncher managed runtimes
    let rt = runtimes_root();
    if let Ok(entries) = fs::read_dir(&rt) {
        for e in entries.flatten() {
            let p = e.path();
            if p.is_dir() {
                let direct = p.join("bin").join("java.exe");
                if direct.exists() {
                    candidates.push((direct, "KraftLauncher"));
                }
                if let Ok(sub) = fs::read_dir(&p) {
                    for s in sub.flatten() {
                        let nested = s.path().join("bin").join("java.exe");
                        if nested.exists() {
                            candidates.push((nested, "KraftLauncher"));
                        }
                    }
                }
            }
        }
    }

    // 2. Standard Windows JDK/JRE folders
    for (base, src) in [
        (PathBuf::from(r"C:\Program Files\Java"), "System"),
        (PathBuf::from(r"C:\Program Files\Eclipse Adoptium"), "Adoptium"),
        (PathBuf::from(r"C:\Program Files\AdoptOpenJDK"), "AdoptOpenJDK"),
        (PathBuf::from(r"C:\Program Files\Microsoft"), "Microsoft JDK"),
        (PathBuf::from(r"C:\Program Files\Zulu"), "Zulu"),
    ] {
        if let Ok(entries) = fs::read_dir(&base) {
            for e in entries.flatten() {
                let java = e.path().join("bin").join("java.exe");
                if java.exists() {
                    candidates.push((java, src));
                }
            }
        }
    }

    // 3. Official .minecraft runtime folder
    if let Some(roaming) = dirs::data_dir() {
        let mc_rt = roaming.join(".minecraft").join("runtime");
        if let Ok(entries) = fs::read_dir(&mc_rt) {
            for e in entries.flatten() {
                let j1 = e
                    .path()
                    .join("windows-x64")
                    .join(e.file_name())
                    .join("bin")
                    .join("java.exe");
                if j1.exists() {
                    candidates.push((j1, "Mojang Runtime"));
                }
            }
        }
    }

    // 4. PATH java
    if let Ok(path_var) = std::env::var("PATH") {
        for dir in std::env::split_paths(&path_var) {
            let j = dir.join("java.exe");
            if j.exists() {
                candidates.push((j, "PATH"));
            }
        }
    }

    let mut seen = HashSet::new();
    let mut results = Vec::new();
    for (p, src) in candidates {
        let canon = fs::canonicalize(&p).unwrap_or(p);
        let key = canon.to_string_lossy().to_lowercase();
        if seen.insert(key) {
            if let Some(info) = probe_java_binary(&canon, src) {
                results.push(info);
            }
        }
    }

    results.sort_by(|a, b| b.major.cmp(&a.major));
    results
}

pub fn find_java_for_major(major: u32) -> Option<JavaInstallation> {
    let all = discover_java_installations();
    // Exact match first
    if let Some(exact) = all.iter().find(|j| j.major == major) {
        return Some(exact.clone());
    }
    // For Java 16, 17 works fine; for 17+, newer LTS sometimes works only if requested, so prefer exact
    if major == 16 {
        if let Some(j17) = all.iter().find(|j| j.major == 17) {
            return Some(j17.clone());
        }
    }
    None
}

pub async fn install_adoptium_java(
    app: Option<&AppHandle>,
    major: u32,
) -> Result<JavaInstallation, String> {
    let dest_dir = runtimes_root().join(format!("java-{}", major));
    fs::create_dir_all(&dest_dir).map_err(|e| e.to_string())?;

    let emit = |stage: &str, msg: String, cur: u64, tot: u64| {
        if let Some(a) = app {
            let pct = if tot > 0 {
                (cur as f32 / tot as f32) * 100.0
            } else {
                0.0
            };
            let _ = a.emit(
                "launch-progress",
                LaunchProgressEvent {
                    stage: stage.to_string(),
                    message: msg,
                    current: cur,
                    total: tot,
                    percent: pct,
                },
            );
        }
    };

    emit(
        "java",
        format!("Загрузка Adoptium Temurin Java {} (Windows x64)...", major),
        0,
        100,
    );

    let url = format!(
        "https://api.adoptium.net/v3/binary/latest/{}/ga/windows/x64/jre/hotspot/normal/eclipse",
        major
    );

    let client = reqwest::Client::builder()
        .user_agent("KraftLauncher/0.1")
        .build()
        .map_err(|e| e.to_string())?;

    let resp = client
        .get(&url)
        .send()
        .await
        .map_err(|e| format!("Ошибка запроса Adoptium API: {}", e))?;

    if !resp.status().is_success() {
        return Err(format!(
            "Adoptium вернул HTTP {} для Java {}",
            resp.status(),
            major
        ));
    }

    let total = resp.content_length().unwrap_or(0);
    let zip_path = dest_dir.join(format!("temurin-{}.zip", major));
    let mut file = File::create(&zip_path).map_err(|e| e.to_string())?;
    let mut downloaded: u64 = 0;
    let mut stream = resp.bytes_stream();

    while let Some(chunk) = stream.next().await {
        let data = chunk.map_err(|e| e.to_string())?;
        file.write_all(&data).map_err(|e| e.to_string())?;
        downloaded += data.len() as u64;
        if total > 0 && (downloaded % (512 * 1024) < data.len() as u64 || downloaded == total) {
            emit(
                "java",
                format!(
                    "Скачивание Java {}: {:.1} / {:.1} МБ",
                    major,
                    downloaded as f64 / 1_048_576.0,
                    total as f64 / 1_048_576.0
                ),
                downloaded,
                total,
            );
        }
    }
    drop(file);

    emit("java", format!("Распаковка Java {}...", major), 95, 100);

    // Extract zip synchronously in blocking task
    let zip_clone = zip_path.clone();
    let dest_clone = dest_dir.clone();
    tokio::task::spawn_blocking(move || -> Result<(), String> {
        let f = File::open(&zip_clone).map_err(|e| e.to_string())?;
        let mut archive = ZipArchive::new(f).map_err(|e| e.to_string())?;
        for i in 0..archive.len() {
            let mut entry = archive.by_index(i).map_err(|e| e.to_string())?;
            let Some(enclosed) = entry.enclosed_name().map(|p| p.to_path_buf()) else {
                continue;
            };
            let out_path = dest_clone.join(enclosed);
            if entry.is_dir() {
                fs::create_dir_all(&out_path).map_err(|e| e.to_string())?;
            } else {
                if let Some(parent) = out_path.parent() {
                    fs::create_dir_all(parent).map_err(|e| e.to_string())?;
                }
                let mut outfile = File::create(&out_path).map_err(|e| e.to_string())?;
                io::copy(&mut entry, &mut outfile).map_err(|e| e.to_string())?;
            }
        }
        let _ = fs::remove_file(&zip_clone);
        Ok(())
    })
    .await
    .map_err(|e| e.to_string())??;

    // Locate extracted java.exe
    let found = find_java_exe_in_dir(&dest_dir)
        .ok_or_else(|| format!("java.exe не найден после распаковки Java {}", major))?;

    emit("java", format!("Java {} установлена", major), 100, 100);

    probe_java_binary(&found, "KraftLauncher")
        .ok_or_else(|| format!("Не удалось проверить установленную Java {}", major))
}

fn find_java_exe_in_dir(dir: &Path) -> Option<PathBuf> {
    let direct = dir.join("bin").join("java.exe");
    if direct.exists() {
        return Some(direct);
    }
    if let Ok(entries) = fs::read_dir(dir) {
        for e in entries.flatten() {
            let nested = e.path().join("bin").join("java.exe");
            if nested.exists() {
                return Some(nested);
            }
        }
    }
    None
}
