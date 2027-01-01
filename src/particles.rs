use super::*;
pub(super) struct Emitter {
    count: i32,
    period: f32,
    depth: [f32; 4],
    trail: [f32; 2],
    kind: String,
    curve: [f32; 4],
    wave: [f32; 4],
    pull: [f32; 4],
    random_angle: bool,
    additive: bool,
    soft: bool,
    extent: [f32; 2],
    offset: [f32; 2],
    vel: [f32; 4],
    life: [f32; 4],
    gravity: [f32; 2],
    grid: [f32; 4],
    params: [f32; 4],
    sprite: [f32; 2],
    tint: [f32; 3],
    pub bird: bool,
}
pub(super) unsafe fn compile(g: &Context) -> Result<Program> {
    program(
        g,
        include_str!("particles.vert"),
        r#"#version 330 core
 in vec2 uv,local;in float fade;uniform bool soft;
 uniform sampler2D img;uniform vec3 tint;
 out vec4 pixel;
 void main(){vec4 c=texture(img,uv);pixel=vec4(c.rgb*tint,c.a*fade*(soft?exp(-12.*dot(local,local)):1.));}"#,
    )
}
impl Emitter {
    pub(super) fn new(
        def: &Value,
        obj: &Value,
        tex: Tex,
        blob: Option<&[u8]>,
        material: &Value,
    ) -> Self {
        let overrides = &obj["instanceoverride"];
        let pick = |k: &str| scalar(&overrides[k], 1.);
        let emitter = &def["emitter"][0];
        let mut vel = [0.; 4];
        let mut life = [4., 4., 18., 22.];
        let mut alpha = pick("alpha");
        let mut angular = 0.;
        let mut tint = [1.; 3];
        let mut depth = [vector(&emitter["origin"], [0.; 3])[2], 0., 0., 0.];
        for v in arr(&def["initializer"]) {
            match string(&v["name"]) {
                "lifetimerandom" => {
                    life[0] = scalar(&v["min"], 2.) * pick("lifetime");
                    life[1] = scalar(&v["max"], 4.) * pick("lifetime");
                }
                "sizerandom" => {
                    life[2] = scalar(&v["min"], 16.) * pick("size");
                    life[3] = scalar(&v["max"], 24.) * pick("size");
                }
                "velocityrandom" => {
                    let [x, y, z] = vector(&v["min"], [0.; 3]);
                    let [u, w, a] = vector(&v["max"], [0.; 3]);
                    depth[2] = z * pick("speed");
                    depth[3] = a * pick("speed");
                    vel = [x, y, u, w].map(|n| n * pick("speed"));
                }
                "colorrandom" => tint = vector(&v["max"], [255.; 3]).map(|c| c / 255.),
                "alpharandom" => alpha *= scalar(&v["max"], 1.),
                "angularvelocityrandom" => angular = vector(&v["max"], [0.; 3])[2],
                _ => (),
            }
        }
        let random_angle = arr(&def["initializer"])
            .iter()
            .any(|v| v["name"] == "rotationrandom");
        let mut curve = [0.12, 0.76, 1., 1.];
        let mut wave = [0.; 4];
        let mut pull = [0.; 4];
        let mut gravity = [0.; 2];
        let mut drag = 0.;
        for op in arr(&def["operator"]) {
            match string(&op["name"]) {
                "alphafade" => {
                    curve[0] = scalar(&op["fadeintime"], 0.1);
                    curve[1] = scalar(&op["fadeouttime"], 0.9);
                }
                "sizechange" => {
                    curve[2] = scalar(&op["startvalue"], 1.);
                    curve[3] = scalar(&op["endvalue"], 1.);
                }
                "oscillateposition" => {
                    let [x, y] = vector(&op["mask"], [1., 1.]);
                    wave = [
                        x,
                        y,
                        scalar(&op["frequencymax"], 1.),
                        scalar(&op["scalemax"], 1.),
                    ];
                }
                "controlpointattract" => {
                    let [x, y] = vector(&op["origin"], [0., 0.]);
                    pull = [x, y, scalar(&op["scale"], 0.), scalar(&op["threshold"], 0.)];
                }
                _ => (),
            }
            if op["name"] == "movement" {
                gravity = vector(&op["gravity"], gravity);
                drag = scalar(&op["drag"], 0.);
            }
        }
        let mut grid = [1., 1., 1., 0.];
        let mut sprite = [1., 1.];
        if let Some(b) = blob {
            if let Some(i) = b.windows(8).rposition(|w| w == b"TEXS0003") {
                if b.len() >= i + 25 {
                    let n = |start: usize| {
                        u32::from_le_bytes(b[i + start..i + start + 4].try_into().unwrap()) as f32
                    };
                    let (frames, fw, fh) = (n(9), n(13), n(17));
                    if fw >= 1.
                        && fh >= 1.
                        && fw <= tex.w as f32
                        && fh <= tex.h as f32
                        && frames > 0.
                    {
                        sprite = [fw / tex.w as f32, fh / tex.h as f32];
                        grid = [
                            (1. / sprite[0]).floor(),
                            (1. / sprite[1]).floor(),
                            frames,
                            24.,
                        ];
                    }
                }
            }
        }
        let max = scalar(&def["maxcount"], 50.) * pick("count");
        let rate = scalar(&emitter["rate"], 10.) * pick("rate");
        let count = (rate * life[1])
            .max(scalar(&emitter["instantaneous"], 0.))
            .min(max)
            .clamp(0., 2048.)
            .ceil() as i32;
        let period = if rate > 0. { count as f32 / rate } else { 0. };
        let renderer = &def["renderer"][0];
        let trail = if renderer["name"] == "spritetrail" {
            [
                scalar(&renderer["length"], 0.01),
                scalar(&renderer["maxlength"], 100.),
            ]
        } else {
            [0.; 2]
        };
        let radius = scalar(&emitter["distancemax"], 0.);
        let extent = if emitter["name"] == "boxrandom" {
            vector(&emitter["distancemax"], [radius; 2])
        } else {
            vector(&emitter["directions"], [1., 1.]).map(|v| v * radius)
        };
        let offset = vector(&emitter["origin"], [0., 0.]);
        depth[1] = if emitter["name"] == "boxrandom" {
            vector(&emitter["distancemax"], [0.; 3])[2]
        } else {
            vector(&emitter["directions"], [1.; 3])[2] * radius
        };
        let tint = vector(&overrides["colorn"], tint);
        Self {
            curve,
            wave,
            pull,
            random_angle,
            additive: material["blending"] == "additive",
            soft: material["textures"][0] == "util/white",
            count,
            period,
            depth,
            trail,
            kind: string(&material["textures"][0]).into(),
            extent,
            offset,
            vel,
            life,
            gravity,
            grid,
            sprite,
            tint,
            params: [alpha, drag, angular, 0.],
            bird: string(&obj["particle"]).to_lowercase().contains("bird"),
        }
    }
    pub(super) unsafe fn draw(
        &self,
        g: &Context,
        p: Program,
        tex: Tex,
        canvas: [f32; 2],
        origin: [f32; 3],
        camera: Option<&mesh::Camera>,
        t: f32,
        scale: [f32; 3],
        style: &crate::library::Style,
        temple: bool,
        instance: &Value,
    ) {
        let opacity = if temple {
            if !style.weather {
                return;
            }
            match self.kind.as_str() {
                "particle/drop" | "particle/water/ripple_single" => style.rain,
                "particle/nature/leaves7" => style.leaves as u8 as f32,
                "particle/fog/fog1" => style.fog,
                "particle/lightning/lightning3" => style.flash as u8 as f32,
                _ => 1.,
            }
        } else {
            1.
        };
        if opacity <= 0. {
            return;
        }
        g.use_program(Some(p));
        g.active_texture(TEXTURE0);
        g.bind_texture(TEXTURE_2D, Some(tex.id));
        g.enable(BLEND);
        g.blend_func(
            SRC_ALPHA,
            if self.additive {
                ONE
            } else {
                ONE_MINUS_SRC_ALPHA
            },
        );
        let loc = |k| g.get_uniform_location(p, k);
        g.uniform_1_i32(loc("soft").as_ref(), self.soft as _);
        g.uniform_1_i32(loc("randomAngle").as_ref(), self.random_angle as _);
        let center = [
            origin[0] + self.offset[0] * scale[0],
            origin[1] + self.offset[1] * scale[1],
        ];
        g.uniform_1_i32(loc("worldSpace").as_ref(), camera.is_some() as _);
        if let Some(camera) = camera {
            g.uniform_matrix_4_f32_slice(loc("vp").as_ref(), false, &camera.vp.to_cols_array());
            let [z, r, a, b] = self.depth;
            g.uniform_4_f32(
                loc("zMotion").as_ref(),
                origin[2] + z * scale[2],
                r * scale[2],
                a * scale[2],
                b * scale[2],
            );
        }
        g.uniform_1_f32(loc("period").as_ref(), self.period);
        let mut params = self.params;
        params[0] *= opacity;
        for (k, [x, y]) in [
            ("center", center),
            ("layerScale", [scale[0], scale[1]]),
            ("trail", self.trail),
            ("canvas", canvas),
            ("gravity", self.gravity),
            ("extent", self.extent),
            ("sprite", self.sprite),
        ] {
            g.uniform_2_f32(loc(k).as_ref(), x, y);
        }
        for (k, [a, b, c, d]) in [
            ("curve", self.curve),
            ("wave", self.wave),
            ("pull", self.pull),
            ("velocity", self.vel),
            ("grid", self.grid),
            ("lifeSize", self.life),
            ("params", params),
        ] {
            g.uniform_4_f32(loc(k).as_ref(), a, b, c, d);
        }
        let tint = vector(&instance["colorn"], self.tint);
        g.uniform_3_f32(loc("tint").as_ref(), tint[0], tint[1], tint[2]);
        g.uniform_1_f32(loc("time").as_ref(), t);
        g.draw_arrays_instanced(TRIANGLE_STRIP, 0, 4, self.count);
    }
}

