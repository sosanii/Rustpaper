use super::*;
use glam::{EulerRot, Mat4, Quat, Vec3};
const VS: &str = r#"#version 330 core
layout(location=0) in vec3 position;
layout(location=1) in vec3 normal;
layout(location=2) in vec3 color;
layout(location=3) in vec2 uv;
layout(location=4) in vec4 joints;
layout(location=5) in vec4 weights;
uniform mat4 bones[96],canonical;
uniform bool rigged,worldSpace;uniform mat4 viewProjection;
out vec2 st;
out vec3 N,C,P;
uniform mat4 rotation;
uniform vec2 center,span;
void main(){
 mat4 skin=mat4(1.);
 float total=dot(weights,vec4(1.));
 if(rigged && total>0.0001){
  skin=mat4(0.);
  for(int j=0;j<4;j++)skin+=bones[int(joints[j])]*(weights[j]/total);
 }
 st=uv;
 vec3 p=(rotation*canonical*skin*vec4(position,1)).xyz;
 float depth=3.-p.z;
 gl_Position=vec4((center+span*p.xy*3./depth)*depth,-p.z,depth);
 if(worldSpace)gl_Position=viewProjection*vec4(p,1.);
 N=mat3(rotation*skin)*normal;P=p;C=color;
}"#;
const FS: &str = r#"#version 330 core
in vec3 N,C,P; in vec2 st; uniform sampler2D diffuse; uniform bool flatImage;
uniform vec4 tint; uniform bool facets; uniform vec3 eyePos;
out vec4 frag;
void main(){
 vec3 normal=normalize(N);if(facets){normal=normalize(cross(dFdx(P),dFdy(P)));if(dot(normal,eyePos-P)<0.)normal=-normal;}
 vec3 light=normalize(vec3(-.6,.9,1.));
 vec3 eye=normalize(eyePos-P);
 float rim=pow(1.-abs(dot(normal,eye)),3.);
 float spec=pow(max(0.,dot(normal,normalize(light+eye))),40.);
 vec3 rgb=C*tint.rgb*(.18+.82*max(0.,dot(normal,light)))+vec3(.35,.68,1.)*rim*.6+spec*.6;
 vec4 albedo=texture(diffuse,st);if(albedo.a<0.001)discard;frag=vec4(flatImage?C*tint.rgb:rgb,tint.a)*albedo;
}"#;
fn geometry(name: &str, bytes: &[u8]) -> Result<Vec<f32>> {
    let mut data = vec![];
    let mut lo = Vec3::splat(f32::INFINITY);
    let mut hi = -lo;
    let mut append =
        |pos: &[Vec3], normals: &[Vec3], indices: &[u32], color: [f32; 3]| -> Result<()> {
            if data.len() + indices.len() * 9 > 27_000_000 {
                return Err("Модель больше миллиона треугольников".into());
            }
            for tri in indices.chunks_exact(3) {
                let mut p = [Vec3::ZERO; 3];
                for i in 0..3 {
                    p[i] = *pos
                        .get(tri[i] as usize)
                        .ok_or("Недопустимый индекс вершины")?;
                    if !p[i].is_finite() {
                        return Err("Некорректная вершина".into());
                    }
                }
                let n = (p[1] - p[0]).cross(p[2] - p[0]).normalize_or_zero();
                if n == Vec3::ZERO {
                    continue;
                }
                for i in 0..3 {
                    lo = lo.min(p[i]);
                    hi = hi.max(p[i]);
                    data.extend(p[i].to_array());
                    data.extend(
                        normals
                            .get(tri[i] as usize)
                            .copied()
                            .unwrap_or(n)
                            .to_array(),
                    );
                    data.extend(color);
                }
            }
            Ok(())
        };
    if name.to_ascii_lowercase().ends_with(".obj") {
        let opts = tobj::LoadOptions {
            triangulate: true,
            single_index: true,
            ignore_lines: true,
            ignore_points: true,
            ..Default::default()
        };
        let (models, _) = tobj::load_obj_buf(&mut std::io::Cursor::new(bytes), &opts, |_| {
            Ok(Default::default())
        })?;
        let vectors = |v: &[f32]| v.chunks_exact(3).map(Vec3::from_slice).collect::<Vec<_>>();
        for m in models {
            let s = m.mesh;
            append(
                &vectors(&s.positions),
                &vectors(&s.normals),
                &s.indices,
                [0.65, 0.82, 1.],
            )?;
        }
    } else {
        let doc = gltf::Gltf::from_slice(bytes)?;
        let bin = doc
            .blob
            .as_deref()
            .ok_or("Нужен GLB с встроенной геометрией")?;
        let scene = doc
            .default_scene()
            .or_else(|| doc.scenes().next())
            .ok_or("Нет сцены glTF")?;
        let mut stack: Vec<_> = scene.nodes().map(|n| (n, Mat4::IDENTITY)).collect();
        let mut visited = 0;
        while let Some((node, parent)) = stack.pop() {
            visited += 1;
            if visited > 8192 {
                return Err("Слишком много узлов".into());
            }
            let transform = parent * Mat4::from_cols_array_2d(&node.transform().matrix());
            for child in node.children() {
                stack.push((child, transform))
            }
            if let Some(mesh) = node.mesh() {
                for p in mesh.primitives() {
                    if p.mode() != gltf::mesh::Mode::Triangles {
                        continue;
                    }
                    let reader = p.reader(|b| if b.index() == 0 { Some(bin) } else { None });
                    let pos: Vec<_> = reader
                        .read_positions()
                        .ok_or("Нет координат")?
                        .map(|a| transform.transform_point3(a.into()))
                        .collect();
                    let rot = transform.inverse().transpose();
                    let normals: Vec<_> = reader
                        .read_normals()
                        .into_iter()
                        .flatten()
                        .map(|a| rot.transform_vector3(a.into()).normalize_or_zero())
                        .collect();
                    let indices: Vec<_> = reader
                        .read_indices()
                        .map(|i| i.into_u32().collect())
                        .unwrap_or_else(|| (0..pos.len() as u32).collect());
                    let [r, g, b, _] = p.material().pbr_metallic_roughness().base_color_factor();
                    append(&pos, &normals, &indices, [r, g, b])?;
                }
            }
        }
    }
    if data.is_empty() {
        return Err("Нет треугольников".into());
    }
    let center = (lo + hi) * 0.5;
    let size = (hi - lo).max_element().max(0.00001);
    for v in data.chunks_exact_mut(9) {
        let pt = (Vec3::from_slice(v) - center) * 1.6 / size;
        v[..3].copy_from_slice(&pt.to_array())
    }
    Ok(data)
}
pub(super) struct Lighting {
    pub ambient: [f32; 3],
    pub sky: [f32; 3],
    pub points: Vec<([f32; 3], [f32; 4])>,
}
pub(super) struct Camera {
    pub(super) vp: Mat4,
    eye: Vec3,
}
impl Camera {
    pub(super) fn new(doc: &Value, canvas: [f32; 2]) -> Option<Self> {
        let c = &doc["camera"];
        let g = &doc["general"];
        if !g["orthogonalprojection"].is_null() || c["eye"].is_null() {
            return None;
        }
        let eye = Vec3::from_array(vector(&c["eye"], [0., 0., 3.]));
        let center = Vec3::from_array(vector(&c["center"], [0.; 3]));
        let up = Vec3::from_array(vector(&c["up"], [0., 1., 0.])).normalize_or_zero();
        if (eye - center).cross(up).length_squared() < 1e-10 {
            return None;
        }
        let near = scalar(&g["nearz"], 0.1).max(0.001);
        let far = scalar(&g["farz"], 10000.).max(near + 1.);
        let fov = scalar(&c["fov"], scalar(&g["fov"], 50.)).clamp(0.1, 179.9);
        let vp = Mat4::from_scale(Vec3::new(1., -1., 1.))
            * Mat4::perspective_rh_gl(fov.to_radians(), canvas[0] / canvas[1], near, far)
            * Mat4::look_at_rh(eye, center, up);
        Some(Self { vp, eye })
    }
}
struct Surface {
    first: i32,
    count: i32,
    settings: Value,
    tex: Tex,
    shader: Option<(Pass, [Tex; 8])>,
}
pub(super) struct Mesh {
    vao: VertexArray,
    p: Program,
    rig: mdl::Rig,
    normalize: Mat4,
    parts: Vec<Surface>,
    flat: bool,
}
impl Mesh {
    pub(super) unsafe fn new(
        g: &Context,
        key: &str,
        b: &[u8],
        o: &Value,
        files: &Files,
        textures: &mut HashMap<String, Tex>,
        log: &mut Vec<String>,
        props: &Value,
    ) -> Result<Self> {
        let flat = o["image"].is_string();
        let native = b.starts_with(b"MDLV");
        let mut parts = vec![];
        let mut rig = mdl::Rig::default();
        let mut normalize = Mat4::IDENTITY;
        let white = textures["util/white"];
        let vertices = if native {
            let m = mdl::parse(b, o["skin"].as_u64().unwrap_or(0) as usize, flat)?;
            rig = m.rig;
            normalize = m.normalize;
            for part in m.parts {
                let mat = read(files, &part.material);
                let fallback = [Value::Null];
                let passes = mat["passes"]
                    .as_array()
                    .filter(|a| !a.is_empty())
                    .map(Vec::as_slice)
                    .unwrap_or(&fallback);
                for material in passes.iter().take(32) {
                    let name = string(resolved(&material["textures"][0], props));
                    let tex = if name.is_empty() {
                        if !part.material.is_empty() && mat.is_null() {
                            log.push(format!("MDL: нет материала {}", part.material))
                        }
                        white
                    } else {
                        asset(g, files, textures, name).unwrap_or_else(|e| {
                            log.push(e.to_string());
                            white
                        })
                    };

                    let key = string(&material["shader"]);
                    let mut shader = None;
                    if !key.is_empty() && key != "generic" && key != "genericimage" {
                        let source = |ext: &str| {
                            let mut source = String::new();
                            expand(
                                files,
                                &format!("shaders/{key}.{ext}"),
                                &mut Default::default(),
                                &mut source,
                            )?;
                            Some(source)
                        };
                        if let (Some(vs), Some(fs)) = (source("vert"), source("frag")) {
                            match Pass::build(
                                g,
                                &vs,
                                &fs,
                                material,
                                &Value::Null,
                                &json!({"wp_mesh":true}),
                                props,
                            ) {
                                Ok(pass) => {
                                    let mut inputs = [white; 8];
                                    inputs[0] = tex;
                                    for (&i, path) in &pass.inputs {
                                        if i < 8 {
                                            if let Ok(t) = asset(g, files, textures, path) {
                                                inputs[i] = t
                                            }
                                        }
                                    }
                                    log.push(format!("GLSL 3D {key}: OK"));
                                    shader = Some((pass, inputs))
                                }
                                Err(e) => log.push(format!("GLSL 3D {key}: {e}")),
                            }
                        } else {
                            log.push(format!("Нет исходников GLSL 3D {key}"))
                        }
                    }
                    parts.push(Surface {
                        settings: material.clone(),
                        first: part.first,
                        count: part.count,
                        tex,
                        shader,
                    });
                }
            }
            m.vertices
        } else {
            let data = geometry(key, b)?;
            parts.push(Surface {
                first: 0,
                count: (data.len() / 9) as i32,
                settings: Value::Null,
                tex: white,
                shader: None,
            });
            data
        };
        let prior = g.get_parameter_vertex_array(VERTEX_ARRAY_BINDING);
        let vao = g.create_vertex_array()?;
        g.bind_vertex_array(Some(vao));
        let vbo = g.create_buffer()?;
        g.bind_buffer(ARRAY_BUFFER, Some(vbo));
        let bytes = std::slice::from_raw_parts(vertices.as_ptr().cast::<u8>(), vertices.len() * 4);
        g.buffer_data_u8_slice(ARRAY_BUFFER, bytes, STATIC_DRAW);
        for (n, sz, offset) in [
            (0, 3, 0),
            (1, 3, 12),
            (2, 3, 24),
            (3, 2, 36),
            (4, 4, 44),
            (5, 4, 60),
            (6, 4, 76),
            (7, 2, 92),
        ] {
            if !native && n > 2 {
                break;
            }
            g.enable_vertex_attrib_array(n);
            g.vertex_attrib_pointer_f32(
                n,
                sz,
                FLOAT,
                false,
                if native { (mdl::STRIDE * 4) as i32 } else { 36 },
                offset,
            );
        }
        g.bind_vertex_array(prior);
        Ok(Self {
            vao,
            p: program(g, VS, FS)?,
            rig,
            normalize,
            parts,
            flat,
        })
    }
    pub(super) fn bones(&self) -> Value {
        self.rig.metadata_bones()
    }
    pub(super) fn materials(&self) -> Value {
        Value::Array(
            self.parts
                .iter()
                .map(|p| p.settings["constantshadervalues"].clone())
                .collect(),
        )
    }
    pub(super) fn clips(&self) -> Value {
        self.rig.metadata()
    }
    pub(super) unsafe fn draw(
        &self,
        g: &Context,
        canvas: [f32; 2],
        origin: [f32; 2],
        size: [f32; 2],
        angles: [f32; 3],
        color: [f32; 3],
        alpha: f32,
        time: f32,
        layers: &Value,
        values: &Value,
        snapshot: Tex,
        lighting: &Lighting,
        camera: Option<&Camera>,
        world: [f32; 3],
        scale: [f32; 3],
        mouse: [f32; 2],
        audio: Option<&crate::spectrum::Bands>,
    ) {
        let prior = g.get_parameter_vertex_array(VERTEX_ARRAY_BINDING);
        g.enable(DEPTH_TEST);
        g.depth_func(LESS);
        g.enable(BLEND);
        g.blend_func(SRC_ALPHA, ONE_MINUS_SRC_ALPHA);
        g.use_program(Some(self.p));
        g.bind_vertex_array(Some(self.vao));
        let loc = |s| g.get_uniform_location(self.p, s);
        let [x, y, z] = angles;
        let rotation = Quat::from_euler(EulerRot::ZYX, z, y, x);
        let mat = if camera.is_some() {
            Mat4::from_scale_rotation_translation(scale.into(), rotation, world.into())
        } else {
            Mat4::from_quat(rotation)
        };
        let eye = camera.map_or(Vec3::new(0., 0., 3.), |c| c.eye);
        let canonical = if camera.is_some() {
            Mat4::IDENTITY
        } else {
            self.normalize
        };
        let vp = camera.map_or_else(
            || {
                Mat4::from_cols_array(&[
                    3. * size[0] / canvas[0],
                    0.,
                    0.,
                    0.,
                    0.,
                    -3. * size[1] / canvas[1],
                    0.,
                    0.,
                    1. - 2. * origin[0] / canvas[0],
                    2. * origin[1] / canvas[1] - 1.,
                    -1.,
                    -1.,
                    3. * (2. * origin[0] / canvas[0] - 1.),
                    3. * (1. - 2. * origin[1] / canvas[1]),
                    0.,
                    3.,
                ])
            },
            |c| c.vp,
        );
        g.uniform_3_f32(loc("eyePos").as_ref(), eye.x, eye.y, eye.z);
        g.uniform_1_i32(loc("worldSpace").as_ref(), camera.is_some() as _);
        g.uniform_matrix_4_f32_slice(loc("viewProjection").as_ref(), false, &vp.to_cols_array());
        g.uniform_matrix_4_f32_slice(loc("rotation").as_ref(), false, &mat.to_cols_array());
        g.uniform_2_f32(
            loc("center").as_ref(),
            origin[0] * 2. / canvas[0] - 1.,
            1. - origin[1] * 2. / canvas[1],
        );
        g.uniform_2_f32(
            loc("span").as_ref(),
            size[0] / canvas[0],
            -size[1] / canvas[1],
        );
        g.uniform_4_f32(loc("tint").as_ref(), color[0], color[1], color[2], alpha);
        let palette = self.rig.sample(time, layers, values);
        g.uniform_1_i32(
            loc("facets").as_ref(),
            (!palette.is_empty() && !self.flat) as _,
        );
        g.uniform_1_i32(loc("rigged").as_ref(), (!palette.is_empty()) as _);
        g.uniform_1_i32(loc("flatImage").as_ref(), self.flat as _);
        g.uniform_matrix_4_f32_slice(loc("canonical").as_ref(), false, &canonical.to_cols_array());
        if !palette.is_empty() {
            g.uniform_matrix_4_f32_slice(loc("bones[0]").as_ref(), false, &palette)
        }
        g.active_texture(TEXTURE0);
        for (idx, part) in self.parts.iter().enumerate() {
            let settings = &part.settings;
            if settings["depthtest"] == "disabled" {
                g.disable(DEPTH_TEST)
            } else {
                g.enable(DEPTH_TEST)
            }
            g.depth_func(LEQUAL);
            g.depth_mask(settings["depthwrite"] != "disabled");
            match string(&settings["blending"]) {
                "additive" => g.blend_func(SRC_ALPHA, ONE),
                "multiply" => g.blend_func(DST_COLOR, ZERO),
                _ => g.blend_func(SRC_ALPHA, ONE_MINUS_SRC_ALPHA),
            }
            if matches!(string(&settings["cullmode"]), "normal" | "inverted") {
                g.enable(CULL_FACE);
                g.cull_face(if settings["cullmode"] == "normal" {
                    FRONT
                } else {
                    BACK
                });
            } else {
                g.disable(CULL_FACE)
            }
            let params = &values["materials"][idx];
            if let Some((pass, inputs)) = &part.shader {
                let mut inputs = *inputs;
                let mut copied = false;
                for (&slot, path) in &pass.inputs {
                    if slot < 8 && matches!(path.as_str(), "_rt_FullFrameBuffer" | "_rt_Reflection")
                    {
                        if !copied {
                            g.active_texture(TEXTURE0);
                            g.bind_texture(TEXTURE_2D, Some(snapshot.id));
                            g.copy_tex_sub_image_2d(
                                TEXTURE_2D, 0, 0, 0, 0, 0, snapshot.w, snapshot.h,
                            );
                            copied = true;
                        }
                        inputs[slot] = snapshot;
                    }
                }
                pass.setup(g, time, mouse, &inputs, audio, params);
                let loc = |k: &str| g.get_uniform_location(pass.p, k);
                for (name, matrix) in [
                    ("g_ModelMatrix", mat * canonical),
                    ("g_ViewProjectionMatrix", vp),
                    ("g_ModelViewProjectionMatrix", vp * mat * canonical),
                ] {
                    g.uniform_matrix_4_f32_slice(loc(name).as_ref(), false, &matrix.to_cols_array())
                }
                for (key, [r, gc, b]) in [
                    ("g_LightAmbientColor", lighting.ambient),
                    ("g_LightSkylightColor", lighting.sky),
                ] {
                    g.uniform_3_f32(loc(key).as_ref(), r, gc, b);
                }
                for i in 0..4 {
                    let ([x, y, z], [r, gc, b, radius]) =
                        lighting.points.get(i).copied().unwrap_or_default();
                    g.uniform_3_f32(loc(&format!("g_LightsPosition[{i}]")).as_ref(), x, y, z);
                    g.uniform_4_f32(
                        loc(&format!("g_LightsColorRadius[{i}]")).as_ref(),
                        r,
                        gc,
                        b,
                        radius,
                    );
                }
                g.uniform_3_f32(loc("g_EyePosition").as_ref(), eye.x, eye.y, eye.z);
                if !palette.is_empty() {
                    g.uniform_matrix_4_f32_slice(loc("g_Bones[0]").as_ref(), false, &palette)
                }
            } else {
                g.use_program(Some(self.p));
                g.active_texture(TEXTURE0);
                g.bind_texture(TEXTURE_2D, Some(part.tex.id));
                let constants = &settings["constantshadervalues"];
                let param = |k: &str| params.get(k).unwrap_or(&constants[k]);
                let [r, b, c] = vector(param("color"), [1.; 3]);
                g.uniform_4_f32(
                    loc("tint").as_ref(),
                    color[0] * r,
                    color[1] * b,
                    color[2] * c,
                    alpha * scalar(param("alpha"), 1.),
                );
            }
            g.draw_arrays(TRIANGLES, part.first, part.count);
        }
        g.bind_vertex_array(prior);
        g.disable(CULL_FACE);
        g.depth_mask(true);
        g.depth_func(LESS);
        g.disable(DEPTH_TEST);
    }
}
#[test]
fn polygon() -> Result<()> {
    let v = geometry(
        "plane.obj",
        b"v 0 0 0\nv 1 0 0\nv 1 1 0\nv 0 1 0\nf 1 2 3 4\n",
    )?;
    assert_eq!(v.len(), 54);
    assert!(v.iter().all(|n| n.is_finite()));
    Ok(())
}
