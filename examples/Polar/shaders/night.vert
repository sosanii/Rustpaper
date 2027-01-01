attribute vec3 a_Position;
attribute vec2 a_TexCoord;
varying vec2 v_TexCoord;
uniform mat4 g_ModelViewProjectionMatrix;
void main(){
 v_TexCoord=a_TexCoord;
 gl_Position=mul(vec4(a_Position,1.),g_ModelViewProjectionMatrix);
}
