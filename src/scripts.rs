use crate::Result;
use boa_engine::{module::IdleModuleLoader, Context, JsValue, Source};
use serde_json::{json, Value};
use std::rc::Rc;
pub struct Scripts {
    ctx: Context,
    tick: boa_engine::object::JsObject,
    last: f32,
}
const API: &str = r#"
class Vec2 {
 constructor(x=0,y=x){this.x=+(x.x??x);this.y=+(x.y??y)}
 add(v){return new this.constructor(this.x+(v.x??v),this.y+(v.y??v),this.z+(v.z??v),this.w+(v.w??v))}
 subtract(v){return new this.constructor(this.x-(v.x??v),this.y-(v.y??v),this.z-(v.z??v),this.w-(v.w??v))}
 multiply(v){return new this.constructor(this.x*(v.x??v),this.y*(v.y??v),this.z*(v.z??v),this.w*(v.w??v))}
 divide(v){return new this.constructor(this.x/(v.x??v),this.y/(v.y??v),this.z/(v.z??v),this.w/(v.w??v))}
 length(){return Math.hypot(this.x,this.y,this.z||0,this.w||0)}
 normalize(){return this.divide(this.length()||1)}
 copy(){return this.multiply(1)}
}
Object.assign(Vec2.prototype,{
 dot(v){return this.x*v.x+this.y*v.y+(this.z||0)*(v.z||0)+(this.w||0)*(v.w||0)},
 distance(v){return this.subtract(v).length()},
 lerp(v,t){return this.add(v.subtract(this).multiply(t))},
 equals(v){return this.x===v.x&&this.y===v.y&&this.z===v.z&&this.w===v.w}
});
class Vec3 extends Vec2 {constructor(x=0,y=x,z=x){super(x,y);this.z=+(x.z??(typeof z==="object"?0:z))}}
class Vec4 extends Vec3 {constructor(x=0,y=x,z=x,w=x){super(x,y,z);this.w=+(x.w??(typeof w==="object"?0:w))}}
Vec3.prototype.cross=function(v){return new Vec3(this.y*v.z-this.z*v.y,this.z*v.x-this.x*v.z,this.x*v.y-this.y*v.x)};
const WEMath={clamp:(v,a,b)=>Math.max(a,Math.min(v,b)),lerp:(a,b,t)=>a+(b-a)*t,deg2rad:Math.PI/180,rad2deg:180/Math.PI};
const shared={},console={log(){},warn(){},error(){}},input={cursorWorldPosition:new Vec3(),cursorScreenPosition:new Vec2()};
const engine={runtime:0,frametime:0,timeOfDay:0,userProperties:{},screenResolution:new Vec2(),canvasSize:new Vec2()};
const layers=[],tasks=[],buffers={},order=[],camera={};
for(const n of [16,32,64])engine["AUDIO_RESOLUTION_"+n]=n;
engine.registerAudioBuffers=n=>{
 if(![16,32,64].includes(n))throw Error("audio resolution");
 return buffers[n]??={left:Array(n).fill(0),right:Array(n).fill(0),average:Array(n).fill(0)};
};
const cursorTasks=[],resizeTasks=[];
function dispatchPointer(x,y,down,errors){
 for(const obj of cursorTasks){
  const pos=obj.layer.origin,size=obj.layer.size||engine.canvasSize,sc=obj.layer.scale;
  const inside=obj.layer.visible&&x>=0&&y>=0&&x<=engine.canvasSize.x&&y<=engine.canvasSize.y&&Math.abs(x-pos.x)<=Math.abs(size.x*sc.x)/2&&Math.abs(y-pos.y)<=Math.abs(size.y*sc.y)/2;
  const e={worldPosition:input.cursorWorldPosition,screenPosition:input.cursorScreenPosition,localPosition:input.cursorWorldPosition.subtract(pos),button:0};
  try{
   if(inside&&!obj.inside)obj.enter?.(e);
   if(!inside&&obj.inside)obj.leave?.(e);
   if(inside&&(obj.x!==x||obj.y!==y))obj.move?.(e);
   if(inside&&down&&!obj.down){obj.pressed=true;obj.press?.(e)}
   if(!down&&obj.down&&obj.pressed){obj.release?.(e);if(inside)obj.click?.(e);obj.pressed=false}
  }catch(err){if(!obj.error)errors.push(String(err));obj.error=true}
  obj.down=down;obj.inside=inside;obj.x=x;obj.y=y;
 }
}
const thisScene={};
function createScriptProperties(){
 const o={finish(){return this.values},values:{}};
 for(const n of ["Checkbox","Slider","Text","Color","Combo","File","Directory","Button","Vector"])o["add"+n]=function(p){this.values[p.name]=p.value;return this};
 return o;
}
function vector(v){
 if(typeof v!=="string")return v;
 const a=v.trim().split(/\s+/).map(Number);
 if(a.some(isNaN))return v;
 return a.length===2?new Vec2(...a):a.length===3?new Vec3(...a):a.length===4?new Vec4(...a):v;
}
function setup(props,objs,w,h){
 engine.canvasSize=new Vec2(w,h);
 for(let [k,v] of Object.entries(props))engine.userProperties[k]=vector(v);
 engine.screenResolution=engine.canvasSize.copy();
 for(let item of objs){
 for(const k of ["origin","angles","scale","color","size"])item[k]=vector(item[k]);
 setupBindings(item);layers.push(item);if(!item.assetTemplate)order.push(item);
 }
}
function tick(t,dt,x,y,w,h,spectrum,down){
 if(spectrum)for(const [n,b] of Object.entries(buffers)){
  for(let i=0;i<n;i++){
   let l=0,r=0;for(let j=i*64/n;j<(i+1)*64/n;j++){l=Math.max(l,spectrum[0][j]);r=Math.max(r,spectrum[1][j]);}
   b.left[i]=l;b.right[i]=r;b.average[i]=(l+r)*.5;
  }
 }
 engine.runtime=t;engine.frametime=dt;engine.screenResolution=new Vec2(w,h);
 const d=new Date();engine.timeOfDay=(d.getHours()*3600+d.getMinutes()*60+d.getSeconds())/86400;
 input.cursorWorldPosition=new Vec3(engine.canvasSize.x*x,engine.canvasSize.y*y,0);
 input.cursorScreenPosition=new Vec2(w*x,h*y);
 let errors=[];
 for(const fn of resizeTasks)if(fn.w!==w||fn.h!==h){
  fn.w=w;fn.h=h;try{fn(engine.screenResolution.copy())}catch(e){errors.push(String(e))}
 }
 advanceAll(t,dt,errors);dispatchPointer(input.cursorWorldPosition.x,input.cursorWorldPosition.y,down,errors);
 for(let task of tasks){if(!task.failed)try{task.run()}catch(e){task.failed=true;errors.push(task.label+" "+String(e))}}
 return {layers:order,camera,errors};
}
"#;
pub fn resolved<'a>(v: &'a Value, props: &'a Value) -> &'a Value {
    if let Some(p) = v["user"].as_str().and_then(|k| props.get(k)) {
        p
    } else {
        v.get("value").unwrap_or(v)
    }
}
impl Scripts {
    pub fn new(
        objects: &[Value],
        props: &Value,
        canvas: [f32; 2],
        log: &mut Vec<String>,
    ) -> Result<Option<Self>> {
        let mut bindings = vec![];
        for (i, o) in objects.iter().enumerate() {
            let root = format!("layers[{i}]");
            for (key, v) in o.as_object().into_iter().flatten() {
                if v["script"].is_string() {
                    bindings.push((i, root.clone(), key.as_str(), v))
                }
            }
            for (n, mat) in o["materials"].as_array().into_iter().flatten().enumerate() {
                for (key, v) in mat.as_object().into_iter().flatten() {
                    if v["script"].is_string() {
                        bindings.push((i, format!("{root}.materials[{n}]"), key.as_str(), v))
                    }
                }
            }
            for (j, fx) in o["effects"].as_array().into_iter().flatten().enumerate() {
                let path = format!("{root}.effects[{j}]");
                if fx["visible"]["script"].is_string() {
                    bindings.push((i, path.clone(), "visible", &fx["visible"]))
                }
                for (n, pass) in fx["passes"].as_array().into_iter().flatten().enumerate() {
                    for (key, v) in pass["constantshadervalues"]
                        .as_object()
                        .into_iter()
                        .flatten()
                    {
                        if v["script"].is_string() {
                            bindings.push((i, format!("{path}.passes[{n}]"), key.as_str(), v))
                        }
                    }
                }
            }
        }
        if bindings.is_empty() {
            return Ok(None);
        }
        let mut ctx = Context::builder()
            .module_loader(Rc::new(IdleModuleLoader))
            .build()?;
        ctx.runtime_limits_mut().set_loop_iteration_limit(20000);
        ctx.runtime_limits_mut().set_recursion_limit(64);
        ctx.eval(Source::from_bytes(API))?;
        ctx.eval(Source::from_bytes(include_str!("bindings.js")))?;
        let mut base = vec![];
        for (index, o) in objects.iter().enumerate() {
            let mut layer = json!({"source":index,"visible":true,"alpha":1,"scale":"1 1 1","angles":"0 0 0","color":"1 1 1","origin":format!("{} {} 0",canvas[0]/2.,canvas[1]/2.)});
            for key in [
                "id",
                "name",
                "origin",
                "scale",
                "angles",
                "color",
                "size",
                "alpha",
                "visible",
                "text",
                "pointsize",
                "horizontalalign",
                "verticalalign",
                "volume",
                "brightness",
                "radius",
                "clips",
                "model",
                "skin",
                "particle",
                "image",
                "instanceoverride",
                "bones",
                "materials",
                "cameraConfig",
                "assetTemplate",
                "sound",
                "animationlayers",
            ] {
                if let Some(v) = o.get(key) {
                    layer[key] = resolved(v, props).clone()
                }
            }
            if let Some(anims) = layer["animationlayers"].as_array_mut() {
                for a in anims {
                    if let Some(d) = a.as_object_mut() {
                        for v in d.values_mut() {
                            *v = resolved(v, props).clone()
                        }
                    }
                }
            }
            for mat in layer["materials"].as_array_mut().into_iter().flatten() {
                for (_, v) in mat.as_object_mut().into_iter().flatten() {
                    *v = resolved(v, props).clone()
                }
            }
            let mut effects = vec![];
            for fx in o["effects"].as_array().into_iter().flatten() {
                let mut mats = vec![];
                for pass in fx["passes"].as_array().into_iter().flatten() {
                    let mut mat = json!({});
                    for (k, v) in pass["constantshadervalues"]
                        .as_object()
                        .into_iter()
                        .flatten()
                    {
                        mat[k] = resolved(v, props).clone()
                    }
                    mats.push(mat)
                }
                let enabled = fx
                    .get("visible")
                    .map(|v| resolved(v, props).clone())
                    .unwrap_or(json!(true));
                effects.push(json!({"name":fx["name"],"visible":enabled,"passes":mats}));
            }
            if !effects.is_empty() {
                layer["effects"] = Value::Array(effects)
            }
            base.push(layer);
        }
        let setup = ctx
            .eval(Source::from_bytes("setup"))?
            .as_object()
            .ok_or("setup")?;
        setup.call(
            &JsValue::undefined(),
            &[
                JsValue::from_json(props, &mut ctx)?,
                JsValue::from_json(&json!(base), &mut ctx)?,
                canvas[0].into(),
                canvas[1].into(),
            ],
            &mut ctx,
        )?;
        let export = regex::Regex::new(r"\bexport\s+(function|var|let|const)\b")?;
        let imports =
            regex::Regex::new(r#"(?m)^\s*import\s+\*\s+as\s+WEMath\s+from\s+['"]WEMath['"]\s*;?"#)?;
        for (i, path, key, v) in bindings {
            let Some(src) = v["script"].as_str() else {
                continue;
            };
            if src.len() > 131072 {
                log.push("SceneScript: файл слишком большой".into());
                continue;
            }
            let mut params = json!({});
            for (k, v) in v["scriptproperties"].as_object().into_iter().flatten() {
                params[k] = resolved(v, props).clone()
            }
            let src = imports.replace_all(src, "");
            let src = export.replace_all(&src, "$1");
            let wrapper = format!(
                r#"(function(thisLayer,thisObject,__wpKey,__wpParams){{
 {src}
 if(typeof scriptProperties!=="undefined")Object.assign(scriptProperties,__wpParams);
 const __wpApply=v=>{{if(v!==undefined)thisObject[__wpKey]=v}};
 if(typeof init==="function")__wpApply(init(thisObject[__wpKey]));
 if(typeof applyUserProperties==="function")applyUserProperties(engine.userProperties);
 if(typeof resizeScreen==="function")resizeTasks.push(resizeScreen);
 if(typeof animationEvent==="function"){{
  if(!eventTasks.has(thisLayer))eventTasks.set(thisLayer,[]);
  eventTasks.get(thisLayer).push(e=>__wpApply(animationEvent(e,thisObject[__wpKey])));
 }}
 if(typeof cursorClick==="function"||typeof cursorEnter==="function"||typeof cursorLeave==="function"||typeof cursorMove==="function"||typeof cursorDown==="function"||typeof cursorUp==="function")
 cursorTasks.push({{layer:thisLayer,click:typeof cursorClick==="function"?cursorClick:null,enter:typeof cursorEnter==="function"?cursorEnter:null,leave:typeof cursorLeave==="function"?cursorLeave:null,move:typeof cursorMove==="function"?cursorMove:null,press:typeof cursorDown==="function"?cursorDown:null,release:typeof cursorUp==="function"?cursorUp:null}});
 tasks.push({{label:"{i}."+__wpKey,run(){{if(typeof update==="function")__wpApply(update(thisObject[__wpKey]))}}}});
 }})(layers[{i}],{path},{},JSON.parse({}));"#,
                json!(key),
                json!(params.to_string())
            );
            match ctx.eval(Source::from_bytes(&wrapper)) {
                Ok(_) => log.push(format!("SceneScript {i}.{key}: OK")),
                Err(e) => log.push(format!("SceneScript {i}.{key}: {e}")),
            }
        }
        let tick = ctx
            .eval(Source::from_bytes("tick"))?
            .as_object()
            .ok_or("tick")?;
        Ok(Some(Self {
            ctx,
            tick,
            last: 0.,
        }))
    }
    pub fn frame(
        &mut self,
        t: f32,
        m: [f32; 2],
        w: i32,
        h: i32,
        audio: Option<&crate::spectrum::Bands>,
        down: bool,
    ) -> Result<Value> {
        let dt = (t - self.last).max(0.);
        self.last = t;
        let data = if let Some(b) = audio {
            JsValue::from_json(
                &json!([b.channels[0].as_slice(), b.channels[1].as_slice()]),
                &mut self.ctx,
            )?
        } else {
            JsValue::undefined()
        };
        let r = self.tick.call(
            &JsValue::undefined(),
            &[
                t.into(),
                dt.into(),
                (m[0] + 0.5).into(),
                (0.5 - m[1]).into(),
                w.into(),
                h.into(),
                data,
                down.into(),
            ],
            &mut self.ctx,
        )?;
        Ok(r.to_json(&mut self.ctx)?.unwrap_or(Value::Null))
    }
}
#[test]
fn bindings() -> Result<()> {
    let o = json!({"alpha":{"value":1,"script":"export var scriptProperties=createScriptProperties().addSlider({name:'rate',value:1}).finish(); let k=0; export function init(){k=2} export function applyUserProperties(p){k+=p.a} export function update(value){return k+engine.runtime*scriptProperties.rate}","scriptproperties":{"rate":{"user":"b"}}}});
    let mut log = vec![];
    let mut js = Scripts::new(&[o], &json!({"a":3,"b":4}), [10., 10.], &mut log)?.unwrap();
    assert_eq!(
        js.frame(2., [0.; 2], 100, 100, None, false)?["layers"][0]["alpha"].as_f64(),
        Some(13.),
        "{log:?}"
    );
    Ok(())
}

