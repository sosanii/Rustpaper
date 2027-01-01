#version 330 core
uniform mat4 vp;uniform bool worldSpace;uniform vec4 zMotion;
uniform float period;uniform vec2 layerScale,trail;
uniform vec2 canvas,center,extent,gravity,sprite;
uniform vec4 velocity,lifeSize,grid,params;
uniform float time;uniform bool randomAngle; uniform vec4 curve,wave,pull;out vec2 local;
out vec2 uv;
out float fade;
float rnd(float x){return fract(sin(x*11.721+16.47)*12957.73);}
void main(){
 float id=float(gl_InstanceID);
 vec2 corner=vec2(gl_VertexID&1,gl_VertexID>>1);
 float life=max(.02,mix(lifeSize.x,lifeSize.y,rnd(id+.4)));
 float cycle=max(period,life);
 float age=cycle*fract(time/cycle+rnd(id+.5));
 float phase=age/life;
 vec2 v=mix(velocity.xy,velocity.zw,vec2(rnd(id+10.),rnd(id+45.)));
 vec2 pos=center+extent*(vec2(rnd(id+1.),rnd(id+2.))*2.-1.);
 pos+=v*age+.5*gravity*age*age/(1.+params.y*age);
 local=corner-.5;
 pos+=wave.xy*wave.w*sin(age*wave.z+id);
 vec2 diff=center+pull.xy-pos;float dist=length(diff);
 if(dist>max(1.,pull.w))pos+=diff/dist*clamp(pull.z*age*age*.02,-dist,dist);
 float size=mix(lifeSize.z,lifeSize.w,rnd(id+.9));
 size*=mix(curve.z,curve.w,phase);float ang=params.z*age+params.w+(randomAngle?rnd(id+51.)*6.283:0.);
 vec2 dim=vec2(size);
 if(trail.x>0.){dim.y+=min(trail.y,length(v)*trail.x);ang=atan(-v.x,v.y);}
 vec2 delta=mat2(cos(ang),sin(ang),-sin(ang),cos(ang))*(corner-.5)*dim;
 pos=center+(pos-center)*layerScale;delta*=layerScale;
 gl_Position=vec4((pos+delta)/canvas*vec2(2.,-2.)+vec2(-1.,1.),0.,1.);
 if(worldSpace){
  float z=zMotion.x+zMotion.y*(rnd(id+5.)*2.-1.)+age*mix(zMotion.z,zMotion.w,rnd(id+17.));
  gl_Position=vp*vec4(pos,z,1.);
  gl_Position.xy+=delta*vec2(length(vec3(vp[0].x,vp[1].x,vp[2].x)),-length(vec3(vp[0].y,vp[1].y,vp[2].y)));
 }
 float frame=mod(floor(time*grid.w+id*3.),grid.z);
 uv=(vec2(mod(frame,grid.x),floor(frame/grid.x))+vec2(corner.x,1.-corner.y))*sprite;
 fade=smoothstep(0.,max(.001,curve.x),phase)*(1.-smoothstep(min(.999,curve.y),1.,phase))*params.x;
}
