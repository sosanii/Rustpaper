use crate::{
    effects::*,
    scene::{self, Layer},
    scripts::{resolved, Scripts},
    Result,
};
use glow::*;
use serde_json::{json, Value};
use std::{collections::HashMap, path::Path, sync::Arc};
const BLIT: &str = r#"#version 330 core
in vec2 uv;out vec4 color;
uniform sampler2D img;
uniform vec4 rect,tint;
uniform float angle;
void main(){
 vec2 d=(uv-rect.xy);float c=cos(angle),s=sin(angle);
 vec2 p=mat2(c,s,-s,c)*d/rect.zw+.5;
 if(any(lessThan(p,vec2(0)))||any(greaterThan(p,vec2(1))))discard;
 color=texture(img,p)*tint;
}"#;
use std::{borrow::Cow, path::PathBuf};
struct Files<'a> {
    package: HashMap<&'a str, &'a [u8]>,
    roots: Vec<PathBuf>,
}
impl<'a> Files<'a> {
    fn new(pkg: &'a [u8]) -> Result<Self> {
        let roots = [
            std::env::var_os("WALLPAPER_ENGINE_ASSETS").map(PathBuf::from),
            std::env::current_exe()
                .ok()
                .and_then(|p| Some(p.parent()?.join("assets"))),
            std::env::var_os("ProgramFiles")
                .map(|p| PathBuf::from(p).join("Steam/steamapps/common/wallpaper_engine/assets")),
            std::env::var_os("ProgramFiles(x86)")
                .map(|p| PathBuf::from(p).join("Steam/steamapps/common/wallpaper_engine/assets")),
        ]
        .into_iter()
        .flatten()
        .filter_map(|p| p.canonicalize().ok())
        .filter(|p| p.is_dir())
        .collect();
        Ok(Self {
            package: scene::unpack(pkg)?,
            roots,
        })
    }
    fn local(&self, key: &str) -> Option<PathBuf> {
        if key.contains([':', '\\'])
            || key
                .split('/')
                .any(|p| p.is_empty() || p == "." || p == "..")
        {
            return None;
        }
        if !matches!(
            key.split('/').next()?,
            "materials" | "models" | "shaders" | "particles" | "effects" | "fonts"
        ) {
            return None;
        }
        if !matches!(
            key.rsplit('.').next()?,
            "tex"
                | "json"
                | "mdl"
                | "frag"
                | "vert"
                | "h"
                | "glsl"
                | "ttf"
                | "otf"
                | "png"
                | "webp"
                | "jpg"
                | "jpeg"
        ) {
            return None;
        }
        self.roots.iter().find_map(|root| {
            let p = root.join(key).canonicalize().ok()?;
            if !p.starts_with(root) {
                return None;
            }
            let meta = p.metadata().ok()?;
            (meta.is_file() && meta.len() <= 64 << 20).then_some(p)
        })
    }
    fn get(&self, key: &str) -> Option<Cow<'a, [u8]>> {
        if let Some(&v) = self.package.get(key) {
            return Some(Cow::Borrowed(v));
        }
        Some(Cow::Owned(std::fs::read(self.local(key)?).ok()?))
    }
    fn contains_key(&self, key: &str) -> bool {
        self.package.contains_key(key) || self.local(key).is_some()
    }
}
fn read(files: &Files, key: &str) -> Value {
    files
        .get(key)
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default()
}
fn arr(v: &Value) -> &[Value] {
    v.as_array().map(Vec::as_slice).unwrap_or_default()
}
fn string(v: &Value) -> &str {
    v.as_str().unwrap_or("")
}
fn vector<const N: usize>(v: &Value, mut def: [f32; N]) -> [f32; N] {
    for (dst, a) in def.iter_mut().zip(nums(v)) {
        *dst = a
    }
    def
}
fn scalar(v: &Value, d: f32) -> f32 {
    vector(v, [d])[0]
}
fn visible(v: &Value) -> bool {
    v.as_bool().unwrap_or_else(|| v.as_f64() != Some(0.))
}
fn rgba(w: i32, h: i32, data: Vec<u8>) -> Layer {
    Layer {
        w,
        h,
        format: RGBA,
        data,
    }
}
unsafe fn texture(g: &Context, l: Layer) -> Result<Tex> {
    let id = g.create_texture()?;
    g.bind_texture(TEXTURE_2D, Some(id));
    for k in [TEXTURE_MIN_FILTER, TEXTURE_MAG_FILTER] {
        g.tex_parameter_i32(TEXTURE_2D, k, LINEAR as _)
    }
    for k in [TEXTURE_WRAP_S, TEXTURE_WRAP_T] {
        g.tex_parameter_i32(TEXTURE_2D, k, CLAMP_TO_EDGE as _)
    }
    if matches!(l.format, RED | RG | RGBA) {
        let data = if l.data.is_empty() {
            None
        } else {
            Some(l.data.as_slice())
        };
        g.tex_image_2d(
            TEXTURE_2D,
            0,
            l.format as _,
            l.w,
            l.h,
            0,
            l.format,
            UNSIGNED_BYTE,
            PixelUnpackData::Slice(data),
        );
    } else {
        g.compressed_tex_image_2d(
            TEXTURE_2D,
            0,
            l.format as _,
            l.w,
            l.h,
            0,
            l.data.len() as _,
            &l.data,
        )
    }
    if g.get_error() != NO_ERROR {
        return Err("Не удалось создать текстуру".into());
    }
    Ok(Tex { id, w: l.w, h: l.h })
}
unsafe fn asset(
    g: &Context,
    files: &Files,
    cache: &mut HashMap<String, Tex>,
    name: &str,
) -> Result<Tex> {
    if let Some(t) = cache.get(name) {
        return Ok(*t);
    }

    let mut data = None;
    let mut candidates = [
        format!("materials/{name}.tex"),
        format!("{name}.tex"),
        name.into(),
        format!("materials/{name}"),
        format!("materials/{name}.png"),
        format!("materials/{name}.jpg"),
        format!("materials/{name}.webp"),
    ];
    candidates.sort_by_key(|k| !files.package.contains_key(k.as_str()));
    for key in candidates {
        if let Some(bytes) = files.get(key.as_str()) {
            data = Some(bytes);
            break;
        }
    }
    if data.is_none()
        && name.starts_with("util/")
        && (name.contains("noise") || name.contains("cloud"))
    {
        return Ok(cache["util/noise"]);
    }
    if data.is_none() {
        if let Some(l) = particles::builtin(name) {
            let t = texture(g, l)?;
            cache.insert(name.into(), t);
            return Ok(t);
        }
    }
    let bytes = data.ok_or_else(|| format!("нет текстуры {name}"))?;
    let l = if bytes.starts_with(b"TEXV") {
        scene::layer(&bytes)?
    } else {
        let img = image::load_from_memory(&bytes)?.to_rgba8();
        rgba(img.width() as _, img.height() as _, img.into_raw())
    };
    let t = texture(g, l)?;
    if name.to_ascii_lowercase().contains("noise") {
        for k in [TEXTURE_WRAP_S, TEXTURE_WRAP_T] {
            g.tex_parameter_i32(TEXTURE_2D, k, REPEAT as _)
        }
    }
    cache.insert(name.into(), t);
    Ok(t)
}
struct Text {
    font: Arc<fontdue::Font>,
    last: String,
    size: f32,
}
impl Text {
    unsafe fn update(&mut self, g: &Context, tex: &mut Tex, label: &str) {
        if self.last == label {
            return;
        }
        self.last = label.into();
        let size = self.size.clamp(8., 512.);
        let glyphs: Vec<_> = label
            .chars()
            .take(256)
            .map(|c| self.font.rasterize(c, size))
            .collect();
        let w = (glyphs
            .iter()
            .map(|(m, _)| m.advance_width)
            .sum::<f32>()
            .ceil() as usize
            + 12)
            .min(4096);
        let h = (size * 1.35) as usize;
        let mut pixels = vec![0; w * h * 4];
        let mut x = 6.;
        for (m, a) in glyphs {
            for j in 0..m.height {
                for i in 0..m.width {
                    let px = x as i32 + m.xmin + i as i32;
                    let py = (size * 0.98) as i32 - m.ymin - m.height as i32 + j as i32;
                    if px >= 0 && py >= 0 && px < w as i32 && py < h as i32 {
                        let k = (py as usize * w + px as usize) * 4;
                        pixels[k..k + 4].copy_from_slice(&[255, 255, 255, a[j * m.width + i]])
                    }
                }
            }
            x += m.advance_width;
        }
        tex.w = w as _;
        tex.h = h as _;
        g.bind_texture(TEXTURE_2D, Some(tex.id));
        g.tex_image_2d(
            TEXTURE_2D,
            0,
            RGBA as _,
            tex.w,
            tex.h,
            0,
            RGBA,
            UNSIGNED_BYTE,
            PixelUnpackData::Slice(Some(&pixels)),
        );
    }
}
#[path = "mdl.rs"]
mod mdl;
#[path = "mesh.rs"]
mod mesh;
#[path = "particles.rs"]
mod particles;
struct Node {
    mesh: Option<mesh::Mesh>,
    emitter: Option<particles::Emitter>,
    index: usize,
    base: Tex,
    text: Option<Text>,
    passes: Vec<(Pass, usize, usize)>,
    blend: String,
}
pub struct Graph {
    camera: Option<mesh::Camera>,
    general: Value,
    temple: bool,
    clock_cache: Value,
    clock_due: std::time::Instant,
    sprites: Program,
    pub has_birds: bool,
    nodes: Vec<Node>,
    objects: Vec<Value>,
    props: Value,
    js: Option<Scripts>,
    textures: HashMap<String, Tex>,
    targets: HashMap<String, Tex>,
    canvas: [f32; 2],
    clear: [f32; 3],
    fbo: Framebuffer,
    depth: Option<Renderbuffer>,
    blit: Program,
    output: Tex,
    pub log: Vec<String>,
    logged: bool,
}
pub fn inspect(path: &Path) -> Result<(Value, String)> {
    let (project, pkg) = scene::package(path)?;
    let files = Files::new(&pkg)?;
    let doc = read(&files, "scene.json");
    if !arr(&doc["objects"]).iter().any(|o| {
        o["model"].is_string()
            || o["image"].is_string()
            || o["particle"].is_string()
            || o.get("text").is_some()
    }) {
        return Err("Нет слоёв 2D".into());
    }
    let sound = arr(&doc["objects"])
        .iter()
        .filter_map(|o| o["sound"][0].as_str())
        .find(|key| {
            files
                .get(*key)
                .is_some_and(|b| b.starts_with(b"RIFF") && b.get(8..16) == Some(b"WAVEfmt "))
        })
        .unwrap_or_default();
    Ok((project["general"]["properties"].clone(), sound.to_string()))
}
impl Graph {
    pub unsafe fn new(
        g: &Context,
        (project, pkg): scene::Package,
        mut textures: HashMap<String, Tex>,
        font: Option<(String, Arc<fontdue::Font>)>,
        values: &Value,
        scripts: bool,
        quality: u32,
    ) -> Result<Self> {
        let files = Files::new(&pkg)?;
        let doc = read(&files, "scene.json");
        let general = &doc["general"];
        let ortho = &general["orthogonalprojection"];
        let canvas = [
            scalar(&ortho["width"], 1920.).clamp(1., 16384.),
            scalar(&ortho["height"], 1080.).clamp(1., 16384.),
        ];
        let clear = vector(&general["clearcolor"], [0.; 3]);
        let limit = quality.clamp(640, 3840) as f32;
        let scale = (limit / canvas[0].max(canvas[1])).min(1.);
        let (w, h) = (
            (canvas[0] * scale).round().max(1.) as i32,
            (canvas[1] * scale).round().max(1.) as i32,
        );
        let mut props = json!({});
        for (k, v) in project["general"]["properties"]
            .as_object()
            .into_iter()
            .flatten()
        {
            props[k] = v["value"].clone()
        }
        for (k, v) in values.as_object().into_iter().flatten() {
            props[k] = v.clone()
        }
        let mut general = if general.is_object() {
            general.clone()
        } else {
            json!({})
        };
        for key in ["fov", "nearz", "farz"] {
            general[key] = resolved(&general[key], &props).clone()
        }
        let mut objects = arr(&doc["objects"]).to_vec();
        let mut log = vec![format!(
            "Canvas {canvas:?}, GPU {w}x{h}, objects {}",
            objects.len()
        )];
        if scripts {
            // Preload literal asset references even when no scene layer uses them yet.
            let register =
                regex::Regex::new(r#"engine\.registerAsset\s*\(\s*['"]([^'"]{1,512})['"]\s*\)"#)?;
            let mut templates = vec![];
            let mut paths = std::collections::HashSet::new();
            for obj in &objects {
                for script in obj
                    .as_object()
                    .into_iter()
                    .flatten()
                    .filter_map(|(_, v)| v["script"].as_str())
                {
                    for cap in register.captures_iter(script).take(128) {
                        let key = &cap[1];
                        if templates.len() >= 64 || !paths.insert(key.to_owned()) {
                            continue;
                        }
                        let field = if key.ends_with(".mdl") {
                            "model"
                        } else if key.starts_with("particles/") && key.ends_with(".json") {
                            "particle"
                        } else if key.starts_with("models/") && key.ends_with(".json") {
                            "image"
                        } else if key.starts_with("sounds/") {
                            log.push(format!(
                                "SceneScript {key}: управление состоянием без воспроизведения"
                            ));
                            continue;
                        } else {
                            continue;
                        };
                        if !files.contains_key(key)
                            || objects
                                .iter()
                                .any(|o| o[field] == key && o["skin"].as_u64().unwrap_or(0) == 0)
                        {
                            continue;
                        }
                        let mut template =
                            json!({"assetTemplate":true,"visible":false,"origin":"0 0 0"});
                        template[field] = json!(key);
                        templates.push(template);
                    }
                }
            }
            objects.extend(templates)
        }
        let mut targets = HashMap::new();
        let white = texture(g, rgba(1, 1, vec![255; 4]))?;
        textures.insert("util/white".into(), white);
        textures.insert(
            "util/black".into(),
            texture(g, rgba(1, 1, vec![0, 0, 0, 255]))?,
        );
        let mut seed = 123u32;
        let mut noise = vec![];
        for _ in 0..65536 {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            let n = (seed >> 24) as u8;
            noise.extend([n, n, n, 255]);
        }
        let grain = texture(g, rgba(256, 256, noise))?;
        for k in [TEXTURE_WRAP_S, TEXTURE_WRAP_T] {
            g.tex_parameter_i32(TEXTURE_2D, k, REPEAT as _)
        }
        g.generate_mipmap(TEXTURE_2D);
        g.tex_parameter_i32(TEXTURE_2D, TEXTURE_MIN_FILTER, LINEAR_MIPMAP_LINEAR as _);
        textures.insert("util/noise".into(), grain);
        for key in ["$0", "$1"] {
            targets.insert(key.into(), texture(g, rgba(w, h, vec![]))?);
        }
        let mut nodes = vec![];
        let mut fonts: HashMap<_, _> = font.into_iter().collect();
        for (index, o) in objects.iter().enumerate() {
            let mut text = None;
            let mut blend = String::new();
            let mut emitter = None;
            let mut effects = vec![];
            let name = string(&o["name"]);
            if !o["light"].is_null() {
                continue;
            }
            let mut mesh = None;
            let image = read(&files, string(&o["image"]));
            let base = if let Some(model) = o["model"]
                .as_str()
                .or_else(|| o["puppet"].as_str())
                .or_else(|| image["puppet"].as_str())
                .or_else(|| o["image"].as_str().filter(|x| x.ends_with(".mdl")))
            {
                let info = read(&files, model);
                let key = info["file"]
                    .as_str()
                    .or_else(|| info["mesh"].as_str())
                    .unwrap_or(model);
                let Some(b) = files.get(key) else {
                    log.push(format!("{name}: нет геометрии {key}"));
                    continue;
                };
                match mesh::Mesh::new(g, key, &b, o, &files, &mut textures, &mut log, &props) {
                    Ok(m) => {
                        mesh = Some(m);
                        log.push(format!("3D {key}: OK"));
                    }
                    Err(e) => {
                        log.push(format!("{key}: {e}"));
                        continue;
                    }
                }
                white
            } else if o.get("text").is_some() {
                let key = string(&o["font"]);
                if !fonts.contains_key(key) {
                    let bytes = if let Some(b) = files.get(key) {
                        b.to_vec()
                    } else {
                        std::fs::read(
                            std::path::PathBuf::from(std::env::var_os("WINDIR").unwrap())
                                .join("Fonts/segoeui.ttf"),
                        )?
                    };
                    if let Ok(font) = fontdue::Font::from_bytes(bytes, Default::default()) {
                        fonts.insert(key.to_owned(), Arc::new(font));
                    }
                }
                let Some(font) = fonts.get(key) else {
                    log.push(format!("{name}: нет шрифта"));
                    continue;
                };
                text = Some(Text {
                    font: font.clone(),
                    last: String::new(),
                    size: scalar(resolved(&o["pointsize"], &props), 48.) * 1.33333,
                });
                texture(g, rgba(1, 1, vec![0; 4]))?
            } else if let Some(model_key) = o["image"].as_str() {
                let model = read(&files, model_key);
                let mat = read(&files, string(&model["material"]));
                let pass = &mat["passes"][0];
                blend = string(&pass["blending"]).to_owned();
                let key = string(resolved(&pass["textures"][0], &props));
                for (i, p) in arr(&mat["passes"]).iter().enumerate() {
                    if !string(&p["shader"]).starts_with("genericimage") && p["shader"].is_string()
                    {
                        effects.push((p.clone(), Value::Null, Value::Null, usize::MAX, i))
                    }
                }
                if key.is_empty()
                    && effects.is_empty()
                    && !mat.is_null()
                    && !model_key.contains("solidlayer")
                {
                    continue;
                }
                if model_key.ends_with("fullscreenlayer.json")
                    || model_key.contains("solidlayer")
                    || (!effects.is_empty() && key.is_empty())
                {
                    white
                } else {
                    match asset(
                        g,
                        &files,
                        &mut textures,
                        if key.is_empty() { model_key } else { key },
                    ) {
                        Ok(t) => t,
                        Err(e) => {
                            log.push(format!("{name}: {e}"));
                            continue;
                        }
                    }
                }
            } else if let Some(refname) = o["particle"].as_str() {
                let def = read(&files, refname);
                let mat = read(&files, string(&def["material"]));
                let key = string(&mat["passes"][0]["textures"][0]);
                match asset(g, &files, &mut textures, key) {
                    Ok(tex) => {
                        let blob = files.get(format!("materials/{key}.tex").as_str());
                        emitter = Some(particles::Emitter::new(
                            &def,
                            o,
                            tex,
                            blob.as_deref(),
                            &mat["passes"][0],
                        ));
                        let kind = if blob.is_none()
                            && particles::builtin(key).is_some()
                            && !files.contains_key(&format!("materials/{key}.png"))
                        {
                            "процедурный спрайт"
                        } else {
                            "спрайт"
                        };
                        log.push(format!("{name}: {kind} {key}, упрощённые операторы"));
                        tex
                    }
                    Err(e) => {
                        let substitute = if project["workshopid"] == "3750813609" {
                            "приближение шейдером погоды"
                        } else {
                            "пропуск"
                        };
                        log.push(format!("{name}: {e}, {substitute}"));
                        continue;
                    }
                }
            } else {
                if o["sound"].is_array() {
                    log.push(format!(
                        "{name}: отдельный аудиоканал, поддерживается первый WAV"
                    ))
                } else {
                    log.push(format!("{name}: тип слоя не поддержан"))
                }
                continue;
            };
            let dark_clock = project["workshopid"] == "3750813609"
                && text.is_some()
                && vector(&o["color"], [1.; 3]) == [0.; 3];
            if dark_clock {
                log.push("Часы: чёрная маска, пропущены цветовые проходы".into());
            }
            for (fx_index, fx) in arr(&o["effects"])
                .iter()
                .enumerate()
                .filter(|_| !dark_clock)
            {
                if !scripts && !visible(resolved(&fx["visible"], &props)) {
                    continue;
                }
                let key = string(&fx["file"]);
                let def = read(&files, key);
                if def.is_null() {
                    log.push(format!("Нет эффекта {key}"));
                    continue;
                }
                for f in arr(&def["fbos"]) {
                    let n = string(&f["name"]);
                    if !targets.contains_key(n) && targets.len() < 16 {
                        let div = scalar(&f["scale"], 1.).clamp(1., 32.);
                        targets.insert(
                            n.into(),
                            texture(
                                g,
                                rgba(
                                    (w as f32 / div).max(1.) as _,
                                    (h as f32 / div).max(1.) as _,
                                    vec![],
                                ),
                            )?,
                        );
                    }
                }
                for (i, d) in arr(&def["passes"]).iter().enumerate() {
                    let mat = read(&files, string(&d["material"]));
                    for pass in arr(&mat["passes"]) {
                        effects.push((
                            pass.clone(),
                            fx["passes"][i].clone(),
                            d.clone(),
                            fx_index,
                            i,
                        ));
                    }
                    if mat.is_null() {
                        log.push(format!("{key}: нет материала {}", d["material"]));
                    }
                }
            }
            let mut passes = vec![];
            for (material, settings, desc, fx_index, pass_index) in effects {
                let key = string(&material["shader"]);
                let source = |ext: &str| {
                    let mut out = String::new();
                    expand(
                        &files,
                        &format!("shaders/{key}.{ext}"),
                        &mut std::collections::HashSet::new(),
                        &mut out,
                    )?;
                    Some(out)
                };
                let Some(fs) = source("frag") else {
                    log.push(format!("{name}: нет {key}.frag"));
                    continue;
                };
                let vertex = source("vert");
                let vs=vertex.as_deref().unwrap_or("varying vec4 v_TexCoord; void main(){v_TexCoord=vec4(a_TexCoord,a_TexCoord);gl_Position=vec4(a_Position,1.);}");
                match Pass::build(g, vs, &fs, &material, &settings, &desc, &props) {
                    Ok(pass) => {
                        for t in pass.inputs.values() {
                            if t != "previous"
                                && !targets.contains_key(t)
                                && !textures.contains_key(t)
                            {
                                match asset(g, &files, &mut textures, t) {
                                    Ok(tex) => {
                                        textures.insert(t.clone(), tex);
                                    }
                                    Err(e) => log.push(e.to_string()),
                                }
                            }
                        }
                        log.push(format!("GLSL {key}: OK"));
                        passes.push((pass, fx_index, pass_index))
                    }
                    Err(e) => log.push(format!("GLSL {key}: {e}")),
                }
            }
            nodes.push(Node {
                mesh,
                emitter,
                index,
                base,
                text,
                passes,
                blend,
            });
        }
        log.push(format!("Слоёв в рендере: {}", nodes.len()));
        if nodes.is_empty() {
            return Err(log.join("\n").into());
        }
        if let Some(first) = objects.first_mut() {
            first["cameraConfig"] = doc["camera"].clone();
        }
        for node in &nodes {
            if let Some(mesh) = &node.mesh {
                objects[node.index]["clips"] = mesh.clips();
                objects[node.index]["materials"] = mesh.materials();
                objects[node.index]["bones"] = mesh.bones();
            } else if let Some(k) = objects[node.index]["image"].as_str() {
                let model = read(&files, k);
                let mat = read(&files, string(&model["material"]));
                objects[node.index]["materials"] = Value::Array(
                    arr(&mat["passes"])
                        .iter()
                        .map(|p| p["constantshadervalues"].clone())
                        .collect(),
                )
            }
        }
        if scripts {
            let world =
                general["orthogonalprojection"].is_null() && doc["camera"]["eye"].is_string();
            for obj in &mut objects {
                if world && obj["model"].is_string() && obj["origin"].is_null() {
                    obj["origin"] = json!("0 0 0")
                }
                for fx in obj["effects"].as_array_mut().into_iter().flatten() {
                    let def = read(&files, string(&fx["file"]));
                    if fx["name"].is_null() {
                        fx["name"] = def["name"].clone()
                    }
                    if fx["passes"].is_null() {
                        fx["passes"] = json!([])
                    }
                    if let Some(passes) = fx["passes"].as_array_mut() {
                        for (i, d) in arr(&def["passes"]).iter().enumerate() {
                            if i >= passes.len() {
                                passes.push(json!({}))
                            }
                            let mat = read(&files, string(&d["material"]));
                            if !passes[i].is_object() {
                                passes[i] = json!({})
                            }
                            if passes[i]["constantshadervalues"].is_null() {
                                passes[i]["constantshadervalues"] = json!({})
                            }
                            for (k, v) in mat["passes"][0]["constantshadervalues"]
                                .as_object()
                                .into_iter()
                                .flatten()
                            {
                                if let Some(map) = passes[i]["constantshadervalues"].as_object_mut()
                                {
                                    map.entry(k.clone()).or_insert_with(|| v.clone());
                                }
                            }
                        }
                    }
                }
            }
        }
        let js = if scripts {
            Scripts::new(&objects, &props, canvas, &mut log).unwrap_or_else(|e| {
                log.push(e.to_string());
                None
            })
        } else {
            None
        };
        let depth = if nodes.iter().any(|n| n.mesh.is_some()) {
            let rb = g.create_renderbuffer()?;
            g.bind_renderbuffer(RENDERBUFFER, Some(rb));
            g.renderbuffer_storage(RENDERBUFFER, DEPTH_COMPONENT24, w, h);
            Some(rb)
        } else {
            None
        };
        Ok(Self {
            general: general.clone(),
            camera: mesh::Camera::new(&json!({"camera":doc["camera"],"general":general}), canvas),
            depth,
            has_birds: nodes
                .iter()
                .any(|n| n.emitter.as_ref().is_some_and(|e| e.bird)),
            sprites: particles::compile(g)?,
            clock_cache: Value::Null,
            clock_due: std::time::Instant::now(),
            temple: project["workshopid"] == "3750813609",
            objects,
            props,
            js,
            nodes,
            textures,
            targets,
            canvas,
            clear,
            fbo: g.create_framebuffer()?,
            blit: program(g, QUAD, BLIT)?,
            output: texture(g, rgba(w, h, vec![]))?,
            log,
            logged: false,
        })
    }
}
unsafe fn target(g: &Context, t: Tex) {
    g.framebuffer_texture_2d(FRAMEBUFFER, COLOR_ATTACHMENT0, TEXTURE_2D, Some(t.id), 0);
    g.viewport(0, 0, t.w, t.h);
}
impl Graph {
    pub unsafe fn draw(
        &mut self,
        g: &Context,
        t: f32,
        m: [f32; 2],
        w: i32,
        h: i32,
        style: &crate::library::Style,
        audio: Option<&crate::spectrum::Bands>,
        pointer: [f32; 2],
        down: bool,
    ) -> Tex {
        let mut updates = Value::Null;
        if self.temple && std::time::Instant::now() < self.clock_due {
            updates = self.clock_cache.clone();
        } else if let Some(js) = &mut self.js {
            match js.frame(t, pointer, w, h, audio, down) {
                Ok(v) => {
                    for err in arr(&v["errors"]) {
                        self.log.push(format!("update: {err}"));
                        self.logged = false
                    }
                    if self.temple {
                        self.clock_due =
                            std::time::Instant::now() + std::time::Duration::from_millis(500);
                        self.clock_cache = v.clone();
                    }
                    updates = v;
                }
                Err(e) => {
                    self.log.push(format!("SceneScript: {e}"));
                    self.logged = false;
                    self.js = None;
                }
            }
        }
        let err = g.get_error();
        if !self.logged && err != NO_ERROR {
            self.log.push(format!("before {err}"))
        }
        g.bind_framebuffer(FRAMEBUFFER, Some(self.fbo));
        target(g, self.output);
        g.clear_color(self.clear[0], self.clear[1], self.clear[2], 1.);
        if let Some(depth) = self.depth {
            g.framebuffer_renderbuffer(FRAMEBUFFER, DEPTH_ATTACHMENT, RENDERBUFFER, Some(depth));
        }
        g.clear(COLOR_BUFFER_BIT | DEPTH_BUFFER_BIT);
        let [cw, ch] = self.canvas;
        if self.camera.is_some() && updates["camera"]["eye"].is_object() {
            if let Some(c) = mesh::Camera::new(
                &json!({"camera":updates["camera"],"general":self.general}),
                self.canvas,
            ) {
                self.camera = Some(c)
            }
        }
        let order: Vec<_> = if let Some(layers) = updates["layers"].as_array() {
            let mut map = vec![None; self.objects.len()];
            for (i, n) in self.nodes.iter().enumerate() {
                map[n.index] = Some(i)
            }
            layers
                .iter()
                .filter_map(|v| Some(((*map.get(v["source"].as_u64()? as usize)?)?, v)))
                .collect()
        } else {
            (0..self.nodes.len()).map(|i| (i, &Value::Null)).collect()
        };
        if !self.logged {
            self.log.push(format!("Render instances: {}", order.len()))
        }
        let ambient = vector(
            resolved(&self.general["ambientcolor"], &self.props),
            [0.35; 3],
        );
        let mut lighting = mesh::Lighting {
            ambient,
            sky: vector(
                resolved(&self.general["skylightcolor"], &self.props),
                ambient,
            ),
            points: vec![],
        };
        for (idx, o) in self
            .objects
            .iter()
            .enumerate()
            .filter(|(_, o)| !o["light"].is_null())
        {
            let state = if let Some(layers) = updates["layers"].as_array() {
                let Some(v) = layers.iter().find(|v| v["source"] == idx) else {
                    continue;
                };
                v
            } else {
                &Value::Null
            };
            let get = |key: &str| {
                state
                    .get(key)
                    .unwrap_or_else(|| resolved(&o[key], &self.props))
            };
            if !visible(get("visible")) {
                continue;
            }
            let [r, g, b] = vector(get("color"), [1.; 3]);
            let power = scalar(get("brightness"), 1.);
            lighting.points.push((
                vector(get("origin"), [0.; 3]),
                [r * power, g * power, b * power, scalar(get("radius"), 100.)],
            ));
            if lighting.points.len() == 4 {
                break;
            }
        }
        for (i, values) in order {
            let node = &mut self.nodes[i];
            let o = &self.objects[node.index];
            let field = |k: &str| {
                values
                    .get(k)
                    .unwrap_or_else(|| resolved(&o[k], &self.props))
            };
            if !visible(field("visible")) {
                continue;
            }
            if let Some(mesh) = &node.mesh {
                target(g, self.output);
                let [sx, sy] = vector(field("scale"), [1., 1.]);
                let [width, height] = vector(field("size"), [cw.min(ch); 2]);
                let mut angle = vector(field("angles"), [0.; 3]);
                angle[1] += t * scalar(&o["spin"], 0.);
                mesh.draw(
                    g,
                    self.canvas,
                    vector(field("origin"), [cw * 0.5, ch * 0.5]),
                    [sx * width, sy * height],
                    angle,
                    vector(field("color"), [1.; 3]),
                    scalar(field("alpha"), 1.),
                    t,
                    field("animationlayers"),
                    values,
                    self.targets["$0"],
                    &lighting,
                    self.camera.as_ref(),
                    vector(field("origin"), [0.; 3]),
                    vector(field("scale"), [1.; 3]),
                    m,
                    audio,
                );
                continue;
            }
            if let Some(e) = &node.emitter {
                if values["playing"] != false && (!e.bird || (style.birds && style.weather)) {
                    target(g, self.output);
                    e.draw(
                        g,
                        self.sprites,
                        node.base,
                        self.canvas,
                        vector(field("origin"), [cw / 2., ch / 2., 0.]),
                        self.camera.as_ref(),
                        t,
                        vector(field("scale"), [1.; 3]),
                        style,
                        self.temple,
                        &values["instance"],
                    );
                }
                continue;
            }
            if let Some(text) = &mut node.text {
                let label = string(field("text"));
                if label.is_empty() {
                    continue;
                }
                let size = scalar(field("pointsize"), 48.) * 1.33333;
                if text.size != size {
                    text.size = size;
                    text.last.clear()
                }
                text.update(g, &mut node.base, label);
            }
            let fullscreen = string(&o["image"]).ends_with("fullscreenlayer.json");
            let mut current = if fullscreen { self.output } else { node.base };
            g.disable(BLEND);
            for (pass, fi, pi) in &node.passes {
                let fx = &values["effects"][*fi];
                if *fi != usize::MAX
                    && !visible(
                        fx.get("visible").unwrap_or_else(|| {
                            resolved(&o["effects"][*fi]["visible"], &self.props)
                        }),
                    )
                {
                    continue;
                }

                let output = if pass.target.is_empty() {
                    if current.id == self.targets["$0"].id {
                        self.targets["$1"]
                    } else {
                        self.targets["$0"]
                    }
                } else {
                    let Some(v) = self.targets.get(&pass.target) else {
                        continue;
                    };
                    *v
                };
                let mut inputs = [self.textures["util/white"]; 8];
                inputs[0] = current;
                for (&i, name) in &pass.inputs {
                    if i < 8 {
                        inputs[i] = if name == "previous" || name.is_empty() {
                            current
                        } else {
                            self.targets
                                .get(name)
                                .or_else(|| self.textures.get(name))
                                .copied()
                                .unwrap_or(inputs[i])
                        };
                    }
                }
                if inputs.iter().any(|a| a.id == output.id) {
                    continue;
                }
                target(g, output);
                pass.setup(
                    g,
                    t,
                    m,
                    &inputs,
                    audio,
                    if *fi == usize::MAX {
                        &values["materials"][*pi]
                    } else {
                        &fx["passes"][*pi]
                    },
                );
                let err = g.get_error();
                if !self.logged && err != NO_ERROR {
                    self.log
                        .push(format!("setup {} {:?}: {err}", node.index, pass.p))
                }
                g.draw_arrays(TRIANGLE_STRIP, 0, 4);
                let err = g.get_error();
                if !self.logged && err != NO_ERROR {
                    self.log
                        .push(format!("draw {} {:?}: {err}", node.index, pass.p))
                }
                if pass.target.is_empty() {
                    current = output
                }
            }
            if fullscreen && current.id == self.output.id {
                continue;
            }
            let [mut x, mut y] = vector(field("origin"), [cw / 2., ch / 2.]);
            let [px, py] = vector(&o["parallaxDepth"], [0., 0.]);
            x += m[0] * px * cw * 0.02;
            y -= m[1] * py * ch * 0.02;
            let clock = self.temple && node.text.is_some();
            if clock {
                x += (style.x - 0.5) * cw;
                y -= (style.y - 0.32) * ch;
            }
            let [sx, sy] = vector(field("scale"), [1., 1.]);
            let native = [node.base.w as f32, node.base.h as f32];
            let [mut width, mut height] = if fullscreen {
                x = cw / 2.;
                y = ch / 2.;
                [cw, ch]
            } else if node.text.is_some() {
                native.map(|v| v * if clock { style.size } else { 1. })
            } else {
                vector(field("size"), native)
            };
            if width * sx == 0. || height * sy == 0. {
                continue;
            }
            if let Some(camera) = &self.camera {
                if !fullscreen {
                    let [ox, oy, oz] = vector(field("origin"), [0.; 3]);
                    let clip = camera.vp * glam::Vec4::new(ox, oy, oz, 1.);
                    if clip.w <= 0. {
                        continue;
                    }
                    x = cw * (0.5 + 0.5 * clip.x / clip.w);
                    y = ch * (0.5 - 0.5 * clip.y / clip.w);
                    width *= camera.vp.x_axis.truncate().length() * cw * 0.5 / clip.w;
                    height *= camera.vp.y_axis.truncate().length() * ch * 0.5 / clip.w;
                    if node
                        .passes
                        .iter()
                        .any(|(p, fi, _)| *fi == usize::MAX && p.screen_space)
                        && width * sx >= cw
                        && height * sy >= ch
                    {
                        x = cw * 0.5;
                        y = ch * 0.5;
                        width = cw / sx;
                        height = ch / sy;
                    }
                }
            }
            if node.text.is_some() {
                x += match string(field("horizontalalign")) {
                    "left" => 0.5,
                    "right" => -0.5,
                    _ => 0.,
                } * width
                    * sx.abs();
                y += match string(field("verticalalign")) {
                    "top" => -0.5,
                    "bottom" => 0.5,
                    _ => 0.,
                } * height
                    * sy.abs();
            }
            let [r, b, c] = vector(field("color"), [1.; 3]);
            let alpha = scalar(field("alpha"), 1.) * if clock { style.opacity } else { 1. };
            let angle = vector(field("angles"), [0.; 3])[2];
            target(g, self.output);
            g.enable(BLEND);
            match node.blend.as_str() {
                "additive" => g.blend_func(SRC_ALPHA, ONE),
                "multiply" => g.blend_func(DST_COLOR, ZERO),
                _ => g.blend_func(SRC_ALPHA, ONE_MINUS_SRC_ALPHA),
            }
            g.use_program(Some(self.blit));
            let loc = |k| g.get_uniform_location(self.blit, k);
            g.active_texture(TEXTURE0);
            g.bind_texture(TEXTURE_2D, Some(current.id));
            g.uniform_4_f32(
                loc("rect").as_ref(),
                x / cw,
                1. - y / ch,
                width * sx / cw,
                height * sy / ch,
            );
            g.uniform_4_f32(loc("tint").as_ref(), r, b, c, alpha);
            g.uniform_1_f32(loc("angle").as_ref(), angle);
            g.draw_arrays(TRIANGLE_STRIP, 0, 4);
        }
        g.disable(BLEND);
        g.bind_framebuffer(FRAMEBUFFER, None);
        if !self.logged {
            let _ = std::fs::write(
                crate::library::root().join("scene-report.txt"),
                self.log.join("\n"),
            );
            self.logged = true;
        }
        self.output
    }
}

pub fn includes(line: &str) -> Option<&str> {
    let name = line
        .trim()
        .strip_prefix("#include")?
        .trim()
        .strip_prefix('"')?
        .split('"')
        .next()?;
    if matches!(
        name,
        "common_vertex.h"
            | "common_fragment.h"
            | "common.h"
            | "common_composite.h"
            | "common_blending.h"
    ) {
        None
    } else {
        Some(name)
    }
}
fn expand(
    files: &Files,
    key: &str,
    seen: &mut std::collections::HashSet<String>,
    out: &mut String,
) -> Option<()> {
    if !seen.insert(key.into()) {
        return Some(());
    }
    if seen.len() > 32 {
        return None;
    }
    let bytes = files.get(key)?;
    let text = std::str::from_utf8(&bytes).ok()?;
    for line in text.lines() {
        if let Some(name) = includes(line) {
            let near = format!(
                "{}/{}",
                key.rsplit_once('/').map_or("shaders", |s| s.0),
                name
            );
            let direct = format!("shaders/{name}");
            let path = if files.contains_key(near.as_str()) {
                &near
            } else {
                &direct
            };
            expand(files, path, seen, out)?;
        } else {
            out.push_str(line);
            out.push('\n');
        }
        if out.len() > 2 << 20 {
            return None;
        }
    }
    Some(())
}

#[test]
fn resource_lookup() -> Result<()> {
    let key = "materials/prism.json";
    let mut files = Files {
        package: HashMap::new(),
        roots: vec![Path::new("examples/Prism").canonicalize()?],
    };
    assert_eq!(read(&files, key)["passes"][0]["shader"], "prism");
    assert!(files.get("materials/../scene.json").is_none());
    assert!(files.get("materials/prism.json:stream").is_none());
    files.package.insert(key, b"{}");
    assert_eq!(read(&files, key), json!({}));
    Ok(())
}
