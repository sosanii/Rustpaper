#version 330 core
uniform sampler2D bg,depthMap,wind,maskTex,birds,digits,grain;
uniform vec2 resolution,mouse,screenOrigin;
uniform float t,showClock,weather,shafts;
uniform float flatMode,aspect,fitMode,zoom,brightness,contrast,saturation,clockSize,clockX,clockY,opacity,rainLevel,fogLevel,flashes,flock,foliage;
uniform vec3 tint;
out vec4 color;
float noiseAt(vec2 p){return texture(grain,p/256.).r;}
float hash(float n){return fract(sin(n)*43758.5453);}
float rain(vec2 p,float speed){
 p.x-=.025*p.y;
 float id=floor(p.x);
 float seed=hash(id);
 float y=p.y-t*speed*(.65+.65*seed)+seed*104.;
 float a=fract(seed*17.+floor(y)*.618)*.84+.08;
 vec2 d=abs(vec2(fract(p.x)-a,fract(y)-.5));
 return max(0.,1.-d.x/.075)*max(0.,1.-d.y/.12)*seed;
}
float cloud(vec2 p){
 return .55*noiseAt(p)+.28*noiseAt(p*2.15)+.17*noiseAt(p*5.3);
}
void main(){
 vec2 pixel=gl_FragCoord.xy-screenOrigin; vec2 uv=vec2(pixel.x,resolution.y-pixel.y)/resolution;
 vec2 ratio=resolution/vec2(3840,2160);
 vec2 p=(uv-.5)*ratio/max(ratio.x,ratio.y)+.5;
 vec3 mist=vec3(.69,.735,.79);
 float f=(flatMode>.5 && weather<.5)?0.:cloud(p*vec2(6,14)+vec2(-.085*t,.02*t));
 vec3 c;
 if(flatMode<.5){
 vec2 q=(p*vec2(3840,2160)-vec2(1920,900))/vec2(3850.24,2568.08)+.5;
 q=(q-.5)/zoom*vec2(.65,.94)+vec2(.49,.519); float depth=texture(depthMap,q).r;
 q+=mouse*(depth-.45)*.008;
 float sway=texture(wind,q).r;
 q.x+=.0012*sway*(noiseAt(q*35.+vec2(.65*t,.12*t))-.5);
 c=texture(bg,q*vec2(1,2732./2752.)).rgb;
 float sky=1.-texture(maskTex,q).r;
 c=mix(c,mist+(f-.5)*.11,sky);
 }else{
 vec2 scale=resolution/vec2(aspect,1.);
 scale=fitMode<.5?scale/max(scale.x,scale.y):(fitMode<1.5?scale/min(scale.x,scale.y):vec2(1));
 vec2 coord=(uv-.5)*scale/zoom+.5+mouse*.028;
 c=any(greaterThan(abs(coord-.5),vec2(.5)))?vec3(.025):texture(bg,coord).rgb;
 }
 c=(mix(vec3(dot(c,vec3(.2126,.7152,.0722))),c,saturation)-.5)*contrast+.5;
 c*=brightness*tint;
 vec2 u=(p-vec2(clockX,clockY)-mouse*.004)/clockSize/vec2(.68*min(1.,ratio.x/ratio.y*1.14),.52)+.5;
 if(showClock>.5 && all(lessThan(abs(u-.5),vec2(.5)))){
 float a=texture(digits,u).r;
 float glow=textureLod(digits,u,5.).r;
 float fade=flatMode>.5?1.:smoothstep(.22,.6,dot(c,vec3(.333)))*(1.-smoothstep(-.13,.21,p.y-clockY))*(.62+f*.42);
 c+=vec3(.83,.94,1.)*opacity*fade*(a*(flatMode>.5?.82:.22)+glow*.12);
 }
 if(weather>.5){
 float flash=mod(t+9.,47.);
 float bolt=exp(-flash*7.)+.6*exp(-abs(flash-.28)*27.);
 c+=vec3(.59,.72,1.)*flashes*bolt*.38*max(0.,1.-length((p-vec2(.61,.08))*2.4));
 float fog=smoothstep(.22,.85,p.y)*(1.-smoothstep(.84,1.,p.y)*.65);
 c=mix(c,mist,.42*fogLevel*fog*f);
 if(shafts>.5){
   float ray=(p.x-.61)/(.45+p.y)+.015*sin(t*.13);
   float rays=noiseAt(vec2(ray*30.,t*.035))*.6+noiseAt(vec2(ray*78.,3.+t*.05))*.4;
   c+=vec3(.82,.71,.52)*.095*rays*exp(-abs(ray)*4.)*fog;
 }
 float flight=mod(t+6.,32.);
 if(flock>.5 && flight<19. && p.y<.53){
 for(int i=0;i<9;i++){
 float k=float(i);
 vec2 pos=vec2(1.09-flight*.066+.15*(hash(k+1.)-.5),.265+.1*(hash(k+5.)-.5)+.045*sin(.34*t+k*.65));
 vec2 v=(p-pos)*vec2(115,65)+.5;
 if(all(lessThan(abs(v-.5),vec2(.5)))){
 float frame=floor(mod(t*22.+7.*k,24.));
 vec4 b=texture(birds,(v+vec2(mod(frame,8.),floor(frame/8.)))*vec2(200./1603.,205./616.));
 c=mix(c,b.rgb,b.a*.58);
 }}}
 if(foliage>.5 && p.y>.32){
 for(int i=0;i<8;i++){
 float k=float(i);
 float y=fract(t*(.058+hash(k)*.04)+hash(k+9.));
 float theta=t*2.+k*31.;
 vec2 v=(p-vec2(fract(hash(k+3.)-.23*y+.034*sin(theta*.55)),.32+.76*y))*vec2(1.778,1);
 v=mat2(cos(theta),sin(theta),-sin(theta),cos(theta))*v;
 c=mix(c,vec3(.10,.145,.08),.75*(1.-smoothstep(.005,.009,length(v*vec2(1,2.7+sin(theta))))));
 }}
 c+=rainLevel*vec3(.75,.85,1.)*(.23*rain(p*vec2(73,5),4.)+.075*rain(p*vec2(155,9),6.)+.055*rain(p*vec2(288,15),8.));
 if(p.y>.93 && abs(p.x-.5)>.22){
 vec2 v=p*vec2(93,26);
 float r=fract(t*2.+noiseAt(floor(v))*20.);
 c+=rainLevel*.09*(1.-r)*(1.-smoothstep(.01,.08,abs(length(fract(v)-.5)-r*.39)));
 }
 }
 color=vec4(c,1);
}





