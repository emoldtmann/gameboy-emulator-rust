#version 330 core
uniform usampler2D frame;
uniform usampler2D prev_frame;
uniform vec3 palette[4];
uniform float ghosting; // 0.0 = off, e.g. 0.3
uniform float grid;     // 0.0 = off, e.g. 0.2
in vec2 uv;
out vec4 color;

const vec2 SCREEN = vec2(160.0, 144.0);
const float LINE_WIDTH = 0.2; // in Game Boy pixels

vec3 texel(ivec2 p) {
    p = clamp(p, ivec2(0), ivec2(SCREEN) - 1);
    vec3 now  = palette[texelFetch(frame, p, 0).r];
    vec3 prev = palette[texelFetch(prev_frame, p, 0).r];
    return mix(now, prev, ghosting);
}

// Total width of all grid lines between 0 and x
vec2 line_integral(vec2 x) {
    x += LINE_WIDTH * 0.5; // center the lines on the pixel borders
    return floor(x) * LINE_WIDTH + min(fract(x), LINE_WIDTH);
}

void main() {
    // Area covered by this screen pixel, in Game Boy pixels
    vec2 pos  = uv * SCREEN;
    vec2 size = fwidth(pos);
    vec2 lo   = pos - size * 0.5;
    vec2 hi   = pos + size * 0.5;

    // Blend neighbours by the share of the area they cover
    vec2 border = floor(hi);
    vec2 f = clamp((hi - border) / size, 0.0, 1.0);
    ivec2 p = ivec2(border);
    vec3 c = mix(
        mix(texel(p + ivec2(-1, -1)), texel(p + ivec2(0, -1)), f.x),
        mix(texel(p + ivec2(-1,  0)), texel(p), f.x),
        f.y
    );

    // Share of the area covered by grid lines
    vec2 line = (line_integral(hi) - line_integral(lo)) / size;
    float coverage = 1.0 - (1.0 - line.x) * (1.0 - line.y);

    // Fade the grid out when the pixels get too small for it
    float scale = 1.0 / max(size.x, size.y);
    c *= 1.0 - grid * coverage * smoothstep(2.0, 4.0, scale);

    color = vec4(c, 1.0);
}