#[test]
fn interactive_audio() -> Result<()> {
    let o = json!({"alpha":{"value":0,"script":"let buf=engine.registerAudioBuffers(engine.AUDIO_RESOLUTION_16); let count=0; export function cursorClick(e){count++} export function update(){return count+buf.average[0]}"}});
    let mut js = Scripts::new(&[o], &json!({}), [100., 100.], &mut vec![])?.unwrap();
    let mut bands = crate::spectrum::Bands::default();
    bands.channels[0][0] = 0.5;
    js.frame(1., [0.; 2], 100, 100, Some(&bands), true)?;
    let v = js.frame(2., [0.; 2], 100, 100, Some(&bands), false)?;
    assert_eq!(v["layers"][0]["alpha"].as_f64(), Some(1.25));
    Ok(())
}

#[test]
fn nested_material_and_clip() -> Result<()> {
    let o = json!({"name":"Rig","clips":[{"id":1,"name":"A","fps":10,"frameCount":6,"mode":"loop"}],
    "effects":[{"name":"Sky","passes":[{"constantshadervalues":{"phase":{"value":0,"script":"export function update(){return thisLayer.getAnimationLayer(0).getFrame()}"}}}]}],
    "alpha":{"value":1,"script":"const a=thisLayer.getAnimationLayer('A');export function init(){a.setFrame(2);a.pause();engine.setTimeout(()=>a.play(),200)} export function update(){return thisLayer.getEffect('Sky').getMaterial().phase+new Vec4(1,2,3,4).multiply(2).w}"}
    });
    let mut log = vec![];
    let mut js = Scripts::new(&[o], &json!({}), [200., 200.], &mut log)?.unwrap();
    for (time, frame) in [(0., 2.), (0.2, 2.), (0.4, 4.), (0.7, 1.)] {
        let v = js.frame(time, [0.; 2], 200, 200, None, false)?;
        assert_eq!(v["errors"], json!([]), "{log:?}");
        let layer = &v["layers"][0];
        let got = layer["effects"][0]["passes"][0]["phase"].as_f64().unwrap();
        assert!((got - frame).abs() < 0.001, "{v} {log:?}");
        assert!(layer["alpha"].as_f64().unwrap() >= 8.);
    }
    Ok(())
}
#[test]
fn timer_failure_isolated() -> Result<()> {
    let o = json!({"alpha":{"value":0,"script":"engine.setInterval(()=>{throw Error('timer')},1);export function update(v){return v+1}"}});
    let mut js = Scripts::new(&[o], &json!({}), [1., 1.], &mut vec![])?.unwrap();
    let mut step = |t| js.frame(t, [0.; 2], 1, 1, None, false);
    assert_eq!(step(1.)?["errors"].as_array().unwrap().len(), 1);
    let v = step(2.)?;
    assert_eq!(v["errors"], json!([]));
    assert_eq!(v["layers"][0]["alpha"].as_f64(), Some(2.));
    Ok(())
}

