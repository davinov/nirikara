// The generative background: color blobs mixed in OKLab, bent by waves, and a
// soft fold with a light shadow, like GNOME's "amber" wallpaper. The CPU sends
// the blob centers and the wave phases for the current time.

uniform vec2 u_size;       // framebuffer size, in pixels
uniform int u_count;       // number of colors, 2 to 6
uniform vec3 u_colors[6];  // OKLab
uniform vec2 u_top[6];     // blob centers of the upper layer, x and y in 0..1
uniform vec2 u_bottom[6];  // and of the lower layer
uniform float u_swirl;     // 0 flat, 1 normal, 2 strong
uniform vec4 u_phase;      // the waves' phases
uniform float u_wave;      // the fold's phase

out vec4 frag;

vec3 field_top(vec2 p, float aspect) {
    vec3 acc = vec3(0.0);
    float sum = 1e-9;
    for (int i = 0; i < u_count; i++) {
        vec2 d = p - vec2(u_top[i].x * aspect, u_top[i].y);
        float w = exp(-dot(d, d) / 0.14);
        acc += w * u_colors[i];
        sum += w;
    }
    return acc / sum;
}

vec3 field_bottom(vec2 p, float aspect) {
    vec3 acc = vec3(0.0);
    float sum = 1e-9;
    for (int i = 0; i < u_count; i++) {
        vec2 d = p - vec2(u_bottom[i].x * aspect, u_bottom[i].y);
        float w = exp(-dot(d, d) / 0.14);
        acc += w * u_colors[i];
        sum += w;
    }
    return acc / sum;
}

vec3 linear_from_oklab(vec3 c) {
    float l = c.x + 0.3963377774 * c.y + 0.2158037573 * c.z;
    float m = c.x - 0.1055613458 * c.y - 0.0638541728 * c.z;
    float s = c.x - 0.0894841775 * c.y - 1.2914855480 * c.z;
    l = l * l * l;
    m = m * m * m;
    s = s * s * s;
    return vec3(
        4.0767416621 * l - 3.3077115913 * m + 0.2309699292 * s,
        -1.2684380046 * l + 2.6097574011 * m - 0.3413193965 * s,
        -0.0041960863 * l - 0.7034186147 * m + 1.7076147010 * s);
}

vec3 srgb_from_linear(vec3 c) {
    c = clamp(c, 0.0, 1.0);
    return mix(c * 12.92, 1.055 * pow(c, vec3(1.0 / 2.4)) - 0.055, step(0.0031308, c));
}

void main() {
    float aspect = u_size.x / u_size.y;
    vec2 p = vec2(gl_FragCoord.x, u_size.y - gl_FragCoord.y) / u_size.y;
    float s = u_swirl;
    // Waves bend the space, so the blobs and the fold look like cloth.
    vec2 w = vec2(
        p.x + s * 0.18 * sin(2.1 * p.y + 1.3 * sin(1.7 * p.x + u_phase.x) + u_phase.y),
        p.y + s * 0.18 * sin(1.9 * p.x + 1.1 * sin(2.3 * p.y - u_phase.z) - u_phase.w));
    // The fold: the lower layer starts under a slow wave, with a soft edge and a light shadow.
    float wave = 0.55 + 0.14 * s * sin(3.14159265 * w.x / aspect * 1.5 - 0.6 + u_wave);
    float dy = w.y - wave;
    float m = smoothstep(0.0, 1.0, clamp((dy + 0.04) / 0.12, 0.0, 1.0));
    vec3 lab = mix(field_top(w, aspect), field_bottom(w, aspect), m);
    float under = max(dy, 0.0) / 0.18;
    float shade = 1.0 - 0.25 * min(s, 1.0) * under * exp(-under);
    frag = vec4(srgb_from_linear(linear_from_oklab(lab) * shade), 1.0);
}
