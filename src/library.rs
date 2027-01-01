use crate::{scene, Result};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    fs::{self, File},
    io::{Read, Write},
    path::{Path, PathBuf},
};
use zip::{write::SimpleFileOptions, ZipArchive, ZipWriter};
pub fn root() -> PathBuf {
    PathBuf::from(std::env::var_os("LOCALAPPDATA").unwrap()).join("Wallpaper")
}
pub fn default_zip() -> PathBuf {
    PathBuf::from(std::env::var_os("USERPROFILE").unwrap())
        .join("Downloads/3750813609_VSTHEMES-ORG.zip")
}
pub fn save(path: &Path, obj: &impl Serialize) -> Result<()> {
    let tmp = path.with_extension(format!("{}.tmp", std::process::id()));
    fs::write(&tmp, serde_json::to_vec_pretty(obj)?)?;
    fs::rename(tmp, path)?;
    Ok(())
}
#[derive(Clone, Serialize, Deserialize, Debug, PartialEq)]
#[serde(default)]
pub struct Style {
    pub clock: bool,
    #[serde(rename = "24h")]
    pub military: bool,
    pub sound: bool,
    pub volume: u32,
    pub weather: bool,
    pub birds: bool,
    pub leaves: bool,
    pub flash: bool,
    pub rain: f32,
    pub fog: f32,
    pub brightness: f32,
    pub contrast: f32,
    pub saturation: f32,
    pub speed: f32,
    pub parallax: f32,
    pub mouse_enabled: bool,
    pub zoom: f32,
    pub fit: u32,
    pub size: f32,
    pub y: f32,
    pub x: f32,
    pub opacity: f32,
    pub tint: [u8; 3],
    pub original: bool,
    pub quality: u32,
    pub scripts: bool,
    pub reactive: bool,
    pub response: f32,
    pub props: Value,
}
impl Default for Style {
    fn default() -> Self {
        Self {
            clock: true,
            military: false,
            sound: false,
            volume: 50,
            weather: true,
            birds: true,
            leaves: true,
            flash: true,
            rain: 1.,
            fog: 1.,
            brightness: 1.,
            contrast: 1.,
            saturation: 1.,
            speed: 1.,
            parallax: 1.,
            mouse_enabled: true,
            zoom: 1.,
            fit: 0,
            size: 1.,
            y: 0.32,
            x: 0.5,
            opacity: 1.,
            tint: [255; 3],
            original: true,
            quality: 1920,
            scripts: true,
            reactive: false,
            response: 0.25,
            props: serde_json::json!({}),
        }
    }
}
#[derive(Clone, Serialize, Deserialize, Default, Debug)]
#[serde(default)]
pub struct Item {
    pub id: String,
    pub title: String,
    pub kind: String,
    pub ext: String,
    pub style: Style,
    pub favorite: bool,
    pub listed: bool,
    pub preset: Option<Style>,
    pub schema: Value,
    pub audio_key: String,
}
impl Item {
    pub fn dir(&self) -> PathBuf {
        root().join("library").join(&self.id)
    }
    pub fn file(&self) -> PathBuf {
        self.dir().join(format!("source.{}", self.ext))
    }
    pub fn label(&self) -> &str {
        match self.kind.as_str() {
            "temple" => "Сцена · адаптация",
            "layer" => "Сцена · один слой",
            "scene" => "Сцена · GLSL",
            "poster" => "Только превью",
            "video" => "Видео · без звука",
            "gif" => "Анимация GIF",
            _ => "Изображение",
        }
    }
    pub fn load(&self) -> Result<scene::Scene> {
        let mut s = match self.kind.as_str() {
            "temple" => scene::load(&self.file())?,
            "scene" | "layer" => {
                let package = self.style.original.then(|| scene::package(&self.file()).ok()).flatten();
                let background = match &package {
                    Some((_, pkg)) => scene::background_from(pkg),
                    None => scene::background(&self.file()),
                };
                let layer = if self.kind == "layer" {
                    background?
                } else {
                    background.unwrap_or(scene::Layer {
                        w: 1, h: 1, format: glow::RGBA, data: vec![0; 4],
                    })
                };
                let mut s = scene::flat(layer)?;
                s.package = package;
                s
            }
            "video" => scene::flat(crate::video::Video::open(&self.file())?.first()?)?,
            _ => scene::picture(&self.file())?,
        };
        if self.kind == "scene" {
            s.audio = self.audio_key.clone();
        }
        s.clock = self.style.clock;
        s.military = self.style.military;
        Ok(s)
    }
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Library {
    pub items: Vec<Item>,
    pub current: String,
    pub fps: u32,
    pub auto: bool,
    pub interval: u32,
    pub shuffle: bool,
    pub battery: bool,
    pub playlist: bool,
    pub monitor: usize,
    pub rules: Vec<(String, u8)>,
}
impl Default for Library {
    fn default() -> Self {
        Self {
            items: vec![],
            current: String::new(),
            fps: 30,
            auto: true,
            interval: 300,
            shuffle: false,
            battery: false,
            playlist: false,
            monitor: 0,
            rules: vec![],
        }
    }
}
impl Library {
    pub fn read() -> Result<Self> {
        let file = root().join("library.json");
        if file.exists() {
            let mut lib: Library = serde_json::from_slice(&fs::read(file)?)?;
            for it in &mut lib.items {
                if it.ext == "zip" && it.schema.is_null() {
                    if let Ok((props, sound)) = crate::graph::inspect(&it.file()) {
                        it.audio_key = sound;
                        it.schema = props;
                        if it.kind == "layer" {
                            it.kind = "scene".into()
                        }
                    }
                }
            }
            return Ok(lib);
        }
        let mut lib = Self::default();
        if default_zip().is_file() {
            let mut it = import(&default_zip())?;
            if let Ok(b) = fs::read(root().join("settings.json")) {
                if let Ok(v) = serde_json::from_slice::<serde_json::Value>(&b) {
                    lib.fps = v["fps"].as_u64().unwrap_or(30).clamp(1, 120) as u32;
                    lib.auto = v["auto"].as_bool().unwrap_or(true);
                    it.style = serde_json::from_value(v).unwrap_or_default();
                }
            }
            lib.current = it.id.clone();
            lib.items.push(it);
        }
        lib.store()?;
        Ok(lib)
    }
    pub fn store(&self) -> Result<()> {
        fs::create_dir_all(root())?;
        save(&root().join("library.json"), self)
    }
    pub fn selected(&self) -> Option<&Item> {
        self.items
            .iter()
            .find(|x| x.id == self.current)
            .or(self.items.first())
    }
    pub fn step(&mut self, back: bool) {
        let mut items: Vec<_> = self
            .items
            .iter()
            .filter(|x| !self.playlist || x.listed)
            .collect();
        if items.is_empty() {
            items = self.items.iter().collect()
        }
        let n = items.len();
        if n == 0 {
            return;
        }
        let pos = items.iter().position(|x| x.id == self.current);
        let offset = if back {
            n - 1
        } else if self.shuffle && n > 1 {
            1 + stamp() as usize % (n - 1)
        } else {
            1
        };
        self.current = items[pos.map_or(0, |p| (p + offset) % n)].id.clone();
    }
}
fn stamp() -> u128 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos()
}
fn extension(p: &Path) -> String {
    p.extension()
        .unwrap_or_default()
        .to_string_lossy()
        .to_ascii_lowercase()
}
fn kind(ext: &str) -> Result<&'static str> {
    Ok(match ext {
        "png" | "jpeg" | "jpg" | "bmp" | "webp" => "image",
        "gif" => "gif",
        "mp4" | "wmv" | "mov" | "m4v" | "webm" => "video",
        "zip" => "layer",
        _ => return Err("Формат не поддерживается".into()),
    })
}
fn copy(mut r: impl Read, mut w: impl Write, limit: u64) -> Result<()> {
    if std::io::copy(&mut r.by_ref().take(limit + 1), &mut w)? > limit {
        return Err("Превышен размер файла".into());
    }
    Ok(())
}
fn entry(z: &mut ZipArchive<File>, key: &str, max: u64) -> Result<Vec<u8>> {
    let mut b = vec![];
    copy(z.by_name(key)?, &mut b, max)?;
    Ok(b)
}
fn safe(name: &str) -> Result<&str> {
    if name.is_empty()
        || name.contains(['\\', ':'])
        || name
            .split('/')
            .any(|s| s.is_empty() || s == ".." || s == ".")
    {
        return Err("Недопустимый путь проекта".into());
    }
    Ok(name)
}
const MAX: u64 = 4 << 30;
fn pack_scene(dest: &Path, json: &[u8], pkg: impl Read, poster: Option<&[u8]>) -> Result<()> {
    let mut z = ZipWriter::new(File::create(dest)?);
    let opts = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
    z.start_file("project.json", opts)?;
    z.write_all(json)?;
    z.start_file("scene.pkg", opts)?;
    copy(pkg, &mut z, 256 << 20)?;
    if let Some(b) = poster {
        z.start_file("preview.jpg", opts)?;
        z.write_all(b)?;
    }
    z.finish()?;
    Ok(())
}
pub fn import(path: &Path) -> Result<Item> {
    let mut it = Item {
        id: format!("{}-{}", stamp(), std::process::id()),
        title: path
            .file_stem()
            .unwrap_or_default()
            .to_string_lossy()
            .into(),
        ext: extension(path),
        ..Default::default()
    };
    fs::create_dir_all(root().join("library"))?;
    fs::create_dir(it.dir())?;
    let dir = it.dir();
    let res = install(path, &mut it);
    if let Err(e) = res {
        for f in fs::read_dir(&dir)?.flatten() {
            let _ = fs::remove_file(f.path());
        }
        let _ = fs::remove_dir(dir);
        return Err(e);
    }
    Ok(it)
}
fn install(path: &Path, it: &mut Item) -> Result<()> {
    let mut preview = None;
    let mut custom = false;
    if matches!(it.ext.as_str(), "glb" | "obj" | "mdl") && !path.is_dir() {
        let model = format!("model.{}", it.ext);
        let project =
            serde_json::json!({"title":it.title,"type":"scene","file":"scene.json","version":3});
        let doc = serde_json::json!({"general":{"clearcolor":"0.03 0.05 0.10","orthogonalprojection":{"width":1280,"height":720}},"objects":[{"model":model,"name":"Mesh","origin":"640 360 0","size":"560 560","angles":"0.24 0 0","spin":0.45}]});
        let pkg = loose_scene(|k, max| {
            if k == "scene.json" {
                Ok(serde_json::to_vec(&doc)?)
            } else if k == model {
                let mut bytes = vec![];
                copy(File::open(path)?, &mut bytes, max)?;
                Ok(bytes)
            } else {
                Err("Missing asset".into())
            }
        })?;
        it.ext = "zip".into();
        pack_scene(
            &it.file(),
            &serde_json::to_vec(&project)?,
            pkg.as_slice(),
            None,
        )?;
    } else if it.ext == "zip" || it.ext == "json" || path.is_dir() {
        let mut zip = if it.ext == "zip" {
            Some(ZipArchive::new(File::open(path)?)?)
        } else {
            None
        };
        let folder = if path.is_dir() {
            path
        } else {
            path.parent().unwrap_or(Path::new("."))
        };
        let prefix = if let Some(z) = &zip {
            z.file_names()
                .filter_map(|s| s.strip_suffix("project.json"))
                .filter(|s| s.is_empty() || s.ends_with('/'))
                .min_by_key(|s| s.len())
                .unwrap_or("")
                .to_owned()
        } else {
            String::new()
        };
        let read = |zip: &mut Option<ZipArchive<File>>, key: &str, max: u64| -> Result<Vec<u8>> {
            safe(key)?;
            if let Some(z) = zip {
                entry(z, &format!("{prefix}{key}"), max)
            } else {
                let file = folder.join(key).canonicalize()?;
                if !file.starts_with(folder.canonicalize()?) {
                    return Err("Файл вне папки проекта".into());
                }
                let mut v = vec![];
                copy(File::open(file)?, &mut v, max)?;
                Ok(v)
            }
        };
        if let Some(z) = zip
            .as_mut()
            .filter(|z| z.index_for_name("wallpaper.json").is_some())
        {
            let meta: Item = serde_json::from_slice(&entry(z, "wallpaper.json", 1 << 20)?)?;
            kind(&meta.ext)?;
            it.title = meta.title;
            it.ext = meta.ext;
            it.style = meta.style;
            it.preset = meta.preset;
            it.favorite = meta.favorite;
            custom = true;
            if it.ext == "zip" {
                let json = entry(z, "project.json", 1 << 20)?;
                preview = entry(z, "preview.jpg", 32 << 20).ok();
                pack_scene(
                    &it.file(),
                    &json,
                    z.by_name("scene.pkg")?,
                    preview.as_deref(),
                )?;
            } else {
                copy(
                    z.by_name(&format!("source.{}", it.ext))?,
                    File::create(it.file())?,
                    MAX,
                )?;
            }
            if meta.kind == "poster" {
                it.kind = meta.kind;
            }
        } else {
            let json = read(&mut zip, "project.json", 1 << 20)?;
            let project: serde_json::Value = serde_json::from_slice(&json)?;
            if let Some(title) = project["title"].as_str() {
                it.title = title.into()
            }
            preview = read(
                &mut zip,
                project["preview"].as_str().unwrap_or("preview.jpg"),
                32 << 20,
            )
            .ok();
            match project["type"].as_str().unwrap_or("").to_ascii_lowercase().as_str(){
 "scene"=>{it.ext="zip".into();let pkg=match read(&mut zip,"scene.pkg",256<<20){Ok(pkg)=>pkg,Err(_)=>loose_scene(|key,limit|read(&mut zip,key,limit))?};
 pack_scene(&it.file(),&json,pkg.as_slice(),preview.as_deref())?;}
 "video"|"image"=>{
 let key=safe(project["file"].as_str().ok_or("Не указан файл")?)?;it.ext=extension(Path::new(key));kind(&it.ext)?;
 if let Some(z)=&mut zip{copy(z.by_name(&format!("{prefix}{key}"))?,File::create(it.file())?,MAX)?}else{
 let src=folder.join(key).canonicalize()?;if !src.starts_with(folder.canonicalize()?){return Err("Файл вне проекта".into())}
 copy(File::open(src)?,File::create(it.file())?,MAX)?}
 }
 _=>return Err("Поддерживаются проекты Scene, Image и Video. Web и Application не запускаются.".into())
 }
        }
    } else {
        kind(&it.ext)?;
        copy(File::open(path)?, File::create(it.file())?, MAX)?
    }
    if it.kind != "poster" {
        it.kind = kind(&it.ext)?.into()
    }
    let thumb = if it.ext == "zip" {
        let mut z = ZipArchive::new(File::open(it.file())?)?;
        let project: serde_json::Value =
            serde_json::from_slice(&entry(&mut z, "project.json", 1 << 20)?)?;
        if preview.is_none() {
            preview = entry(&mut z, "preview.jpg", 32 << 20).ok()
        }
        it.schema = project["general"]["properties"].clone();
        if project["workshopid"] == "3750813609" {
            it.kind = "temple".into();
            let s = scene::load(&it.file())?;
            if !custom {
                it.style.clock = s.clock;
                it.style.military = s.military;
            }
        } else if let Ok((_, sound)) = crate::graph::inspect(&it.file()) {
            it.audio_key = sound;
            it.kind = "scene".into();
        } else if scene::background(&it.file()).is_err() {
            let b = preview
                .as_ref()
                .ok_or("Не найден поддерживаемый слой или превью")?;
            let img = image::load_from_memory(b)?;
            fs::remove_file(it.file())?;
            it.kind = "poster".into();
            it.ext = "png".into();
            img.save(it.file())?;
        }
        preview
            .as_deref()
            .and_then(|b| image::load_from_memory(b).ok())
    } else if it.kind == "video" {
        let l = crate::video::Video::open(&it.file())?.first()?;
        image::RgbaImage::from_raw(l.w as _, l.h as _, l.data).map(image::DynamicImage::ImageRgba8)
    } else {
        let img = image::open(it.file())?;
        if img.width() > 8192 || img.height() > 8192 {
            return Err("Максимум 8192 px".into());
        }
        Some(img)
    };
    if !custom && it.kind != "temple" {
        it.style.clock = false;
        it.style.weather = false;
        it.style.parallax = if it.kind == "scene" { 1. } else { 0. };
    }
    if let Some(img) = thumb {
        img.resize_to_fill(512, 288, image::imageops::FilterType::Triangle)
            .to_rgb8()
            .save(it.dir().join("thumb.jpg"))?;
    }
    Ok(())
}
pub fn export(it: &Item, path: &Path) -> Result<()> {
    if path.exists() && path.canonicalize()? == it.file().canonicalize()? {
        return Err("Выберите другое имя".into());
    }
    let tmp = path.with_extension(format!("{}.part", stamp()));
    let mut z = ZipWriter::new(File::create_new(&tmp)?);
    let opts = SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Stored)
        .large_file(true);
    z.start_file("wallpaper.json", opts)?;
    z.write_all(&serde_json::to_vec_pretty(it)?)?;
    let mut project = if it.ext == "zip" {
        let mut src = ZipArchive::new(File::open(it.file())?)?;
        let mut meta: serde_json::Value =
            serde_json::from_slice(&entry(&mut src, "project.json", 1 << 20)?)?;
        for (k, v) in it.style.props.as_object().into_iter().flatten() {
            if let Some(prop) = meta["general"]["properties"].get_mut(k) {
                if prop.is_object() {
                    prop["value"] = v.clone();
                }
            }
        }
        if it.kind == "temple" {
            meta["general"]["properties"]["clock"]["value"] = it.style.clock.into();
            meta["general"]["properties"]["_24hformat"]["value"] = it.style.military.into();
        }
        z.start_file("scene.pkg", opts)?;
        copy(src.by_name("scene.pkg")?, &mut z, 256 << 20)?;
        meta
    } else {
        let name = format!("source.{}", it.ext);
        z.start_file(&name, opts)?;
        copy(File::open(it.file())?, &mut z, MAX)?;
        serde_json::json!({"type":if it.kind=="video"{"video"}else{"image"},"file":name,"version":3})
    };
    project["title"] = it.title.clone().into();
    if let Ok(thumb) = File::open(it.dir().join("thumb.jpg")) {
        project["preview"] = "preview.jpg".into();
        z.start_file("preview.jpg", opts)?;
        copy(thumb, &mut z, 32 << 20)?;
    }
    z.start_file("project.json", opts)?;
    z.write_all(&serde_json::to_vec_pretty(&project)?)?;
    z.finish()?.sync_all()?;
    fs::rename(tmp, path)?;
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn paths() {
        for key in ["../secret", "C:/data", "\\\\server", "/absolute", "a/../b"] {
            assert!(safe(key).is_err());
        }
        assert!(safe("folder/video.mp4").is_ok());
    }
    #[test]
    fn playlist() {
        let mut lib = Library::default();
        for id in ["a", "b", "c"] {
            lib.items.push(Item {
                id: id.into(),
                listed: id != "b",
                ..Default::default()
            })
        }
        lib.current = "a".into();
        lib.playlist = true;
        lib.step(false);
        assert_eq!(lib.current, "c");
        lib.step(false);
        assert_eq!(lib.current, "a");
        lib.step(true);
        assert_eq!(lib.current, "c");
    }
    #[test]
    #[ignore = "uses the ZIP from Downloads and a separate test library"]
    fn roundtrip() -> Result<()> {
        let isolated = std::env::temp_dir().join(format!("wallpaper-test-{}", stamp()));
        std::env::set_var("LOCALAPPDATA", &isolated);
        let mut it = import(&default_zip())?;
        it.style.rain = 2.1;
        it.style.military = true;
        it.preset = Some(it.style.clone());
        let path = isolated.join("export.zip");
        export(&it, &path)?;
        let it2 = import(&path)?;
        assert_eq!(it.style, it2.style);
        assert_eq!(it.preset, it2.preset);
        assert!(it2.load()?.military);
        let mut demo = import(Path::new("examples/Polar"))?;
        assert_eq!(demo.kind, "scene");
        demo.style.props =
            serde_json::json!({"glow":1.6,"label":"Wallpaper 0.3","hue":"0.95 0.1 0.3"});
        let second = isolated.join("polar.zip");
        export(&demo, &second)?;
        let restored = import(&second)?;
        assert_eq!(restored.style.props, demo.style.props);
        assert_eq!(restored.schema["glow"]["value"], 1.6);
        let (_, pkg) = scene::package(&restored.file())?;
        let files = scene::unpack(&pkg)?;
        assert!(
            files.contains_key("shaders/night.frag") && files.contains_key("shaders/night.vert")
        );
        fs::remove_file(second)?;
        for item in [it, it2, demo, restored] {
            fs::remove_file(item.file())?;
            fs::remove_file(item.dir().join("thumb.jpg"))?;
            fs::remove_dir(item.dir())?;
        }
        fs::remove_file(path)?;
        fs::remove_dir(root().join("library"))?;
        fs::remove_dir(root())?;
        fs::remove_dir(isolated)?;
        Ok(())
    }
}
// Collect the assets referenced by the project, without walking unrelated folders.
fn loose_scene(mut read: impl FnMut(&str, u64) -> Result<Vec<u8>>) -> Result<Vec<u8>> {
    use std::collections::HashSet;
    fn references(v: &Value, pending: &mut Vec<String>) {
        match v {
            Value::Array(a) => {
                for item in a {
                    references(item, pending)
                }
            }
            Value::Object(o) => {
                for (k, v) in o {
                    if k == "shader" {
                        if let Some(s) = v.as_str() {
                            for ext in ["vert", "frag"] {
                                pending.push(format!("shaders/{s}.{ext}"));
                            }
                        }
                    }
                    if k == "textures" {
                        for s in v.as_array().into_iter().flatten().filter_map(Value::as_str) {
                            for ext in ["tex", "png", "jpg", "webp"] {
                                pending.push(format!("materials/{s}.{ext}"))
                            }
                        }
                    }
                    if k != "script" {
                        references(v, pending)
                    }
                }
            }
            Value::String(s)
                if s.len() < 512
                    && matches!(
                        extension(Path::new(s)).as_str(),
                        "tex"
                            | "obj"
                            | "glb"
                            | "mdl"
                            | "json"
                            | "ttf"
                            | "otf"
                            | "jpg"
                            | "png"
                            | "webp"
                            | "wav"
                            | "frag"
                            | "vert"
                    ) =>
            {
                pending.push(s.clone())
            }
            _ => (),
        }
    }
    let mut todo = vec!["scene.json".to_string()];
    let mut seen = HashSet::new();
    let mut index = vec![];
    let mut data = vec![];
    let mut count = 0u32;
    while let Some(k) = todo.pop() {
        if !seen.insert(k.clone()) || safe(&k).is_err() {
            continue;
        }
        if seen.len() > 8192 {
            return Err("Слишком много ресурсов".into());
        }
        let b = match read(&k, (256 << 20) - data.len() as u64) {
            Ok(b) => b,
            Err(e) if k == "scene.json" => return Err(e),
            Err(_) => continue,
        };
        if b.starts_with(b"MDLV") {
            for path in b
                .split(|x| *x == 0)
                .filter(|s| s.ends_with(b".json"))
                .take(1024)
            {
                if let Some(i) = path.windows(10).position(|s| s == b"materials/") {
                    if let Ok(name) = std::str::from_utf8(&path[i..]) {
                        if name.len() < 512 {
                            todo.push(name.into())
                        }
                    }
                }
            }
        }
        if k.starts_with("shaders/") {
            if let Ok(source) = std::str::from_utf8(&b) {
                for name in source.lines().filter_map(crate::graph::includes) {
                    if matches!(extension(Path::new(name)).as_str(), "h" | "glsl" | "inc") {
                        todo.push(format!("shaders/{name}"));
                        if let Some((folder, _)) = k.rsplit_once('/') {
                            todo.push(format!("{folder}/{name}"));
                        }
                    }
                }
            }
        }
        if k.ends_with(".json") {
            if let Ok(v) = serde_json::from_slice::<Value>(&b) {
                references(&v, &mut todo);
            }
        }
        index.extend((k.len() as u32).to_le_bytes());
        index.extend(k.as_bytes());
        index.extend((data.len() as u32).to_le_bytes());
        index.extend((b.len() as u32).to_le_bytes());
        data.extend(b);
        count += 1;
    }
    let mut out = b"\x08\0\0\0PKGV0024".to_vec();
    out.extend(count.to_le_bytes());
    out.extend(index);
    out.extend(data);
    Ok(out)
}

impl Style {
    pub fn motion(&self) -> f32 {
        if self.mouse_enabled {
            self.parallax.clamp(0., 3.)
        } else {
            0.
        }
    }
}
#[test]
fn mouse_switch() {
    let mut style = Style {
        mouse_enabled: false,
        parallax: 0.15,
        ..Default::default()
    };
    assert_eq!(style.motion(), 0.);
    style.mouse_enabled = true;
    assert_eq!(style.motion(), 0.15);
    style.parallax = 0.;
    assert_eq!(style.motion(), 0.);
}
