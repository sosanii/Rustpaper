//! Little endian MDLV geometry, MDLS bind pose and MDLA tracks.
use super::*;
use glam::{EulerRot, Mat4, Quat, Vec3};
struct Reader<'a>(&'a [u8]);
impl<'a> Reader<'a> {
    fn take(&mut self, n: usize) -> Result<&'a [u8]> {
        let (a, b) = self.0.split_at_checked(n).ok_or("MDL: truncated block")?;
        self.0 = b;
        Ok(a)
    }
    fn u(&mut self) -> Result<usize> {
        Ok(u32::from_le_bytes(self.take(4)?.try_into()?) as usize)
    }
    fn f(&mut self) -> Result<f32> {
        let v = f32::from_bits(self.u()? as _);
        if !v.is_finite() {
            return Err("MDL: nonfinite value".into());
        }
        Ok(v)
    }
    fn floats<const N: usize>(&mut self) -> Result<[f32; N]> {
        let mut a = [0.; N];
        for x in &mut a {
            *x = self.f()?
        }
        Ok(a)
    }
    fn mat(&mut self) -> Result<Mat4> {
        Ok(Mat4::from_cols_array(&self.floats()?))
    }
    fn text(&mut self) -> Result<&'a str> {
        let n = self
            .0
            .iter()
            .take(4096)
            .position(|x| *x == 0)
            .ok_or("MDL: string")?;
        Ok(std::str::from_utf8(&self.take(n + 1)?[..n])?)
    }
    fn block(&mut self) -> Result<Reader<'a>> {
        let n = self.u()?;
        Ok(Reader(self.take(n)?))
    }
    fn tag(&mut self, t: &str) -> Result<usize> {
        let s = self.text()?;
        if s.len() != 8 {
            return Err("MDL: tag".into());
        }
        Ok(s.strip_prefix(t).ok_or("MDL: version")?.parse()?)
    }
    fn seek(&mut self, t: &str) -> bool {
        if let Some(i) = self.0.windows(9).position(|x| {
            x.starts_with(t.as_bytes()) && x[8] == 0 && x[4..8].iter().all(u8::is_ascii_digit)
        }) {
            self.0 = &self.0[i..];
            true
        } else {
            false
        }
    }
}
#[derive(Clone, Copy)]
struct Pose(Vec3, Quat, Vec3);
impl Pose {
    fn mix(self, b: Self, w: f32) -> Self {
        Self(
            self.0.lerp(b.0, w),
            self.1.slerp(b.1, w),
            self.2.lerp(b.2, w),
        )
    }
    fn matrix(self) -> Mat4 {
        Mat4::from_scale_rotation_translation(self.2, self.1, self.0)
    }
}
#[derive(Default, Clone, Copy)]
struct Spring {
    tip: Vec3,
    velocity: Vec3,
    last: Option<f32>,
}
impl Spring {
    fn solve(&mut self, t: f32, m: Mat4, axis: Vec3, cfg: &Value) -> Mat4 {
        let base = m.w_axis.truncate();
        let arm = m.transform_vector3(axis);
        let goal = base + arm;
        let dt = t - self.last.unwrap_or(t - 1.);
        self.last = Some(t);
        if !(0.0..=0.25).contains(&dt) || arm.length_squared() < 1e-8 {
            self.tip = goal;
            self.velocity = Vec3::ZERO;
            return m;
        }
        let steps = (dt * 120.).ceil().max(1.) as usize;
        let h = dt / steps as f32;
        let k = scalar(&cfg["stiffness"], 80.).clamp(0., 2500.);
        let drag = scalar(&cfg["damping"], 10.).clamp(0., 100.);
        let force = if nums(&cfg["gravity"]).len() == 1 {
            Vec3::NEG_Y * scalar(&cfg["gravity"], 0.)
        } else {
            Vec3::from_array(vector(&cfg["gravity"], [0.; 3]))
        };
        for _ in 0..steps {
            self.velocity =
                ((goal - self.tip) * k * h + force * h + self.velocity) * (-drag * h).exp();
            let delta = self.tip + self.velocity * h - base;
            let dir = delta.try_normalize().unwrap_or(arm.normalize());
            self.tip = base + dir * arm.length();
            self.velocity -= dir * self.velocity.dot(dir);
        }
        let Some(dir) = (self.tip - base).try_normalize() else {
            return m;
        };
        let q = Quat::from_rotation_arc(arm.normalize(), dir);
        Mat4::from_translation(base) * Mat4::from_quat(q) * Mat4::from_translation(-base) * m
    }
}
// Compact MDLS settings use separate translation and rotation springs.
#[derive(Default, Clone, Copy)]
struct BoneMotion {
    rotation: Spring,
    translation: Spring,
}
impl BoneMotion {
    fn translate(&mut self, t: f32, mut m: Mat4, cfg: &Value) -> Mat4 {
        let state = &mut self.translation;
        let goal = m.w_axis.truncate();
        let dt = t - state.last.replace(t).unwrap_or(t - 1.);
        if !(0.0..=0.25).contains(&dt) {
            state.tip = goal;
            state.velocity = Vec3::ZERO;
            return m;
        }
        let k = scalar(&cfg["ts"], 200.).clamp(0., 2500.);
        let drag = scalar(&cfg["tf"], 10.).clamp(0., 100.);
        let gravity = if cfg["ge"] == true {
            Vec3::from_array(vector(&cfg["gd"], [0., -1., 0.])) * scalar(&cfg["m"], 20.)
        } else {
            Vec3::ZERO
        };
        let steps = (dt * 120.).ceil().max(1.) as usize;
        let h = dt / steps as f32;
        for _ in 0..steps {
            state.velocity =
                (state.velocity + ((goal - state.tip) * k + gravity) * h) * (-drag * h).exp();
            state.tip += state.velocity * h;
            if cfg["lt"] == true {
                let limit = scalar(&cfg["ltmax"], 100.).max(0.);
                let delta = state.tip - goal;
                if delta.length() > limit {
                    let n = delta.normalize_or_zero();
                    state.tip = goal + n * limit;
                    state.velocity -= n * state.velocity.dot(n).max(0.);
                }
            }
        }
        m.w_axis = state.tip.extend(1.);
        m
    }
}
struct Bone {
    name: String,
    simulation: Value,
    parent: usize,
    inv: Mat4,
    rest: Mat4,
}
struct Clip {
    id: usize,
    name: String,
    mode: String,
    fps: f32,
    len: usize,
    tracks: Vec<Vec<Pose>>,
    events: Vec<Value>,
}
#[derive(Default)]
pub(super) struct Rig {
    bones: Vec<Bone>,
    clips: Vec<Clip>,
    states: std::cell::RefCell<HashMap<i64, Vec<BoneMotion>>>,
}
impl Rig {
    fn read(r: &mut Reader) -> Result<Self> {
        if !r.seek("MDLS") {
            return Err("MDL: missing MDLS".into());
        }
        let v = r.tag("MDLS")?;
        r.u()?;
        let n = r.u()? & 65535;
        if !(1..=96).contains(&n) {
            return Err("MDLS: expected 1..96 bones".into());
        }
        let mut bind = vec![];
        let mut bones = vec![];
        for i in 0..n {
            let name = r.text()?.to_owned();
            r.u()?;
            let parent = r.u()?;
            if parent >= i && parent != u32::MAX as usize {
                return Err("MDLS: invalid parent".into());
            }
            if r.u()? != 64 {
                return Err("MDLS: bind matrix".into());
            }
            let rest = r.mat()?;
            let mut simulation: Value = serde_json::from_str(r.text()?).unwrap_or(Value::Null);
            if simulation["r"] == true {
                simulation["stiffness"] = json!(scalar(&simulation["rs"], 200.));
                simulation["damping"] = json!(scalar(&simulation["rf"], 10.));
                if simulation["ge"] == true {
                    simulation["gravity"] =
                        json!((Vec3::from_array(vector(&simulation["gd"], [0., -1., 0.]))
                            * scalar(&simulation["m"], 20.))
                        .to_array());
                }
            }
            let world = bind.get(parent).copied().unwrap_or(Mat4::IDENTITY) * rest;
            let inv = world.inverse();
            if !inv.is_finite() {
                return Err("MDLS: singular bind".into());
            }
            bind.push(world);
            bones.push(Bone {
                name,
                simulation,
                parent,
                inv,
                rest,
            });
        }
        if v > 1 && r.take(3)?[2] != 0 {
            for b in &mut bones {
                b.rest = r.mat()?
            }
        }
        let mut clips = vec![];
        if r.seek("MDLA") {
            let ver = r.tag("MDLA")?;
            r.u()?;
            let count = r.u()?;
            if count > 512 {
                return Err("MDLA: clip limit".into());
            }
            let mut total = 0;
            for _ in 0..count {
                while r.0.first() == Some(&0) {
                    r.take(1)?;
                }
                let id = r.u()?;
                r.u()?;
                let mut name = r.text()?;
                if name.is_empty() {
                    name = r.text()?
                }
                let mode = r.text()?.to_owned();
                let fps = r.f()?;
                let len = r.u()?;
                r.u()?;
                let nt = r.u()?;
                if fps <= 0. || fps > 10000. || len == 0 || nt > n {
                    return Err("MDLA: invalid timing or tracks".into());
                }
                let mut tracks = vec![];
                for _ in 0..nt {
                    r.u()?;
                    let mut data = r.block()?;
                    total += data.0.len() / 36;
                    if total > 1_000_000 || data.0.len() % 36 != 0 {
                        return Err("MDLA: invalid keyframes".into());
                    }
                    let mut track = vec![];
                    while !data.0.is_empty() {
                        let pos = Vec3::from_array(data.floats()?);
                        let [x, y, z] = data.floats()?;
                        track.push(Pose(
                            pos,
                            Quat::from_euler(EulerRot::ZYX, z, y, x),
                            Vec3::from_array(data.floats()?),
                        ));
                    }
                    tracks.push(track)
                }
                let mut events = vec![];
                if ver != 3 && !r.0.is_empty() {
                    let count = r.u()?;
                    if count > 4096 {
                        return Err("MDLA: event limit".into());
                    }
                    for _ in 0..count {
                        r.f()?;
                        if let Ok(e) = serde_json::from_str::<Value>(r.text()?) {
                            if let (Some(name), Some(frame)) =
                                (e["name"].as_str(), e["frame"].as_u64())
                            {
                                events.push(json!({"name":name,"frame":frame}))
                            }
                        }
                    }
                }
                clips.push(Clip {
                    id,
                    name: name.into(),
                    mode,
                    fps,
                    len,
                    tracks,
                    events,
                });
            }
        }
        Ok(Self {
            bones,
            clips,
            states: Default::default(),
        })
    }
    pub fn metadata(&self) -> Value {
        Value::Array(self.clips.iter().map(|c|json!({"id":c.id,"name":c.name,"fps":c.fps,"frameCount":c.len,"mode":c.mode,"events":c.events})).collect())
    }
    pub fn metadata_bones(&self) -> Value {
        Value::Array(self.bones.iter().map(|b|{
            let (_,q,p)=b.rest.to_scale_rotation_translation();
            let (z,y,x)=q.to_euler(EulerRot::ZYX);
            json!({"name":b.name,"parent":b.parent as i32,"origin":p.to_array(),"angles":[x,y,z]})
        }).collect())
    }
    #[cfg(test)]
    pub fn palette(&self, t: f32, layers: &Value) -> Vec<f32> {
        self.sample(t, layers, &Value::Null)
    }
    pub fn sample(&self, t: f32, layers: &Value, values: &Value) -> Vec<f32> {
        let mut states = self.states.borrow_mut();
        let id = values["id"].as_i64().unwrap_or(0);
        if states.len() >= 1024 && !states.contains_key(&id) {
            states.retain(|_, a| {
                a.iter()
                    .any(|s| s.translation.last == Some(t) || s.rotation.last == Some(t))
            })
        }
        let springs = states
            .entry(id)
            .or_insert_with(|| vec![BoneMotion::default(); self.bones.len()]);
        let mut world = Vec::with_capacity(self.bones.len());
        let mut out = Vec::with_capacity(self.bones.len() * 16);
        let mut active = vec![];
        if layers.is_array() {
            for l in arr(layers)
                .iter()
                .take(64)
                .filter(|l| visible(&l["visible"]))
            {
                if let Some(c) = self.clips.iter().find(|c| {
                    l["id"] == c.id
                        || l["animation"] == c.id
                        || l["animation"] == c.name
                        || l["name"] == c.name
                }) {
                    active.push((
                        c,
                        scalar(&l["frame"], t * c.fps * scalar(&l["rate"], 1.)),
                        scalar(&l["blend"], 1.).clamp(0., 1.),
                    ))
                }
            }
        } else if let Some(c) = self.clips.first() {
            active.push((c, t * c.fps, 1.))
        }
        for (i, b) in self.bones.iter().enumerate() {
            let mut local = b.rest;
            for &(c, f, w) in &active {
                let Some(track) = c.tracks.get(i).filter(|a| !a.is_empty()) else {
                    continue;
                };
                let last = (c.len - 1) as f32;
                let looping = !matches!(c.mode.as_str(), "single" | "once" | "mirror" | "pingpong");
                let frame = if looping {
                    f.rem_euclid(c.len as f32)
                } else if last > 0. && matches!(c.mode.as_str(), "mirror" | "pingpong") {
                    last - (f.rem_euclid(last * 2.) - last).abs()
                } else {
                    f.clamp(0., last)
                };
                let a = frame as usize;
                let next = if looping { (a + 1) % c.len } else { a + 1 };
                let sample = |j: usize| track[j.min(track.len() - 1)];
                let p = sample(a).mix(sample(next), frame.fract());
                local = if w >= 1. {
                    p.matrix()
                } else if w > 0. && local.determinant().abs() > 1e-10 {
                    let (s, q, x) = local.to_scale_rotation_translation();
                    Pose(x, q.normalize(), s).mix(p, w).matrix()
                } else {
                    local
                };
            }
            let change = &values["boneOverrides"][i];
            if change.as_object().is_some_and(|o| !o.is_empty()) {
                let (scale, mut q, mut p) = local.to_scale_rotation_translation();
                if !change["angles"].is_null() {
                    let [x, y, z] = vector(&change["angles"], [0.; 3]);
                    q = Quat::from_euler(EulerRot::ZYX, z, y, x)
                }
                if !change["origin"].is_null() {
                    p = Vec3::from_array(vector(&change["origin"], p.to_array()))
                }
                local = Mat4::from_scale_rotation_translation(scale, q, p)
            }
            let mut m = world.get(b.parent).copied().unwrap_or(Mat4::IDENTITY) * local;
            let cfg = &b.simulation;
            if cfg["t"] == true && cfg["se"] != false {
                m = springs[i].translate(t, m, cfg);
            }
            if cfg["se"] != false
                && cfg.as_object().is_some_and(|m| !m.is_empty())
                && visible(&cfg["enabled"])
                && ["stiffness", "damping", "gravity"]
                    .iter()
                    .any(|k| cfg.get(k).is_some())
            {
                let axis = self
                    .bones
                    .iter()
                    .find(|c| c.parent == i)
                    .map(|c| c.rest.w_axis.truncate())
                    .unwrap_or(Vec3::X * scalar(&cfg["length"], 1.));
                let axis = Vec3::from_array(vector(&cfg["a"], axis.to_array())).normalize_or_zero()
                    * axis.length();
                m = springs[i].rotation.solve(t, m, axis, cfg)
            }
            world.push(m);
            out.extend((m * b.inv).to_cols_array())
        }
        out
    }
}
pub(super) struct Part {
    pub material: String,
    pub first: i32,
    pub count: i32,
}
pub(super) const STRIDE: usize = 25;
pub(super) struct Model {
    pub parts: Vec<Part>,
    pub rig: Rig,
    pub vertices: Vec<f32>,
    pub normalize: Mat4,
}
pub(super) fn parse(bytes: &[u8], skin: usize, puppet: bool) -> Result<Model> {
    let mut r = Reader(bytes);
    let ver = r.tag("MDLV")?;
    let flags = r.u()?;
    let skins = r.u()?;
    let meshes = r.u()?;
    if !(1..=64).contains(&skins) || !(1..=1024).contains(&meshes) {
        return Err("MDLV: invalid counts".into());
    }
    let mut parts = vec![];
    let mut vertices = vec![];
    let mut lo = Vec3::splat(f32::INFINITY);
    let mut hi = -lo;
    let mut has_rig = false;
    let puppet = flags & 0x1800000 != 0 || (puppet && bytes.windows(4).any(|s| s == b"MDLS"));
    for _ in 0..meshes {
        let mut material = String::new();
        for i in 0..skins {
            let s = r.text()?;
            if i == skin.min(skins - 1) {
                material = s.into()
            }
        }
        let wide = r.u()? != 0;
        if ver >= 17 {
            r.take(24)?;
        }
        let mut fmt = flags;
        let marker = u32::from_le_bytes(r.0.get(..4).ok_or("MDLV: vertex header")?.try_into()?);
        if marker == 0 && puppet {
            let offset =
                r.0.chunks_exact(4)
                    .take(1024)
                    .position(|w| w == 0x0180000fu32.to_le_bytes())
                    .ok_or("MDLV: missing vertex marker")?;
            r.take(offset * 4)?;
            fmt = r.u()?;
        } else if matches!(marker, 0x01800009 | 0x0180000f)
            || ver >= 16 && (!puppet || matches!(marker, 9 | 11 | 15 | 39))
        {
            fmt = r.u()?;
        }
        let skinned = puppet || fmt & 0x1800000 != 0;
        has_rig |= skinned;
        let bits = fmt & 255;
        let stride = match (skinned, bits) {
            (true, 15) => 80,
            (true, _) => 52,
            (false, 9) => 20,
            (false, 11) => 32,
            (false, 15) => 48,
            (false, 39) => 56,
            _ => return Err(format!("MDLV: flags {fmt:x}").into()),
        };
        let data = r.block()?.0;
        if data.len() % stride != 0 {
            return Err("MDLV: stride".into());
        }
        let mut indices = r.block()?;
        let wide = wide || data.len() / stride > 65535 && indices.0.len() % 12 == 0;
        let bytes_per_index = if wide { 4 } else { 2 };
        let count = indices.0.len() / bytes_per_index;
        if indices.0.len() % (3 * bytes_per_index) != 0
            || vertices.len() / STRIDE + count > 3_000_000
        {
            return Err("MDLV: invalid index block".into());
        }
        parts.push(Part {
            material,
            first: (vertices.len() / STRIDE) as _,
            count: count as _,
        });
        for _ in 0..count {
            let j = if wide {
                indices.u()?
            } else {
                u16::from_le_bytes(indices.take(2)?.try_into()?) as usize
            };
            let mut v = Reader(
                data.get(j * stride..(j + 1) * stride)
                    .ok_or("MDLV: index")?,
            );
            let p = Vec3::from_array(v.floats()?);
            lo = lo.min(p);
            hi = hi.max(p);
            let normal = if stride == 80 || !skinned && bits != 9 {
                v.floats::<3>()?
            } else {
                [0., 0., 1.]
            };
            let tangent = if stride == 80 || !skinned && bits & 4 != 0 {
                v.floats::<4>()?
            } else {
                [1., 0., 0., 1.]
            };
            let mut joints = [0.; 4];
            let mut weights = [0.; 4];
            if skinned {
                for x in &mut joints {
                    *x = v.u()? as f32
                }
                weights = v.floats()?;
            }
            vertices.extend(p.to_array());
            vertices.extend(normal);
            vertices.extend([1.; 3]);
            vertices.extend(v.floats::<2>()?);
            vertices.extend(joints);
            vertices.extend(weights);
            vertices.extend(tangent);
            vertices.extend(if !skinned && bits == 39 {
                v.floats::<2>()?
            } else {
                [0.; 2]
            })
        }
        if ver == 21 && !skinned {
            r.take(2)?;
        } else if ver >= 23 && !skinned {
            r.take(6)?;
        }
    }
    if vertices.is_empty() {
        return Err("MDLV: no geometry".into());
    }
    let rig = if has_rig {
        Rig::read(&mut r)?
    } else {
        Rig::default()
    };
    if has_rig {
        for v in vertices.chunks_exact_mut(STRIDE) {
            for j in 0..4 {
                if v[11 + j] >= rig.bones.len() as f32 {
                    v[11 + j] = 0.;
                    v[15 + j] = 0.;
                }
            }
        }
    }
    let normalize = Mat4::from_scale(Vec3::splat(1.6 / (hi - lo).max_element().max(0.00001)))
        * Mat4::from_translation(-(hi + lo) * 0.5);
    Ok(Model {
        parts,
        rig,
        vertices,
        normalize,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    const CRANE: &[u8] = include_bytes!("../examples/Flight/models/crane.mdl");
    #[test]
    fn extended_puppet() -> Result<()> {
        let mut data = CRANE[..26].to_vec();
        data[4..8].copy_from_slice(b"0017");
        data.extend([0; 24 + 12]);
        data.extend(0x0180000fu32.to_le_bytes());
        let size = u32::from_le_bytes(CRANE[26..30].try_into()?) as usize;
        data.extend(((size / 52 * 80) as u32).to_le_bytes());
        for v in CRANE[30..30 + size].chunks_exact(52) {
            data.extend(&v[..12]);
            data.extend([0; 28]);
            data.extend(&v[12..]);
        }
        data.extend(&CRANE[30 + size..]);
        let m = parse(&data, 0, true)?;
        assert_eq!(m.rig.metadata_bones()[1]["name"], "left");
        assert_eq!(m.vertices.len(), parse(CRANE, 0, false)?.vertices.len());
        data[62] = 0;
        assert!(parse(&data, 0, true).is_err());
        Ok(())
    }
    #[test]
    fn spring_and_local_override() -> Result<()> {
        let mut data = CRANE.to_vec();
        let pos = data.windows(5).position(|w| w == b"left\0").unwrap() + 5 + 12 + 64;
        data.splice(
            pos..pos,
            br#"{"gravity":50,"stiffness":120,"damping":8}"#.iter().copied(),
        );
        let rig = parse(&data, 0, true)?.rig;
        let off = json!([]);
        let rest = rig.palette(0., &off);
        let bent = rig.palette(0.1, &off);
        assert!(bent.iter().all(|v| v.is_finite()));
        assert_ne!(bent, rest);
        assert_eq!(rest, rig.palette(0., &off));
        let changed = rig.sample(0., &off, &json!({"boneOverrides":[{"origin":[3,4,0]}]}));
        assert_eq!(&changed[12..14], &[3., 4.]);
        Ok(())
    }
    #[test]
    fn compact_translation_limit() {
        let mut motion = BoneMotion::default();
        let cfg = json!({"ts":400,"tf":20,"lt":true,"ltmax":2});
        motion.translate(0., Mat4::IDENTITY, &cfg);
        let target = Mat4::from_translation(Vec3::X * 10.);
        let x = motion.translate(0.01, target, &cfg).w_axis.x;
        assert!((8.0..10.0).contains(&x));
        assert_eq!(motion.translate(0., target, &cfg), target);
    }
    #[test]
    fn poses() -> Result<()> {
        let rig = parse(CRANE, 0, false)?.rig;
        let start = rig.palette(0., &Value::Null);
        assert_eq!(start.len(), 48);
        assert_eq!(start, rig.palette(2., &Value::Null));
        let mid = rig.palette(0.25, &Value::Null);
        assert_eq!(&start[..16], &mid[..16]);
        assert!((mid[16] - 0.45f32.cos()).abs() < 0.00001);
        let half = rig.palette(0.5, &json!([{"id":1,"blend":0.5}]));
        assert!((half[16] - mid[16]).abs() < 0.00001);
        assert_eq!(start, rig.palette(0.5, &json!([{"id":1,"visible":false}])));
        Ok(())
    }
    #[test]
    fn malformed_mdl() {
        for n in 0..CRANE.len() {
            let _ = parse(&CRANE[..n], 0, false);
        }
        assert!(parse(&CRANE[..200], 0, false).is_err());
        let mut corrupt = CRANE.to_vec();
        let mut r = Reader(&corrupt);
        r.seek("MDLS");
        let i = corrupt.len() - r.0.len() + 17 + 5 + 4;
        corrupt[i..i + 4].copy_from_slice(&0u32.to_le_bytes());
        assert!(parse(&corrupt, 0, false).is_err());
    }
    #[test]
    fn submeshes() -> Result<()> {
        for version in [4, 13, 14, 16, 17, 21, 23] {
            let mut b = format!("MDLV{version:04}\0").into_bytes();
            let u = |b: &mut Vec<u8>, n: u32| b.extend(n.to_le_bytes());
            u(&mut b, 11);
            u(&mut b, 2);
            u(&mut b, 2);
            for wide in [false, true] {
                b.extend(b"a.json\0b.json\0");
                u(&mut b, wide as _);
                if version >= 17 {
                    b.extend([0; 24])
                }
                if version >= 16 {
                    u(&mut b, 11)
                }
                u(&mut b, 96);
                b.extend([0; 96]);
                u(&mut b, if wide { 12 } else { 6 });
                for i in 0..3 {
                    if wide {
                        u(&mut b, i)
                    } else {
                        b.extend((i as u16).to_le_bytes())
                    }
                }
                if version == 21 {
                    b.extend([0; 2])
                } else if version >= 23 {
                    b.extend([0; 6])
                }
            }
            let m = parse(&b, 1, false)?;
            assert_eq!(m.parts.len(), 2);
            assert_eq!(m.parts[1].first, 3);
            assert_eq!(m.parts[0].material, "b.json");
            assert_eq!(m.vertices.len(), STRIDE * 6)
        }
        Ok(())
    }
}
