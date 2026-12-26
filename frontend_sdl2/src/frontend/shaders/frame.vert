#version 330 core
out vec2 uv;

void main() {
    // One triangle covering the whole screen: (0,0), (2,0), (0,2)
    vec2 pos = vec2((gl_VertexID << 1) & 2, gl_VertexID & 2);
    uv = vec2(pos.x, 1.0 - pos.y); // first row of the buffer is the top
    gl_Position = vec4(pos * 2.0 - 1.0, 0.0, 1.0);
}