use crate::Result;
use serde_json::Value;
use std::{
    collections::HashMap,
    io::{Cursor, Read},
    path::Path,
};
pub const TEMPLE_LAYERS: [&str; 5] = [
    "background",
    "background_depth",
    "ChatGPT Image 4x upscale_depth",
    "masks/opacity_mask_d5d44080",
    "workshop/2478413376/particle/bird sprite sheet",
];
pub type Package = (Value, Vec<u8>);
pub struct Scene {
    pub package: Option<Package>,
    pub layers: Vec<Layer>,
    pub audio: String,
    pub font: std::sync::Arc<fontdue::Font>,
    pub font_key: Option<String>,
    pub clock: bool,
    pub military: bool,
}
pub struct Layer {
    pub data: Vec<u8>,
    pub w: i32,
    pub h: i32,
    pub format: u32,
}
fn word(buf: &[u8], i: usize) -> Result<usize> {
    Ok(u32::from_le_bytes(buf.get(i..i + 4).ok_or("Truncated file")?.try_into()?) as usize)
}
pub fn unpack(buf: &[u8]) -> Result<HashMap<&str, &[u8]>> {
    if buf.get(4..8) != Some(b"PKGV") || word(buf, 0)? != 8 {
        return Err("Expected PKGV0024".into());
    }
    let mut i = 16;
    let count = word(buf, 12)?;
    if count > 8192 {
        return Err("Too many files".into());
    }
    let mut table = vec![];
    for _ in 0..count {
        let n = word(buf, i)?;
        i += 4;
        let name = std::str::from_utf8(buf.get(i..i + n).ok_or("Invalid path")?)?;
        i += n;
        table.push((name, word(buf, i)?, word(buf, i + 4)?));
        i += 8;
    }
    let mut out = HashMap::new();
    for (key, start, len) in table {
        out.insert(
            key,
            buf.get(i + start..i + start + len)
                .ok_or("Invalid package offset")?,
        );
    }
    Ok(out)
}
pub fn layer(b: &[u8]) -> Result<Layer> {
    if b.get(..8) != Some(b"TEXV0005") {
        return Err("Unsupported TEX".into());
    }
    let kind = word(b, 18)?;
    let offset = match b.get(46..54) {
        Some(b"TEXB0004") => 71,
        Some(b"TEXB0003") => 67,
        Some(b"TEXB0002") => 63,
        _ => return Err("Unsupported TEXB".into()),
    };
    let (w, h) = (word(b, offset)?, word(b, offset + 4)?);
    if !(1..=8192).contains(&w) || !(1..=8192).contains(&h) || w * h > 4096 * 4096 {
        return Err("Bad texture size".into());
    }
    let block = b
        .get(offset + 20..offset + 20 + word(b, offset + 16)?)
        .ok_or("Invalid mipmap")?;
    let (data, format) = if block.starts_with(b"\x89PNG") {
        let reader = image::ImageReader::with_format(Cursor::new(block), image::ImageFormat::Png);
        if reader.into_dimensions()? != (w as u32, h as u32) {
            return Err("TEX and PNG dimensions differ".into());
        }
        let pixels = image::load_from_memory_with_format(block, image::ImageFormat::Png)?
            .into_rgba8()
            .into_raw();
        (pixels, glow::RGBA)
    } else {
        let blocks = w.div_ceil(4) * h.div_ceil(4);
        let (len, format) = match kind {
            0 => (w * h * 4, glow::RGBA),
            6 => (blocks * 16, 0x83f2),
            7 => (blocks * 8, 0x83f0),
            4 => (blocks * 16, 0x83f3),
            8 => (w * h * 2, glow::RG),
            9 => (w * h, glow::RED),
            _ => return Err("Unknown compression".into()),
        };
        let data = if word(b, offset + 8)? == 1 {
            lz4_flex::block::decompress(block, len)?
        } else {
            block.to_vec()
        };
        if data.len() != len {
            return Err("Incorrect TEX length".into());
        }
        (data, format)
    };
    Ok(Layer {
        data,
        w: w as _,
        h: h as _,
        format,
    })
}
pub fn package(path: &Path) -> Result<(Value, Vec<u8>)> {
    let mut zip = zip::ZipArchive::new(std::fs::File::open(path)?)?;
    let mut read = |name: &str, max: u64| -> Result<Vec<u8>> {
        let entry = zip.by_name(name)?;
        if entry.size() > max {
            return Err("ZIP entry too large".into());
        }
        let mut v = Vec::with_capacity(entry.size() as usize);
        entry.take(max + 1).read_to_end(&mut v)?;
        if v.len() as u64 > max {
            return Err("ZIP entry too large".into());
        }
        Ok(v)
    };
    let project: Value = serde_json::from_slice(&read("project.json", 1048576)?)?;

    let pkg = read("scene.pkg", 256 << 20)?;
    Ok((project, pkg))
}
pub fn sound(path: &Path, key: &str) -> Result<Vec<u8>> {
    let (_, pkg) = package(path)?;
    let files = unpack(&pkg)?;
    let wav = *files.get(key).ok_or("Missing WAV")?;
    if !wav.starts_with(b"RIFF")
        || word(wav, 4)? + 8 != wav.len()
        || wav.get(8..16) != Some(b"WAVEfmt ")
    {
        return Err("Invalid WAV".into());
    }
    Ok(wav.to_vec())
}
pub fn load(path: &Path) -> Result<Scene> {
    let (project, pkg) = package(path)?;
    let files = unpack(&pkg)?;
    let get = |key: &str| {
        files
            .get(key)
            .copied()
            .ok_or_else(|| format!("Missing {key}"))
    };
    let scene: Value = serde_json::from_slice(get("scene.json")?)?;
    let objects = scene["objects"].as_array().ok_or("Missing objects")?;
    let asset = |key: &str| {
        objects
            .iter()
            .find_map(|x| x.pointer(key)?.as_str())
            .ok_or("Missing scene layer")
    };
    let mut layers = vec![];
    for name in TEMPLE_LAYERS {
        layers.push(layer(get(&format!("materials/{name}.tex"))?)?)
    }
    let font_key = asset("/font")?;
    let font = fontdue::Font::from_bytes(get(font_key)?, Default::default())?;
    let audio = asset("/sound/0")?.to_owned();
    let wav = get(&audio)?;
    if !wav.starts_with(b"RIFF") || word(wav, 4)? + 8 != wav.len() {
        return Err("Invalid WAV".into());
    }
    let props = &project["general"]["properties"];
    let clock = props["clock"]["value"].as_bool().unwrap_or(true);
    let military = props["_24hformat"]["value"].as_bool().unwrap_or(false);
    Ok(Scene {
        package: Some((project, pkg)),
        layers,
        audio,
        font: font.into(),
        font_key: Some(font_key.to_owned()),
        clock,
        military,
    })
}
#[test]
fn rejects_bad_packages() {
    assert!(unpack(b"").is_err());
    assert!(unpack(b"....PKGV0024\x01\0\0\0\xff\xff\xff\xff").is_err());
    assert!(layer(b"TEXV0005").is_err());
}

