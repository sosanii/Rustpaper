// [COMBO] {"name":"STARS","default":1}
varying vec4 v_TexCoord;
uniform float u_Phase; // {"material":"phase","default":0.0}
void main(){
 vec2 p=(v_TexCoord.xy-0.5)*vec2(1.778,1.);
 float h=length(p+vec2(.01,.08));
 vec3 c=mix(vec3(.02,.052,.15),vec3(.28,.28,.53),smoothstep(-.45,.45,p.y));
 c+=vec3(.95,.48,.26)*exp(-h*4.)*(.65+.35*u_Phase);
 c=mix(c,mix(vec3(1.,.92,.67),vec3(1.,.47,.36),p.y+.6),1.-smoothstep(.24,.242,h));
 #if STARS
 vec2 grid=p*48.;
 float r=fract(sin(dot(floor(grid),vec2(31.73,71.38)))*42753.);
 c+=smoothstep(.94,1.,r)*(1.-smoothstep(0.,.09,length(fract(grid)-.5)))*smoothstep(.245,.26,h);
 #endif
 gl_FragColor=vec4(c,1.);
}