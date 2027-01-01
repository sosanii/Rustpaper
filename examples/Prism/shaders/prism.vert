attribute vec3 a_Position;
uniform mat4 g_ModelViewProjectionMatrix;
uniform mat4 g_ModelMatrix;
varying vec3 world;
void main(){
 world=mul(g_ModelMatrix,vec4(a_Position,1.)).xyz;
 gl_Position=mul(g_ModelViewProjectionMatrix,vec4(a_Position,1.));
}