#[test]
#[ignore = "uses the user-provided ZIP"]
fn temple_archive() {
    let path = std::path::PathBuf::from(std::env::var_os("USERPROFILE").unwrap())
        .join("Downloads/3750813609_VSTHEMES-ORG.zip");
    let s = load(&path).unwrap();
    assert_eq!(s.layers.len(), TEMPLE_LAYERS.len());
    assert!(s.package.is_some());
    assert_eq!((s.layers[0].w, s.layers[0].h), (4096, 2752));
    assert!(s.clock && !s.military);
    assert_eq!(sound(&path, &s.audio).unwrap().len(), 23422978);
}
pub fn background(path: &Path) -> Result<Layer> {
    let mut zip = zip::ZipArchive::new(std::fs::File::open(path)?)?;
    let mut pkg = vec![];
    zip.by_name("scene.pkg")?
        .take(256 << 20)
        .read_to_end(&mut pkg)?;
    background_from(&pkg)
}
pub fn background_from(pkg: &[u8]) -> Result<Layer> {
    let files = unpack(pkg)?;
    let mut candidates: Vec<_> = files
        .into_iter()
        .filter(|(k, _)| {
            let n = k.to_lowercase();
            n.ends_with(".tex")
                && !["depth", "mask", "particle", "noise", "normal"]
                    .iter()
                    .any(|part| n.contains(part))
        })
        .collect();
    candidates.sort_by_key(|(k, b)| {
        std::cmp::Reverse((k.eq_ignore_ascii_case("materials/background.tex"), b.len()))
    });
    for (_, b) in candidates.into_iter().take(32) {
        if let Ok(l) = layer(b) {
            if !matches!(l.format, glow::RED | glow::RG) {
                return Ok(l);
            }
        }
    }
    Err("Нет совместимой текстуры".into())
}
pub fn flat(background: Layer) -> Result<Scene> {
    let mut layers = vec![background];
    for _ in 1..5 {
        layers.push(Layer {
            w: 1,
            h: 1,
            format: glow::RGBA,
            data: vec![0; 4],
        })
    }
    let path =
        std::path::PathBuf::from(std::env::var_os("WINDIR").unwrap()).join("Fonts/segoeuil.ttf");
    let font = fontdue::Font::from_bytes(std::fs::read(path)?, Default::default())?;
    Ok(Scene {
        layers,
        package: None,
        audio: String::new(),
        font: font.into(),
        font_key: None,
        clock: false,
        military: true,
    })
}
pub fn picture(path: &Path) -> Result<Scene> {
    let img = image::open(path)?.into_rgba8();
    flat(Layer {
        w: img.width() as _,
        h: img.height() as _,
        data: img.into_raw(),
        format: glow::RGBA,
    })
}
