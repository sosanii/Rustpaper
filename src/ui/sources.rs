use super::fetch;
use crate::{library::root, Result};
use serde_json::Value;
use std::{fs, io::Read, os::windows::process::CommandExt, path::PathBuf, process::Command};

const SOURCES: &[(&str, &str)] = &[
    ("3312932213", "ENDRAER/infinite_cube-WallpaperEngine"),
    ("1979606285", "BlacRyu/PS2-Menu-Wallpaper-Engine"),
    ("3081779174", "BlacRyu/Planetwalk-Wallpaper-Engine"),
    ("2944545942", "BlacRyu/muerta_menu"),
    (
        "2413308922",
        "BlacRyu/Wallpaper-Engine-Diablo-II-Resurrected-Wanderer",
    ),
    ("3350454609", "lucaslrodri/stalker-cat-livewallpaper"),
    ("2271074053", "ZeusOfTheCrows/we-amber-terminal"),
    ("2375639183", "Zutyosh/Galshi-revlolution-Wolves-wallpaper"),
    ("2679500094", "ozend/Shinra-Tensei-WPE"),
    ("3604242511", "Iemontine/Kobeni-Wallpaper"),
];
pub fn known(id: &str) -> Option<&'static str> {
    SOURCES.iter().find(|x| x.0 == id).map(|x| x.1)
}
pub fn valid(id: &str) -> bool {
    (7..=20).contains(&id.len()) && id.bytes().all(|b| b.is_ascii_digit())
}
fn steam(ids: &[&str]) -> Option<Vec<Value>> {
    let mut form = format!("itemcount={}", ids.len());
    for (i, id) in ids.iter().enumerate() {
        if !valid(id) {
            return None;
        }
        form.push_str(&format!("&publishedfileids[{i}]={id}"))
    }
    let data: Value = serde_json::from_slice(&fetch(&[
        "-d",
        &form,
        "https://api.steampowered.com/ISteamRemoteStorage/GetPublishedFileDetails/v1/",
    ])?)
    .ok()?;
    Some(
        data["response"]["publishedfiledetails"]
            .as_array()?
            .iter()
            .filter(|x| x["consumer_app_id"] == 431960 && x["result"] == 1)
            .cloned()
            .collect(),
    )
}
pub fn cards(q: &str) -> Option<Vec<(String, String)>> {
    let ids = if valid(q) {
        vec![q]
    } else {
        SOURCES.iter().map(|x| x.0).collect()
    };
    steam(&ids)?
        .iter()
        .filter_map(|x| {
            let id = x["publishedfileid"].as_str()?;
            let title = x["title"].as_str()?;
            if id != q && !title.to_lowercase().contains(&q.to_lowercase()) {
                return None;
            }
            let path = x["preview_url"]
                .as_str()?
                .strip_prefix("https://images.steamusercontent.com/ugc/")?
                .split('?')
                .next()?;
            Some((id.into(), format!("{path}\n{title}")))
        })
        .collect::<Vec<_>>()
        .into()
}
fn matches_id(bytes: &[u8], id: &str) -> bool {
    let Ok(v) = serde_json::from_slice::<Value>(bytes) else {
        return false;
    };
    (v["workshopid"] == id
        || v["workshopid"]
            .as_u64()
            .is_some_and(|n| n.to_string() == id))
        && matches!(
            v["type"]
                .as_str()
                .unwrap_or("")
                .to_ascii_lowercase()
                .as_str(),
            "scene" | "image" | "video"
        )
}
fn verify(path: &std::path::Path, id: &str) -> Result<()> {
    let mut z = zip::ZipArchive::new(fs::File::open(path)?)?;
    if z.len() > 15000 || z.index_for_name("wallpaper.json").is_some() {
        return Err("Недопустимый архив".into());
    }
    let mut size = 0u64;
    for i in 0..z.len() {
        let f = z.by_index_raw(i)?;
        size = size.saturating_add(f.size());
        if size > 512 << 20 || f.enclosed_name().is_none() {
            return Err("Недопустимый размер или путь в ZIP".into());
        }
    }
    let key = z
        .file_names()
        .filter(|s| *s == "project.json" || s.ends_with("/project.json"))
        .min_by_key(|s| s.len())
        .ok_or("Нет project.json")?
        .to_owned();
    let mut bytes = vec![];
    z.by_name(&key)?.take(1 << 20).read_to_end(&mut bytes)?;
    if !matches_id(&bytes, id) {
        return Err("ID или тип проекта не соответствует карточке".into());
    }
    Ok(())
}
fn resolve(id: &str) -> Result<String> {
    if let Some(repo) = known(id) {
        return Ok(repo.into());
    }
    let details = steam(&[id]).ok_or("Нет ответа Steam")?;
    let desc = details.first().ok_or("Работа недоступна")?["description"]
        .as_str()
        .unwrap_or("");
    let mirrors =
        regex::Regex::new(r"https://(gitlab.com|codeberg.org)/([a-zA-Z0-9_-]+/[a-zA-Z0-9_-]+)")?;
    for cap in mirrors.captures_iter(desc).take(3) {
        let host = &cap[1];
        let repo = &cap[2];
        let (raw, archive) = if host == "gitlab.com" {
            (
                format!("https://gitlab.com/{repo}/-/raw/HEAD/project.json"),
                format!("https://gitlab.com/{repo}/-/archive/HEAD/project.zip"),
            )
        } else {
            (
                format!("https://codeberg.org/{repo}/raw/branch/main/project.json"),
                format!("https://codeberg.org/{repo}/archive/main.zip"),
            )
        };
        if fetch(&[&raw]).is_some_and(|b| matches_id(&b, id)) {
            return Ok(archive);
        }
    }
    let re = regex::Regex::new(r"https://github\.com/([\w.-]+/[\w.-]+)")?;
    let mut repos: Vec<_> = re
        .captures_iter(desc)
        .take(4)
        .map(|x| x[1].to_owned())
        .collect();
    let mut limited = false;
    if !repos.iter().any(|repo| {
        fetch(&[&format!(
            "https://raw.githubusercontent.com/{repo}/HEAD/project.json"
        )])
        .is_some_and(|b| matches_id(&b, id))
    }) {
        repos.clear();
        if let Some(bytes) = fetch(&[
            "-A",
            "Wallpaper-Workshop",
            &format!("https://api.github.com/search/repositories?q={id}+in:readme&per_page=5"),
        ]) {
            let v: Value = serde_json::from_slice(&bytes)?;
            if let Some(items) = v["items"].as_array() {
                repos.extend(
                    items
                        .iter()
                        .filter_map(|x| x["full_name"].as_str().map(String::from)),
                )
            }
        } else {
            limited = true
        }
    }
    for repo in repos {
        if repo.split('/').any(|p| p == "." || p == "..") {
            continue;
        }
        if fetch(&[&format!(
            "https://raw.githubusercontent.com/{repo}/HEAD/project.json"
        )])
        .is_some_and(|b| matches_id(&b, id))
        {
            return Ok(repo);
        }
    }
    Err(if limited {
        "Поиск GitHub временно недоступен"
    } else {
        "Исходники не найдены. Можно открыть GGNTW или применить обложку."
    }
    .into())
}
pub fn download(id: &str) -> Result<PathBuf> {
    if !valid(id) {
        return Err("Неверный ID".into());
    }
    let dir = root().join("WorkshopCache");
    fs::create_dir_all(&dir)?;
    let path = dir.join(format!("{id}.zip"));
    if path.exists() && verify(&path, id).is_ok() {
        return Ok(path);
    }
    if let Some(p) = installed(id).or_else(|| local_zip(id)) {
        return Ok(p);
    }
    if let Some(repo) = known(id) {
        return browser(id, false)
            .or_else(|_| archive(id, &format!("https://codeload.github.com/{repo}/zip/HEAD")));
    }
    let (a, b) = std::thread::scope(|scope| {
        let v = scope.spawn(|| vs(id).map_err(|e| e.to_string()));
        let g = resolve(id).map_err(|e| e.to_string());
        (
            v.join()
                .unwrap_or_else(|_| Err("VSTHEMES недоступен".into())),
            g,
        )
    });
    let mut errors = vec![];
    for url in [
        a,
        b.map(|repo| {
            if repo.starts_with("https://") {
                repo
            } else {
                format!("https://codeload.github.com/{repo}/zip/HEAD")
            }
        }),
    ] {
        match url.and_then(|u| archive(id, &u).map_err(|e| e.to_string())) {
            Ok(p) => return Ok(p),
            Err(e) => errors.push(e),
        }
    }
    match browser(id, false) {
        Ok(path) => Ok(path),
        Err(e) => Err(format!("{} · {e}", errors.join(" · ")).into()),
    }
}
fn archive(id: &str, url: &str) -> Result<PathBuf> {
    let dir = root().join("WorkshopCache");
    let path = dir.join(format!("{id}.zip"));
    let tmp = dir.join(format!(
        "{id}-{}-{:?}.part",
        std::process::id(),
        std::thread::current().id()
    ));
    let status = Command::new(
        PathBuf::from(std::env::var_os("SystemRoot").ok_or("Windows")?).join("System32/curl.exe"),
    )
    .creation_flags(0x08000000)
    .args([
        "-q",
        "-fsS",
        "--max-time",
        "120",
        "--max-filesize",
        "209715200",
        "-o",
    ])
    .arg(&tmp)
    .arg(url)
    .status()?;
    let result = if status.success() {
        verify(&tmp, id).and_then(|_| Ok(fs::rename(&tmp, &path)?))
    } else {
        Err("Ошибка загрузки ZIP или размер больше 200 МБ".into())
    };
    if result.is_err() {
        let _ = fs::remove_file(tmp);
    }
    result?;
    Ok(path)
}
#[test]
fn validate() {
    assert!(matches_id(
        br#"{"workshopid":"123456789","type":"scene"}"#,
        "123456789"
    ));
    assert!(!matches_id(
        br#"{"workshopid":"123456789","type":"application"}"#,
        "123456789"
    ));
    assert!(!matches_id(
        br#"{"workshopid":"123456789","type":"scene"}"#,
        "123456780"
    ));
    assert!(!valid("../1234567"));
}
pub fn installed(id: &str) -> Option<PathBuf> {
    if !valid(id) {
        return None;
    }
    ["ProgramFiles", "ProgramFiles(x86)"]
        .iter()
        .filter_map(std::env::var_os)
        .map(|p| {
            PathBuf::from(p)
                .join("Steam/steamapps/workshop/content/431960")
                .join(id)
        })
        .find(|p| p.join("project.json").is_file())
}
fn local_zip(id: &str) -> Option<PathBuf> {
    fs::read_dir(PathBuf::from(std::env::var_os("USERPROFILE")?).join("Downloads"))
        .ok()?
        .flatten()
        .map(|f| f.path())
        .filter(|p| {
            p.extension().is_some_and(|s| s.eq_ignore_ascii_case("zip"))
                && p.file_stem()
                    .and_then(|s| s.to_str())
                    .is_some_and(|s| s.split(|c: char| !c.is_ascii_digit()).any(|n| n == id))
        })
        .find(|p| verify(p, id).is_ok())
}
pub fn vs_url(id: &str) -> String {
    format!("https://vsthemes.org/index.php?do=search&subaction=search&story={id}")
}
fn vs_links(html: &str) -> Vec<String> {
    let re =
        regex::Regex::new(r#"(?i)href=["'](?:https://vsthemes\.org)?(/[^"' <>]+)["']"#).unwrap();
    re.captures_iter(html)
        .map(|c| c[1].replace("&amp;", "&"))
        .filter(|p| !p.starts_with("//"))
        .map(|p| format!("https://vsthemes.org{p}"))
        .collect()
}
fn vs(id: &str) -> Result<String> {
    let get = |url: &str| {
        fetch(&["--connect-timeout", "5", "--max-time", "8", url])
            .map(|b| String::from_utf8_lossy(&b).into_owned())
    };
    let html = get(&vs_url(id)).ok_or("VSTHEMES недоступен")?;
    let links = vs_links(&html);
    let zip = |s: &String| s.contains(id) && s.to_lowercase().contains(".zip");
    if let Some(url) = links.iter().find(|s| zip(s)) {
        return Ok(url.clone());
    }
    for url in links
        .iter()
        .filter(|s| s.contains("wallpaper") && s.ends_with(".html"))
        .take(4)
    {
        if let Some(body) = get(url) {
            if !body.contains(id) {
                continue;
            }
            if let Some(link) = vs_links(&body)
                .into_iter()
                .find(|s| zip(s) || s.contains("/engine/download.php?id="))
            {
                return Ok(link);
            }
        }
    }
    Err("VSTHEMES не дал прямую ссылку".into())
}
pub fn cover(id: &str) -> Result<PathBuf> {
    let details = steam(&[id]).ok_or("Steam недоступен")?;
    let url = details
        .first()
        .and_then(|v| v["preview_url"].as_str())
        .filter(|s| s.starts_with("https://images.steamusercontent.com/ugc/"))
        .ok_or("Нет обложки Steam")?;
    let bytes = fetch(&["--max-filesize", "25000000", url]).ok_or("Обложка недоступна")?;
    let mut reader = image::ImageReader::new(std::io::Cursor::new(bytes)).with_guessed_format()?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(8192);
    limits.max_image_height = Some(8192);
    limits.max_alloc = Some(160 << 20);
    reader.limits(limits);
    let img = reader.decode()?;
    let dir = root().join("WorkshopCache");
    fs::create_dir_all(&dir)?;
    let path = dir.join(format!("Steam Preview {id}.png"));
    img.save(&path)?;
    Ok(path)
}
#[test]
fn vs_parser() {
    assert_eq!(
        vs_links(
            r#"<a href="/engine/download.php?id=12&amp;key=ab">x</a><a href="https://invalid.org/b.zip">"#
        ),
        vec!["https://vsthemes.org/engine/download.php?id=12&key=ab"]
    );
}

pub fn browser(id: &str, show: bool) -> Result<PathBuf> {
    if !valid(id) {
        return Err("Неверный ID".into());
    }
    let dir = root().join("WorkshopCache");
    let runtime = root().join("WebView2-1.0.2903.40");
    fs::create_dir_all(&dir)?;
    fs::create_dir_all(&runtime)?;
    for (name, data) in [
        (
            "Workshop.exe",
            include_bytes!("../webview/Workshop.exe").as_slice(),
        ),
        (
            "WebView2Loader.dll",
            include_bytes!("../webview/WebView2Loader.dll").as_slice(),
        ),
        (
            "Microsoft.Web.WebView2.Core.dll",
            include_bytes!("../webview/Microsoft.Web.WebView2.Core.dll").as_slice(),
        ),
        (
            "Microsoft.Web.WebView2.WinForms.dll",
            include_bytes!("../webview/Microsoft.Web.WebView2.WinForms.dll").as_slice(),
        ),
        (
            "LICENSE.txt",
            include_bytes!("../webview/LICENSE.txt").as_slice(),
        ),
        (
            "NOTICE.txt",
            include_bytes!("../webview/NOTICE.txt").as_slice(),
        ),
    ] {
        let file = runtime.join(name);
        if fs::read(&file).ok().as_deref() != Some(data) {
            fs::write(&file, data)?;
        }
    }
    let url = if show {
        vs_url(id)
    } else {
        known(id)
            .map(|r| format!("https://codeload.github.com/{r}/zip/HEAD"))
            .unwrap_or_else(|| vs_url(id))
    };
    let tmp = dir.join(format!(
        "web-{}-{:?}-{id}.zip",
        std::process::id(),
        std::thread::current().id()
    ));
    let path = dir.join(format!("{id}.zip"));
    let out = Command::new(runtime.join("Workshop.exe"))
        .current_dir(&runtime)
        .creation_flags(0x08000000)
        .arg(id)
        .arg(url)
        .arg(&tmp)
        .arg(if show { "show" } else { "auto" })
        .output()?;
    let res = if out.status.success() {
        verify(&tmp, id).and_then(|_| Ok(fs::rename(&tmp, &path)?))
    } else {
        Err(match out.status.code() {
            Some(1) => "Окно закрыто без загрузки",
            Some(2) => "WebView2 не получил проект с сайта",
            Some(3) => "Загрузка ZIP прервана",
            Some(5) => "Сайт не ответил в WebView2",
            _ => "Ошибка запуска WebView2",
        }
        .into())
    };
    if res.is_err() {
        let _ = fs::remove_file(tmp);
    }
    res?;
    Ok(path)
}
