use crate::{scene::Scene, Result};
use glow::*;
use std::ffi::CString;
use windows_sys::Win32::{
    Foundation::*,
    Graphics::{Gdi::*, OpenGL::*},
    System::{LibraryLoader::*, SystemInformation::*},
};
pub struct Renderer {
    g: Context,
    loopback: Option<crate::spectrum::Loopback>,
    attempted: bool,
    pub pointer: [f32; 2],
    pub down: bool,
    pub views: Vec<[i32; 4]>,
    graph: Option<crate::graph::Graph>,
    temple: bool,
    bound: Vec<Texture>,
    dc: HDC,
    hwnd: HWND,
    dim: (i32, i32),
    pub style: crate::library::Style,
    rc: HGLRC,
    program: Program,
    clock: Texture,
    last: String,
}
impl Renderer {
    pub unsafe fn gpu(&self) -> String {
        self.g.get_parameter_string(RENDERER)
    }
    pub fn suspend_audio(&mut self) {
        self.loopback = None;
        self.attempted = false;
    }
    pub fn audio_ready(&self) -> bool {
        self.loopback.is_some()
    }
    pub fn dynamic(&self) -> bool {
        self.graph.is_some()
    }
    pub unsafe fn new(
        hwnd: HWND,
        item: &crate::library::Item,
        load: impl FnOnce() -> Result<Scene>,
    ) -> Result<(Self, Scene)> {
        let dc = GetDC(hwnd);
        let fmt = PIXELFORMATDESCRIPTOR {
            nSize: std::mem::size_of::<PIXELFORMATDESCRIPTOR>() as _,
            nVersion: 1,
            dwFlags: PFD_DRAW_TO_WINDOW | PFD_SUPPORT_OPENGL | PFD_DOUBLEBUFFER,
            cColorBits: 32,
            ..std::mem::zeroed()
        };
        if GetPixelFormat(dc) == 0 && SetPixelFormat(dc, ChoosePixelFormat(dc, &fmt), &fmt) == 0 {
            return Err("Pixel format error".into());
        }
        let rc = wglCreateContext(dc);
        if wglMakeCurrent(dc, rc) == 0 {
            return Err("Cannot start OpenGL".into());
        }
        let lib = GetModuleHandleA(c"opengl32.dll".as_ptr().cast());
        let g = Context::from_loader_function(|s| {
            let name = CString::new(s).unwrap();
            let key = name.as_ptr().cast();
            wglGetProcAddress(key)
                .or_else(|| GetProcAddress(lib, key))
                .map_or(std::ptr::null(), |p| p as *const _)
        });

        let program = g.create_program()?;
        const VERTEX: &str = r#"#version 330 core
        void main(){
            gl_Position=vec4((gl_VertexID==1?3.:-1.),(gl_VertexID==2?3.:-1.),0.,1.);
        }"#;
        for (ty, source) in [
            (VERTEX_SHADER, VERTEX),
            (FRAGMENT_SHADER, include_str!("temple.frag")),
        ] {
            let sh = g.create_shader(ty)?;
            g.shader_source(sh, source);
            g.compile_shader(sh);
            if !g.get_shader_compile_status(sh) {
                return Err(g.get_shader_info_log(sh).into());
            }
            g.attach_shader(program, sh);
            g.delete_shader(sh);
        }
        g.link_program(program);
        if !g.get_program_link_status(program) {
            return Err(g.get_program_info_log(program).into());
        }
        g.use_program(Some(program));
        g.bind_vertex_array(Some(g.create_vertex_array()?));
        g.pixel_store_i32(UNPACK_ALIGNMENT, 1);
        let mut scene = load()?;
        let mut clock = None;
        let mut bound = vec![];
        for (i, key) in [
            "bg", "depthMap", "wind", "maskTex", "birds", "digits", "grain",
        ]
        .iter()
        .enumerate()
        {
            let tex = g.create_texture()?;
            bound.push(tex);
            g.active_texture(TEXTURE0 + i as u32);
            g.bind_texture(TEXTURE_2D, Some(tex));
            g.uniform_1_i32(g.get_uniform_location(program, key).as_ref(), i as _);
            for param in [TEXTURE_MAG_FILTER, TEXTURE_MIN_FILTER] {
                g.tex_parameter_i32(TEXTURE_2D, param, LINEAR as _)
            }
            if i != 6 {
                for param in [TEXTURE_WRAP_S, TEXTURE_WRAP_T] {
                    g.tex_parameter_i32(TEXTURE_2D, param, CLAMP_TO_EDGE as _)
                }
            }
            if i == 5 {
                clock = Some(tex);
                g.tex_parameter_i32(TEXTURE_2D, TEXTURE_MIN_FILTER, LINEAR_MIPMAP_LINEAR as _)
            } else if i == 6 {
                let mut seed = 118u32;
                let data: Vec<_> = (0..65536)
                    .map(|_| {
                        seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
                        (seed >> 24) as u8
                    })
                    .collect();
                g.tex_image_2d(
                    TEXTURE_2D,
                    0,
                    R8 as _,
                    256,
                    256,
                    0,
                    RED,
                    UNSIGNED_BYTE,
                    PixelUnpackData::Slice(Some(&data)),
                );
            } else {
                let l = &scene.layers[i];
                if matches!(l.format, RED | RG | RGBA) {
                    g.tex_image_2d(
                        TEXTURE_2D,
                        0,
                        l.format as _,
                        l.w,
                        l.h,
                        0,
                        l.format,
                        UNSIGNED_BYTE,
                        PixelUnpackData::Slice(Some(&l.data)),
                    )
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
            }
            let err = g.get_error();
            if err != glow::NO_ERROR {
                return Err(format!("OpenGL {key}: {err:x}").into());
            }
        }
        let dim = (scene.layers[0].w, scene.layers[0].h);
        // The temple shader and scene graph share the same source textures.
        let mut textures = std::collections::HashMap::new();
        if item.kind == "temple" && item.style.original {
            for ((name, layer), &id) in crate::scene::TEMPLE_LAYERS.iter().zip(&scene.layers).zip(&bound) {
                textures.insert((*name).to_owned(), crate::effects::Tex {
                    id, w: layer.w, h: layer.h,
                });
            }
        }
        scene.layers.clear();
        let package = scene.package.take();
        let graph =
            if item.style.original && matches!(item.kind.as_str(), "temple" | "scene" | "layer") {
                let mut props = item.style.props.clone();
                if item.kind == "temple" {
                    props["clock"] = item.style.clock.into();
                    props["_24hformat"] = item.style.military.into();
                }
                match package.ok_or_else(|| "Не удалось прочитать пакет сцены".into())
                    .and_then(|package| crate::graph::Graph::new(
                    &g,
                    package,
                    textures,
                    scene.font_key.take().map(|key| (key, scene.font.clone())),
                    &props,
                    item.style.scripts,
                    item.style.quality,
                )) {
                    Ok(graph) => Some(graph),
                    Err(e) => {
                        let _ = std::fs::write(
                            crate::library::root().join("scene-report.txt"),
                            format!("Резервный режим: {e}"),
                        );
                        None
                    }
                }
            } else {
                None
            };
        for (i, key) in bound.iter().enumerate() {
            g.active_texture(TEXTURE0 + i as u32);
            g.bind_texture(TEXTURE_2D, Some(*key));
        }

        Ok((Self {
            g,
            loopback: None,
            attempted: false,
            pointer: [0.; 2],
            down: false,
            views: vec![],
            dc,
            hwnd,
            graph,
            temple: item.kind == "temple",
            bound,
            dim,
            style: Default::default(),
            rc,
            program,
            clock: clock.unwrap(),
            last: String::new(),
        }, scene))
    }
    pub unsafe fn upload(&self, l: &crate::scene::Layer) -> Result<()> {
        if self.dim != (l.w, l.h) || l.data.len() != l.w as usize * l.h as usize * 4 {
            return Err("Размер кадра изменился".into());
        }
        self.g.active_texture(TEXTURE0);
        self.g.tex_sub_image_2d(
            TEXTURE_2D,
            0,
            0,
            0,
            l.w,
            l.h,
            l.format,
            UNSIGNED_BYTE,
            PixelUnpackData::Slice(Some(&l.data)),
        );
        Ok(())
    }
    unsafe fn update_clock(&mut self, scene: &Scene) {
        let mut st = std::mem::zeroed();
        GetLocalTime(&mut st);
        let h = if scene.military {
            st.wHour
        } else {
            (st.wHour + 11) % 12 + 1
        };
        let label = format!("{h:02}:{:02}", st.wMinute);
        if self.last == label {
            return;
        }
        let mut data = vec![0u8; 1024 * 512];
        let glyphs: Vec<_> = label
            .chars()
            .map(|ch| {
                scene
                    .font
                    .rasterize(ch, if scene.audio.is_empty() { 385. } else { 490. })
            })
            .collect();
        let mut x = (1024
            - glyphs
                .iter()
                .map(|(m, _)| m.advance_width as i32)
                .sum::<i32>())
            / 2;
        for (m, alpha) in glyphs {
            for j in 0..m.height {
                for i in 0..m.width {
                    let px = x + m.xmin + i as i32;
                    let py = 426 - m.ymin - m.height as i32 + j as i32;
                    if (0..1024).contains(&px) && (0..512).contains(&py) {
                        data[(py * 1024 + px) as usize] = alpha[j * m.width + i];
                    }
                }
            }
            x += m.advance_width as i32;
        }
        let g = &self.g;
        g.active_texture(TEXTURE5);
        g.bind_texture(TEXTURE_2D, Some(self.clock));
        g.tex_image_2d(
            TEXTURE_2D,
            0,
            R8 as _,
            1024,
            512,
            0,
            RED,
            UNSIGNED_BYTE,
            PixelUnpackData::Slice(Some(&data)),
        );
        g.generate_mipmap(TEXTURE_2D);
        self.last = label;
    }
    pub unsafe fn draw(
        &mut self,
        s: &Scene,
        w: i32,
        h: i32,
        t: f32,
        m: [f32; 2],
        weather: bool,
        capture: bool,
    ) -> Result<()> {
        if s.clock && !(self.temple && self.dynamic()) {
            self.update_clock(s);
        }
        let g = &self.g;
        if self.style.reactive && !self.attempted {
            self.attempted = true;
            match crate::spectrum::Loopback::open() {
                Ok(stream) => self.loopback = Some(stream),
                Err(e) => {
                    let _ = std::fs::write(
                        crate::library::root().join("audio-error.txt"),
                        e.to_string(),
                    );
                }
            }
        }
        if !self.style.reactive {
            self.loopback = None;
            self.attempted = false;
        }
        let audio = self.loopback.as_mut().and_then(|stream| stream.poll().ok());
        let strength = self.style.motion();
        let m = m.map(|x| x * strength);
        let pointer = self.pointer.map(|x| x * strength);
        let pulse = audio.map_or(0., |b| b.bass()) * self.style.response;
        if let Some(graph) = &mut self.graph {
            self.style.weather = weather;
            let result = graph.draw(
                g,
                t,
                m,
                w,
                h,
                &self.style,
                audio,
                pointer,
                self.down && strength > 0.,
            );
            self.dim = (result.w, result.h);
            for (i, key) in self.bound.iter().enumerate() {
                g.active_texture(TEXTURE0 + i as u32);
                g.bind_texture(TEXTURE_2D, Some(if i == 0 { result.id } else { *key }));
            }
            g.use_program(Some(self.program));
        }
        g.viewport(0, 0, w, h);
        let loc = |k| g.get_uniform_location(self.program, k);
        g.uniform_2_f32(loc("resolution").as_ref(), w as _, h as _);
        let m = if self.graph.is_some() { [0.; 2] } else { m };
        g.uniform_2_f32(loc("mouse").as_ref(), m[0], m[1]);
        for (k, v) in [
            ("t", t),
            (
                "showClock",
                (s.clock && (self.graph.is_none() || !self.temple)) as i32 as f32,
            ),
            (
                "weather",
                (weather && !(self.temple && self.graph.is_some())) as i32 as f32,
            ),
        ] {
            g.uniform_1_f32(loc(k).as_ref(), v)
        }
        let a = &self.style;
        for (k, v) in [
            (
                "flatMode",
                (!self.temple || self.graph.is_some()) as u8 as f32,
            ),
            ("aspect", self.dim.0 as f32 / self.dim.1 as f32),
            ("fitMode", a.fit as f32),
            ("zoom", a.zoom.clamp(1., 4.)),
            ("brightness", a.brightness * (1. + pulse)),
            ("contrast", a.contrast),
            ("saturation", a.saturation),
            ("clockSize", a.size.max(0.1)),
            ("clockX", a.x),
            ("clockY", a.y),
            ("opacity", a.opacity),
            ("rainLevel", a.rain),
            ("fogLevel", a.fog),
            ("flashes", a.flash as u8 as f32),
            ("shafts", self.temple as u8 as f32),
            (
                "flock",
                (a.birds && self.temple && !self.graph.as_ref().is_some_and(|v| v.has_birds)) as u8
                    as f32,
            ),
            ("foliage", a.leaves as u8 as f32),
        ] {
            g.uniform_1_f32(loc(k).as_ref(), v)
        }
        g.uniform_3_f32(
            loc("tint").as_ref(),
            a.tint[0] as f32 / 255.,
            a.tint[1] as f32 / 255.,
            a.tint[2] as f32 / 255.,
        );
        if self.views.is_empty() {
            g.draw_arrays(TRIANGLES, 0, 3);
        } else {
            for &[x, y, vw, vh] in &self.views {
                g.viewport(x, y, vw, vh);
                g.uniform_2_f32(loc("resolution").as_ref(), vw as f32, vh as f32);
                g.uniform_2_f32(loc("screenOrigin").as_ref(), x as f32, y as f32);
                g.draw_arrays(TRIANGLES, 0, 3);
            }
            g.uniform_2_f32(loc("screenOrigin").as_ref(), 0., 0.);
        }
        if capture {
            let mut data = vec![0; w as usize * h as usize * 3];
            g.read_pixels(
                0,
                0,
                w,
                h,
                RGB,
                UNSIGNED_BYTE,
                PixelPackData::Slice(Some(&mut data)),
            );
            let mut enc = png::Encoder::new(
                std::fs::File::create("Wallpaper-preview.png")?,
                w as _,
                h as _,
            );
            enc.set_color(png::ColorType::Rgb);
            enc.write_header()?.write_image_data(
                &data
                    .chunks(w as usize * 3)
                    .rev()
                    .flatten()
                    .copied()
                    .collect::<Vec<_>>(),
            )?;
        }
        let err = g.get_error();
        if err != 0 {
            return Err(format!("Frame error {err}").into());
        }
        if SwapBuffers(self.dc) == 0 {
            return Err("SwapBuffers failed".into());
        }
        Ok(())
    }
}
impl Drop for Renderer {
    fn drop(&mut self) {
        unsafe {
            wglMakeCurrent(std::ptr::null_mut(), std::ptr::null_mut());
            wglDeleteContext(self.rc);
            ReleaseDC(self.hwnd, self.dc);
        }
    }
}
