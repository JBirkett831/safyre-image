#version 300 es
// The picture: a checkerboard where it's see-through, a layer's pixels
// (straight alpha in, premultiplied out), or the selection's marching ants.
precision highp float;

in vec2 v_local;
in vec2 v_uv;
in vec2 v_pos;            // logical px, origin top left
out vec4 frag;

uniform int mode;         // 0 checkerboard, 1 layer, 2 ants
uniform sampler2D tex;
uniform float alpha;
uniform float time;

void main() {
    if (mode == 0) {
        vec2 c = floor(v_pos / 8.0);
        float k = mod(c.x + c.y, 2.0);
        frag = vec4(vec3(mix(0.867, 1.0, k)), 1.0);
    } else if (mode == 1) {
        vec4 t = texture(tex, v_uv);
        frag = vec4(t.rgb * t.a, t.a) * alpha;
    } else {
        float m = texture(tex, v_uv).r;
        float d = abs(m - 0.5) / max(fwidth(m), 1e-4);
        float line = 1.0 - smoothstep(0.5, 1.5, d);
        float dash = step(0.5, fract((v_pos.x + v_pos.y) / 8.0 + time));
        frag = vec4(vec3(dash) * line, line);
    }
}
