varying vec2 v_TexCoord;
uniform float g_Time;
uniform float g_Intensity; // {"material":"light","default":1.0}
uniform vec3 g_Hue; // {"material":"hue","default":"0.08 0.96 0.74"}
float hash(vec2 p){return fract(sin(dot(p,vec2(23.717,132.09)))*34621.75);}
void main(){
 vec2 uv=v_TexCoord;
 float x=uv.x,y=uv.y,t=g_Time*.3;
 vec3 c=mix(vec3(.016,.03,.095),vec3(.135,.23,.36),y);
 vec2 p=uv*vec2(200.,112.);
 float star=hash(floor(p));
 c+=step(.974,star)*exp(-17.*dot(fract(p)-.5,fract(p)-.5))*(.5+.25*sin(23.*star+t));
 for(int i=0;i<5;i++){
  float k=float(i);
  float v=x*7.+.12*k+.3*sin(t+x*4.);
  float d=y-.55+.11*sin(v+t)+.06*cos(v*2.-t)-.025*k;
  float ray=.57+.28*sin(23.*v+t)+.15*cos(49.*v+3.*t);
  c+=mix(g_Hue,vec3(.55,.22,1.),k*.21)*g_Intensity*ray*.4*exp(-abs(d)*(d>0.?67.:9.));
 }
 for(int j=0;j<4;j++){
  float f=float(j);
  float ridge=.78+.052*f+.052*sin(x*9.+f)+.03*cos(x*21.-f*2.)+.012*sin(56.*x+f)+.004*sin(175.*x);
  c=mix(c,vec3(.012,.029,.063)*(3.1-.85*f),smoothstep(ridge-.002,ridge+.002,y));
 }
 gl_FragColor=vec4(c,1.);
}