// Procedural stand-ins for missing particle textures, in normalized sprite space.
pub(super) fn builtin(name: &str) -> Option<Layer> {
    let shape = match name {
        "particle/halo" | "particle/glow" | "particle/soft" => 0,
        "particle/drop" => 1,
        "particle/water/ripple_single" => 2,
        "particle/nature/leaves7" => 3,
        "particle/fog/fog1" => 4,
        "particle/light/light_shafts_6" => 5,
        "particle/lightning/lightning3" => 6,
        _ => return None,
    };
    let mut pixels = Vec::with_capacity(128 * 128 * 4);
    for j in 0..128 {
        for i in 0..128 {
            let x = (i as f32 - 63.5) / 64.;
            let y = (j as f32 - 63.5) / 64.;
            let r = x * x + y * y;
            let a = match shape {
                1 => (-12. * x * x - 3. * y * y).exp(),
                2 => 0.62 * (-380. * ((x * x + 4. * y * y).sqrt() - 0.78).powi(2)).exp(),
                3 => (1. - x.abs() - 3.2 * (y - 0.18 * x * x).abs()) * 6.,
                4 => {
                    (1. - r).max(0.).powi(2)
                        * (0.77 + 0.14 * (x * 13. + y * 4.).sin() + 0.09 * (y * 19. - x * 5.).cos())
                }
                5 => (-32. * (x + y * 0.17).powi(2)).exp() * (1. - y * y),
                6 => {
                    let bolt = x
                        + 0.1 * (y * 12.).sin()
                        + 0.04 * (y * 43.).sin()
                        + 0.02 * (y * 119.).cos();
                    (-60. * bolt.abs()).exp() * (1. - y * y)
                }
                _ => (-5.8 * r).exp(),
            };
            pixels.extend([255, 255, 255, (255. * a.clamp(0., 1.)) as u8])
        }
    }
    Some(rgba(128, 128, pixels))
}
