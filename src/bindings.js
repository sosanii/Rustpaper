// Methods stay outside the snapshot sent to Rust.
function methods(target, api) {
 for (const [k,v] of Object.entries(api)) Object.defineProperty(target,k,{value:v,configurable:true});
}
function findIn(items,k) {
 return typeof k==="number"?items[k]:items.find(x=>x.name===k||x===k);
}
const MediaPlaybackEvent=Object.freeze({PLAYBACK_STOPPED:0,PLAYBACK_PLAYING:1,PLAYBACK_PAUSED:2});
const advances=new Map(),eventTasks=new Map(),definitions=new WeakMap();
function setupBindings(layer) {
 if(layer.cameraConfig){
  for(const k of ["eye","center","up"])camera[k]=vector(layer.cameraConfig[k]);
  delete layer.cameraConfig;
 }
 for(const mat of layer.materials||[])if(mat)for(const k of Object.keys(mat))mat[k]=vector(mat[k]);
 if(layer.particle||layer.sound){
  layer.instance=layer.instanceoverride||{};
  methods(layer,{play(){layer.playing=true},stop(){layer.playing=false},pause(){layer.playing=false},isPlaying:()=>layer.playing!==false});
 }
 const effects=layer.effects||[];
 for(const fx of effects){
  const mats=fx.passes;
  for(const mat of mats)for(const key of Object.keys(mat))mat[key]=vector(mat[key]);
  methods(fx,{getMaterial:(i=0)=>mats[i],getMaterialCount:()=>mats.length});
 }
 const bones=layer.bones||[];
 definitions.set(layer,{bones,clips:layer.clips||[]});
 delete layer.bones;
 const index=k=>typeof k==="number"?k:bones.findIndex(b=>b.name===k);
 const get=(k,key)=>{const i=index(k);if(!bones[i])return;const a=layer.boneOverrides?.[i]?.[key];return a?new Vec3(a):new Vec3(...bones[i][key])};
 const set=(k,key,v)=>{const i=index(k);if(!bones[i])return;layer.boneOverrides??=Array.from(bones,()=>({}));layer.boneOverrides[i][key]=new Vec3(v)};
 methods(layer,{getBoneCount:()=>bones.length,getBoneIndex:index,getBoneParentIndex:k=>bones[index(k)]?.parent??-1,
 getLocalBoneOrigin:k=>get(k,"origin"),setLocalBoneOrigin:(k,v)=>set(k,"origin",v),
 getLocalBoneAngles:k=>get(k,"angles"),setLocalBoneAngles:(k,v)=>set(k,"angles",v)});
 const clips=layer.clips||[];
 delete layer.clips;
 const anims=[];
 function add(animation,config={},once=false) {
  const options=typeof animation==="object"?animation:{animation};
  const k=options.animation??options.id??options.name;
  const clip=clips.find(c=>c.id===k||c.name===k);
  if(!clip||anims.length>=64)return;
  const a={rate:1,blend:1,visible:true,frame:0,...clip,...options,...config,id:clip.id,duration:clip.frameCount/clip.fps};
  delete a.events;
  let playing=true,ended=[],time=a.frame;
  const single=once||a.mode==="single"||a.mode==="once";
  const set=f=>{time=a.frame=WEMath.clamp(f,0,clip.frameCount-1)};
  methods(a,{
   play(){playing=true},pause(){playing=false},stop(){playing=false;set(0)},
   isPlaying:()=>playing,getFrame:()=>a.frame,setFrame:set,
   addEndedCallback(fn){ended.push(fn)},
   advance(dt){
    if(!playing)return;
    const prev=time;
    time+=dt*a.rate*clip.fps;
    if(single){
     a.frame=WEMath.clamp(time,0,clip.frameCount-1);
     if(time>=clip.frameCount||time<0){
      playing=false;
      if(once)layer.destroyAnimationLayer(a);
      for(const cb of ended)cb();
     }
    }else if(a.mode==="mirror"||a.mode==="pingpong"){
     const last=clip.frameCount-1;
     a.frame=last?last-Math.abs(((time%(2*last)+2*last)%(2*last))-last):0;
    }else a.frame=(time%clip.frameCount+clip.frameCount)%clip.frameCount;
    if(a.visible&&time!==prev&&Number.isFinite(time)&&clip.events?.length){
     const dir=Math.sign(time-prev),last=clip.frameCount-1;
     const mirror=a.mode==="mirror"||a.mode==="pingpong";
     const period=single?0:mirror?last*2:clip.frameCount;
     const hits=[];
     for(const e of clip.events){
      const frames=mirror&&!single&&e.frame>0&&e.frame<last?[e.frame,period-e.frame]:[e.frame];
      for(const f of frames){
       let at=period?f+dir*period*(Math.floor(dir*(prev-f)/period)+1):f;
       while(dir*(at-prev)>0&&dir*(time-at)>=0&&hits.length<2048){
        hits.push({at,e});if(!period)break;at+=dir*period;
       }
      }
     }
     hits.sort((x,y)=>dir*(x.at-y.at));
     for(const {e} of hits)for(const cb of eventTasks.get(layer)||[])cb({...e,animation:a});
    }
   }
  });
  anims.push(a);return a;
 }
 const playback={
  play(){layer.playing=true},pause(){layer.playing=false},
  stop(){layer.playing=false;layer.frame=0},isPlaying:()=>layer.playing!==false
 };
 methods(layer,{
  getAnimation:()=>anims[0]??playback,
  getMaterial:(i=0)=>layer.materials?.[i],getMaterialCount:()=>layer.materials?.length||0,
  getEffect:key=>findIn(effects,key),getEffectCount:()=>effects.length,
  getAnimationLayer:key=>findIn(anims,key),getAnimationLayerCount:()=>anims.length,
  createAnimationLayer:(k,c)=>add(k,c),playSingleAnimation:(k,c)=>add(k,c,true),
  destroyAnimationLayer(k){const i=anims.indexOf(findIn(anims,k));if(i<0)return false;anims.splice(i,1);return true}
 });
 if(clips.length){
  for(const option of layer.animationlayers??[clips[0].id])add(option);
  layer.animationlayers=anims;
  advances.set(layer,dt=>{for(const a of anims.slice())a.advance(dt)});
 }
}
Object.assign(WEMath,{
 smoothstep(a,b,x){const t=this.clamp((x-a)/(b-a),0,1);return t*t*(3-2*t)},
 mix:(a,b,t)=>typeof a==="number"?a+(b-a)*t:a.lerp(b,t),
 sign:Math.sign,abs:Math.abs
});
const scheduled=new Map();
let nextTimer=0;
function schedule(fn,ms,repeat){
 if(typeof fn!=="function"||scheduled.size>=2048)throw Error("Invalid timer");
 const delay=Math.max(0,Number(ms)||0)/1000;
 scheduled.set(++nextTimer,{fn,delay,repeat,at:engine.runtime+delay});
 return nextTimer;
}
engine.setTimeout=(fn,ms)=>schedule(fn,ms,false);
engine.setInterval=(fn,ms)=>schedule(fn,ms,true);
engine.clearTimeout=engine.clearInterval=id=>scheduled.delete(id);
function advanceAll(t,dt,errors){
 for(const step of advances.values())try{step(dt)}catch(e){errors.push(String(e))}
 for(const [id,v] of Array.from(scheduled)){
  if(!scheduled.has(id)||v.at>t)continue;
  if(v.repeat)v.at=t+v.delay;else scheduled.delete(id);
  try{v.fn()}catch(e){scheduled.delete(id);errors.push(String(e))}
 }
}


