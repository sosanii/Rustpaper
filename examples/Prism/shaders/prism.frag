varying vec3 world;
uniform float g_Time;
void main(){
 vec3 n=normalize(cross(ddx(world),ddy(world)));
 float w=clamp(.5+.4*n.x+.34*world.y,0.,1.);
 vec3 rgb=mix(vec3(.21,.08,.56),vec3(.11,.96,1.),w);
 rgb+=vec3(.55,.28,.16)*pow(.5+.5*cos(world.y*10.+g_Time*2.+n.x*4.),12.);
 gl_FragColor=vec4(rgb,1.);
}
