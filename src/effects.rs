use crate::{scripts::resolved, Result};
use glow::*;
use serde_json::Value;
use std::collections::BTreeMap;
pub const QUAD: &str = r#"#version 330 core
out vec2 uv;
void main(){uv=vec2(gl_VertexID&1,gl_VertexID>>1);gl_Position=vec4(uv*2.-1.,0.,1.);}"#;
pub unsafe fn program(g: &Context, vs: &str, fs: &str) -> Result<Program> {
    let p = g.create_program()?;
    for (ty, source) in [(VERTEX_SHADER, vs), (FRAGMENT_SHADER, fs)] {
        let sh = g.create_shader(ty)?;
        g.shader_source(sh, source);
        g.compile_shader(sh);
        if !g.get_shader_compile_status(sh) {
            let err = g.get_shader_info_log(sh);
            g.delete_shader(sh);
            g.delete_program(p);
            return Err(err.into());
        }
        g.attach_shader(p, sh);
        g.delete_shader(sh);
    }
    g.link_program(p);
    if !g.get_program_link_status(p) {
        let e = g.get_program_info_log(p);
        g.delete_program(p);
        return Err(e.into());
    }
    Ok(p)
}
const COMMON: &str = r#"
#define M_PI 3.14159265359
#define M_PI_2 1.57079632679
#define CAST2 vec2
#define CAST3 vec3
#define CAST4 vec4
#define CAST2X2 mat2
#define CAST3X3 mat3
#define CAST4X4 mat4
#define texSample2D texture
#define texSample2DGrad textureGrad
#define texSample2DBias texture
#define texSampleCube texture
#define texSampleCubeLod textureLod
#define texture2DLod textureLod
#define fmod mod
#define float2 vec2
#define float3 vec3
#define float4 vec4
#define float3x3 mat3
#define float4x4 mat4
#define texSample2DLod textureLod
#define texture2D texture
#define saturate(x) clamp(x,0.,1.)
#ifdef WP_MESH
// Blinn-Phong approximation for the material helpers in common_fragment.h.
float ComputeMaterialSpecularPower(float roughness,float metal){
 float r=clamp(roughness,.08,1.);return min(512.,2./(r*r)-1.);
}
float ComputeMaterialSpecularStrength(float roughness,float metal){
 return mix(.04,1.,clamp(metal,0.,1.))*(1.-clamp(roughness,0.,1.)*.85);
}
vec3 ComputeLightSpecular(vec3 n,vec3 toLight,vec3 color,float radius,vec3 viewDir,
 float power,float strength,float intensity,float metal,inout vec3 highlights){
 float d=length(toLight);
 if(radius<=d || d<.00001)return vec3(0.);
 vec3 l=toLight/d;
 float nl=max(dot(n,l),0.);
 vec3 energy=color*pow(1.-d/radius,2.)*max(intensity,0.);
 vec3 h=l+viewDir;
 float nh=max(dot(n,h)/max(.00001,length(h)),0.);
 highlights+=energy*nl*strength*pow(nh,max(1.,power));
 return energy*nl*(1.-clamp(metal,0.,1.));
}
vec4 mul(mat4 a,vec4 b){return a*b;}
vec4 mul(vec4 a,mat4 b){return b*a;}
vec3 mul(mat3 a,vec3 b){return a*b;}
vec3 mul(vec3 a,mat3 b){return b*a;}
mat4 mul(mat4 a,mat4 b){return a*b;}
mat3 mul(mat3 a,mat3 b){return a*b;}
vec2 mul(mat2 a,vec2 b){return a*b;}
vec2 mul(vec2 a,mat2 b){return b*a;}
#else
#define mul(x,y) ((x)*(y))
#endif
#define frac fract
#define lerp mix
#define ddx dFdx
#define ddy dFdy
#define atan2 atan
#define rsqrt inversesqrt
float greyscale(vec3 c){return dot(c,vec3(.299,.587,.114));}
vec3 DecompressNormal(vec4 n){return normalize(n.xyz*2.-1.);}
vec2 rotateVec2(vec2 v,float a){return mat2(cos(a),sin(a),-sin(a),cos(a))*v;}
vec3 ApplyBlending(int mode,vec3 a,vec3 b,float f){
 if(mode==2)b=a+b;else if(mode==3)b=a*b;else if(mode==4)b=1.-(1.-a)*(1.-b);
 return mix(a,b,f);
}
vec2 ApplyCompositeOffset(vec2 uv,vec2 size){return uv;}
vec4 ApplyComposite(vec4 a,vec4 b){return vec4(mix(a.rgb,b.rgb,b.a),max(a.a,b.a));}
"#;
pub fn nums(v: &Value) -> Vec<f32> {
    match v {
        Value::Number(n) => vec![n.as_f64().unwrap_or(0.) as f32],
        Value::Bool(b) => vec![*b as u8 as f32],
        Value::Array(a) => a
            .iter()
            .filter_map(Value::as_f64)
            .map(|n| n as f32)
            .collect(),
        Value::Object(_) => ["x", "y", "z", "w"]
            .iter()
            .filter_map(|k| v[*k].as_f64())
            .map(|n| n as f32)
            .collect(),
        Value::String(s) => s
            .split_whitespace()
            .filter_map(|s| s.parse().ok())
            .collect(),
        _ => vec![],
    }
}
fn translate(src: &str, vert: bool, defs: &str) -> String {
    let header = if vert && defs.contains("#define WP_MESH ") {
        r#"
#define varying out
layout(location=0) in vec3 a_Position;
layout(location=1) in vec3 a_Normal;
layout(location=3) in vec2 a_TexCoord;
layout(location=4) in vec4 a_BlendIndices;
layout(location=5) in vec4 a_BlendWeights;
layout(location=6) in vec4 a_Tangent4;
layout(location=7) in vec2 a_TexCoord1;
mat3 BuildTangentSpace(mat3 model,vec3 normal,vec4 tangent){
 vec3 n=normalize(model*normal),t=normalize(model*tangent.xyz);
 return transpose(mat3(t,cross(n,t)*tangent.w,n));
}
"#
    } else if vert {
        r#"
#define varying out
#define a_Position vec3(vec2(gl_VertexID&1,gl_VertexID>>1)*2.-1.,0.)
#define a_TexCoord vec2(gl_VertexID&1,gl_VertexID>>1)
"#
    } else {
        r#"
#define varying in
out vec4 outPixel;
#define gl_FragColor outPixel
"#
    };
    let mut s = format!("#version 330 core\n{defs}\n{COMMON}\n{header}\n");
    if src.contains("BlendLinearDodge") && !src.contains("vec3 BlendOpacity(") {
        s.push_str("#define BlendLinearDodge(a,b) min((a)+(b),vec3(1.0))\n#define BlendOpacity(a,b,op,w) mix((a),op(a,b),(w))\n");
    }
    let sample3 = regex::Regex::new(r"\b(vec3\s+\w+\s*=\s*texSample2D\([^();]+\))\s*;").unwrap();
    let cast2 = regex::Regex::new(r"\b(\w+)\s*([-+])\s*CAST2\(").unwrap();
    let vector_bound =
        regex::Regex::new(r"\b(max|min)\s*\(\s*0\s*,\s*(\w+\.[rgbaxyzw]{2,4})\s*\)").unwrap();
    let float_condition = regex::Regex::new(r"\bif\s*\(\s*(\w+)\s*\)").unwrap();
    for line in src.lines() {
        let l = line.trim_start();
        if l.starts_with("#version") || l.starts_with("#include") {
            continue;
        }
        let line = sample3.replace_all(line, "$1.rgb;");
        let line = cast2.replace_all(&line, |c: &regex::Captures| {
            if src.contains(&format!("vec3 {};", &c[1])) {
                format!("{}.xy {} CAST2(", &c[1], &c[2])
            } else {
                c[0].to_owned()
            }
        });
        let line = vector_bound.replace_all(&line, |c: &regex::Captures| {
            format!("{}({}, 0.0)", &c[1], &c[2])
        });
        let line = float_condition.replace_all(&line, |c: &regex::Captures| {
            if src.contains(&format!("uniform float {};", &c[1])) {
                format!("if ({} != 0.0)", &c[1])
            } else {
                c[0].to_owned()
            }
        });
        s.push_str(&line);
        s.push('\n')
    }
    regex::Regex::new(
        r"attribute\s+\w+\s+a_(Position|TexCoord|Normal|BlendIndices|BlendWeights|Tangent4|TexCoord1)\s*;",
    )
    .unwrap()
    .replace_all(&s, "")
    .into_owned()
}
#[derive(Clone, Copy)]
pub struct Tex {
    pub id: Texture,
    pub w: i32,
    pub h: i32,
}
pub struct Pass {
    pub screen_space: bool,
    locations: BTreeMap<String, UniformLocation>,
    pub p: Program,
    pub inputs: BTreeMap<usize, String>,
    pub target: String,
    constants: Vec<(String, String, String, Vec<f32>)>,
}
impl Pass {
    pub unsafe fn build(
        g: &Context,
        vs: &str,
        fs: &str,
        material: &Value,
        settings: &Value,
        desc: &Value,
        props: &Value,
    ) -> Result<Self> {
        let mut inputs = BTreeMap::new();
        let mut macros = BTreeMap::new();
        if desc["wp_mesh"] == true {
            macros.insert("WP_MESH".to_string(), 1);
        }
        let mut params = BTreeMap::new();
        for v in [material, settings] {
            for (i, key) in v["textures"].as_array().into_iter().flatten().enumerate() {
                if let Some(s) = resolved(key, props).as_str() {
                    inputs.insert(i, s.to_owned());
                }
            }
        }
        for bind in desc["bind"].as_array().into_iter().flatten() {
            if let Some(key) = bind["name"].as_str() {
                inputs.insert(bind["index"].as_u64().unwrap_or(0) as usize, key.to_owned());
            }
        }
        for l in vs.lines().chain(fs.lines()) {
            let Some((decl, comment)) = l.split_once("//") else {
                continue;
            };
            let Some(start) = comment.find('{') else {
                continue;
            };
            let Ok(meta) = serde_json::from_str::<Value>(comment[start..].trim()) else {
                continue;
            };
            if comment.contains("[COMBO]") {
                if let Some(name) = meta["name"].as_str() {
                    macros.entry(name.to_string()).or_insert_with(|| {
                        nums(&meta["default"]).first().copied().unwrap_or(0.) as i64
                    });
                }
            }
            let mut fields = decl.split_whitespace();
            let uniform = fields.next() == Some("uniform");
            let _ty = fields.next().unwrap_or("");
            let key = fields.next().unwrap_or("").trim_end_matches(';');
            let index = key
                .strip_prefix("g_Texture")
                .and_then(|k| k.parse::<usize>().ok());
            if let Some(combo) = meta["combo"].as_str() {
                let n = if let Some(i) = index {
                    (inputs.get(&i).is_some_and(|s| !s.is_empty())
                        || meta["default"].as_str().is_some_and(|s| !s.is_empty()))
                        as i64
                } else {
                    meta["default"].as_i64().unwrap_or(0)
                };
                if n != 0 || index.is_none() {
                    macros.insert(combo.to_owned(), n);
                }
            }
            if !uniform {
                continue;
            }
            if let Some(i) = index {
                if let Some(t) = meta["default"].as_str() {
                    inputs.entry(i).or_insert(t.to_owned());
                }
                continue;
            }
            let mat = meta["material"].as_str().unwrap_or(key);
            let val = settings["constantshadervalues"]
                .get(mat)
                .or_else(|| material["constantshadervalues"].get(mat))
                .unwrap_or(&meta["default"]);
            params.insert(key.to_owned(), (mat.to_owned(), nums(resolved(val, props))));
        }
        for v in [material, settings] {
            for (k, v) in v["combos"].as_object().into_iter().flatten() {
                macros.insert(
                    k.clone(),
                    nums(resolved(v, props)).first().copied().unwrap_or(0.) as i64,
                );
            }
        }
        let defs: String = macros
            .iter()
            .filter(|(k, _)| k.chars().all(|c| c.is_ascii_alphanumeric() || c == '_'))
            .map(|(k, n)| format!("#define {k} {n}\n"))
            .collect();
        let p = program(g, &translate(vs, true, &defs), &translate(fs, false, &defs))?;
        // Certain declarations differ across inactive conditional branches.
        // Query the actual linked uniform instead of guessing its declared type.
        let mut constants = vec![];
        let mut locations = BTreeMap::new();
        for i in 0..g.get_active_uniforms(p) {
            if let Some(info) = g.get_active_uniform(p, i) {
                if let Some(loc) = g.get_uniform_location(p, &info.name) {
                    locations.insert(info.name.clone(), loc);
                }
                let ty = match info.utype {
                    FLOAT => "float",
                    FLOAT_VEC2 => "vec2",
                    FLOAT_VEC3 => "vec3",
                    FLOAT_VEC4 => "vec4",
                    INT | BOOL => "int",
                    _ => continue,
                };
                if let Some((mat, v)) = params.remove(&info.name) {
                    constants.push((info.name, mat, ty.to_owned(), v));
                }
            }
        }
        Ok(Self {
            screen_space: fs.contains("v_Position") && vs.contains("gl_Position"),
            locations,
            p,
            inputs,
            target: desc["target"].as_str().unwrap_or("").into(),
            constants,
        })
    }
    pub unsafe fn setup(
        &self,
        g: &Context,
        t: f32,
        m: [f32; 2],
        tex: &[Tex; 8],
        audio: Option<&crate::spectrum::Bands>,
        dynamic: &Value,
    ) {
        g.use_program(Some(self.p));
        let loc = |k: &str| self.locations.get(k).cloned();
        for (i, a) in tex.iter().enumerate() {
            let key = format!("g_Texture{i}");
            if let Some(l) = loc(&key) {
                g.active_texture(TEXTURE0 + i as u32);
                g.bind_texture(TEXTURE_2D, Some(a.id));
                g.uniform_1_i32(Some(&l), i as i32);
            }
            g.uniform_4_f32(
                loc(&format!("{key}Resolution")).as_ref(),
                a.w as _,
                a.h as _,
                a.w as _,
                a.h as _,
            );
        }
        for k in [
            "g_ModelViewProjectionMatrix",
            "g_EffectTextureProjectionMatrix",
            "g_EffectTextureProjectionMatrixInverse",
            "g_EffectModelViewProjectionMatrixInverse",
        ] {
            g.uniform_matrix_4_f32_slice(
                loc(k).as_ref(),
                false,
                &[
                    1., 0., 0., 0., 0., 1., 0., 0., 0., 0., 1., 0., 0., 0., 0., 1.,
                ],
            );
        }
        if let Some(b) = audio {
            for n in [16, 32, 64] {
                for (c, name) in ["Left", "Right", "Average"].iter().enumerate() {
                    let key = format!("g_AudioSpectrum{n}{name}[0]");
                    if let Some(l) = loc(&key) {
                        g.uniform_1_f32_slice(Some(&l), &b.values(c, n));
                    }
                }
            }
        }
        g.uniform_1_f32(loc("g_Time").as_ref(), t);
        let (w, h) = (tex[0].w as f32, tex[0].h as f32);
        g.uniform_2_f32(loc("g_TexelSize").as_ref(), 1. / w, 1. / h);
        g.uniform_2_f32(loc("g_TexelSizeHalf").as_ref(), 0.5 / w, 0.5 / h);
        g.uniform_3_f32(loc("g_Screen").as_ref(), w, h, w / h);
        for k in ["g_PointerPosition", "g_ParallaxPosition"] {
            g.uniform_2_f32(loc(k).as_ref(), m[0] + 0.5, m[1] + 0.5);
        }
        for (k, mat, ty, fallback) in &self.constants {
            let changed = dynamic.get(mat).map(nums);
            let v = changed.as_ref().unwrap_or(fallback);
            let Some(l) = loc(k) else { continue };
            let l = Some(&l);
            let Some(&x) = v.first() else { continue };
            let y = *v.get(1).unwrap_or(&x);
            let z = *v.get(2).unwrap_or(&x);
            let w = *v.get(3).unwrap_or(&x);
            match ty.as_str() {
                "float" => g.uniform_1_f32(l, x),
                "int" | "bool" => g.uniform_1_i32(l, x as _),
                "vec2" => g.uniform_2_f32(l, x, y),
                "vec3" => g.uniform_3_f32(l, x, y, z),
                "vec4" => g.uniform_4_f32(l, x, y, z, w),
                _ => (),
            }
        }
    }
}