const cloneValue=v=>JSON.parse(JSON.stringify(v));
let nextLayerId=-1;
engine.registerAsset=path=>String(path);
WEMath.smoothStep=WEMath.smoothstep;
function lookup(k){return typeof k==="number"?order[k]:order.find(l=>l===k||l.name===k)}
Object.assign(thisScene,{
 getCameraTransforms:()=>({eye:camera.eye?.copy(),center:camera.center?.copy(),up:camera.up?.copy()}),
 setCameraTransforms(v){for(const k of ["eye","center","up"])if(v[k])camera[k]=new Vec3(v[k])},
 getLayer:k=>lookup(k)??null,getLayerByID:id=>order.find(l=>String(l.id)===String(id))??null,
 getLayerCount:()=>order.length,getLayerByIndex:i=>order[i],enumerateLayers:()=>order.slice(),
 getLayerIndex:k=>order.indexOf(lookup(k)),
 destroyLayer(k){const i=this.getLayerIndex(k);if(i<0)return false;const [l]=order.splice(i,1);advances.delete(l);eventTasks.delete(l);return true},
 sortLayer(k,i){const l=lookup(k);if(!l)return false;order.splice(order.indexOf(l),1);order.splice(Math.max(0,i),0,l);return true},
 duplicateLayer(k){const l=lookup(k);return l?this.createLayer(l):null},
 createLayer(asset,i=order.length){
  if(order.length>=1024)return null;
  const path=typeof asset==="string"?asset:asset?.model||asset?.image||asset?.particle;
  const base=typeof asset==="object"&&asset?.source!==undefined?asset:layers.find(l=>!l.skin&&path&&(l.model===path||l.image===path||l.particle===path));
  if(!base&&typeof path==="string"&&/\.(ogg|wav|mp3)$/i.test(path)){
   const sound={source:-1,id:nextLayerId--,sound:[path],playing:false,volume:1};
   setupBindings(sound);order.splice(i,0,sound);return sound;
  }
  if(!base)return null;
  const l=cloneValue(base);
  if(typeof asset==="object")Object.assign(l,cloneValue(asset));
  else {l.visible=true;l.skin=0;l.origin=new Vec3();l.scale=new Vec3(1);l.angles=new Vec3()}
  Object.assign(l,definitions.get(base));delete l.assetTemplate;
  l.source=base.source;l.id=nextLayerId--;
  for(const k of ["origin","angles","scale","color"])l[k]=new Vec3(vector(l[k]));
  if(l.size)l.size=new Vec2(vector(l.size));
  setupBindings(l);order.splice(Math.max(0,i),0,l);return l;
 }
});