#[test]
fn animation_events() -> Result<()> {
    let o = json!({"clips":[{"id":1,"name":"Wave","fps":4,"frameCount":4,"mode":"loop","events":[{"name":"crest","frame":1}]}],"alpha":{"value":0,"script":"export function animationEvent(event,value){return event.name==='crest'?value+1:value}"}});
    let mut js = Scripts::new(&[o], &json!({}), [128., 128.], &mut vec![])?.unwrap();
    for (time, count) in [
        (0., 0.),
        (0.3, 1.),
        (0.4, 1.),
        (0.9, 1.),
        (1.3, 2.),
        (4.3, 5.),
    ] {
        let result = js.frame(time, [0.; 2], 1, 1, None, false)?;
        assert_eq!(
            result["layers"][0]["alpha"].as_f64(),
            Some(count),
            "{result}"
        );
    }
    Ok(())
}

#[test]
fn dynamic_scene_and_bones() -> Result<()> {
    let o = json!({"name":"A","id":13,"model":"mesh.mdl","bones":[{"name":"root","parent":-1,"angles":[0,0,0],"origin":[1,2,3]}],
 "alpha":{"value":0,"script":r#"import * as WEMath from 'WEMath';
 export function init(){
 const c=thisScene.createLayer(engine.registerAsset("mesh.mdl"));
 thisScene.sortLayer(c,0);
 const b=thisLayer.getBoneIndex("root");
 thisLayer.setLocalBoneOrigin(b,thisLayer.getLocalBoneOrigin(b).add(3));
 thisLayer.setLocalBoneAngles("root",new Vec3(0,0,.4));
 }
 export function update(){return WEMath.smoothStep(0,1,.5)+thisScene.getLayerIndex(thisScene.getLayerByID("13"))}"#}});
    let mut log = vec![];
    let mut js = Scripts::new(&[o], &json!({}), [100., 100.], &mut log)?.unwrap();
    let v = js.frame(0., [0.; 2], 100, 100, None, false)?;
    assert_eq!(v["errors"], json!([]), "{log:?}");
    let a = &v["layers"][1];
    assert_eq!(a["alpha"], 1.5, "{log:?}");
    assert_eq!(a["boneOverrides"][0]["origin"]["x"].as_f64(), Some(4.));
    assert_eq!(a["boneOverrides"][0]["angles"]["z"], 0.4);
    Ok(())
}
