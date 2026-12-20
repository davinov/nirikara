// The generative background: color blobs mixed in OKLab, bent by waves. Over
// them, a soft fold with a light shadow, like GNOME's "amber" wallpaper, glass
// hexagons, or glass stripes. The CPU sends the moving parts for the current time.

uniform vec2 u_size;       // framebuffer size, in pixels
uniform int u_count;       // number of colors, 2 to 12
uniform vec3 u_colors[12]; // OKLab
uniform vec2 u_top[12];    // blob centers of the upper layer, x and y in 0..1
uniform vec2 u_bottom[12]; // and of the lower layer
uniform float u_swirl;     // 0 flat, 1 normal, 2 strong
uniform vec4 u_phase;      // the waves' phases
uniform float u_wave;      // the fold's phase
uniform int u_glass;       // 0: the fold; otherwise how many glass hexagons
uniform vec4 u_hex[7];     // hexagons, back to front: center (x scaled by aspect), radius, angle
uniform int u_stripes;     // 0: no stripes; 1: up and down; 2: across
uniform vec3 u_drift;      // how far each layer of stripes drifted, in stripes, 0 to 256

out vec4 frag;

vec3 field_top(vec2 p, float aspect) {
    // Weights are relative to the nearest center, so the nearest color always
    // counts fully: far from every center, the weights would fade to black.
    float near = 1e9;
    for (int i = 0; i < u_count; i++) {
        vec2 d = p - vec2(u_top[i].x * aspect, u_top[i].y);
        near = min(near, dot(d, d));
    }
    vec3 acc = vec3(0.0);
    float sum = 0.0;
    for (int i = 0; i < u_count; i++) {
        vec2 d = p - vec2(u_top[i].x * aspect, u_top[i].y);
        float w = exp(-(dot(d, d) - near) / 0.14);
        acc += w * u_colors[i];
        sum += w;
    }
    return acc / sum;
}

vec3 field_bottom(vec2 p, float aspect) {
    // Weights are relative to the nearest center, so the nearest color always
    // counts fully: far from every center, the weights would fade to black.
    float near = 1e9;
    for (int i = 0; i < u_count; i++) {
        vec2 d = p - vec2(u_bottom[i].x * aspect, u_bottom[i].y);
        near = min(near, dot(d, d));
    }
    vec3 acc = vec3(0.0);
    float sum = 0.0;
    for (int i = 0; i < u_count; i++) {
        vec2 d = p - vec2(u_bottom[i].x * aspect, u_bottom[i].y);
        float w = exp(-(dot(d, d) - near) / 0.14);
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

// Signed distance to a hexagon of inner radius r with round corners (Inigo Quilez).
float hexagon(vec2 p, float r) {
    const vec3 k = vec3(-0.866025404, 0.5, 0.577350269);
    float rr = 0.22 * r;
    r -= rr;
    p = abs(p);
    p -= 2.0 * min(dot(k.xy, p), 0.0) * k.xy;
    p -= vec2(clamp(p.x, -k.z * r, k.z * r), r);
    return length(p) * sign(p.y) - rr;
}

// Distance to hexagon i, in its own turned frame.
float hex_dist(vec2 p, int i, float aspect) {
    vec4 h = u_hex[i];
    vec2 q = p - vec2(h.x * aspect, h.y);
    float c = cos(h.w), s = sin(h.w);
    return hexagon(mat2(c, s, -s, c) * q, h.z);
}

// Glass hexagons over the soft colors: light, see-through panes. Each one bends
// and brightens what is behind it, glows at its edge, has a thin lit rim with a
// faint rainbow, and casts a faint shadow. The back ones are fainter and softer.
vec3 glass(vec2 p, vec2 w, float aspect) {
    vec3 lab = field_top(w, aspect);
    float px = 1.5 / u_size.y;
    vec2 light = normalize(vec2(-0.6, -0.8));
    for (int i = 0; i < u_glass; i++) {
        float near = float(i) / float(max(u_glass - 1, 1)); // 0 at the back, 1 at the front
        float soft = px + (1.0 - near) * 0.012; // out of focus at the back
        float r = u_hex[i].z;
        vec2 center = vec2(u_hex[i].x * aspect, u_hex[i].y);
        // Faint shadow: the shape, moved down and very blurred.
        float ds = hex_dist(p - vec2(0.01, 0.03) * r / 0.3, i, aspect);
        lab.x -= (0.015 + 0.025 * near) * (1.0 - smoothstep(-0.03, 0.09, ds));
        float d = hex_dist(p, i, aspect);
        // A glow around the edge, inside and out.
        lab.x += (0.04 + 0.06 * near) * exp(-abs(d) / 0.03);
        if (d > soft) continue;
        // The edge's normal, from the distance's slope.
        vec2 e = vec2(px, 0.0);
        vec2 n = normalize(vec2(hex_dist(p + e.xy, i, aspect) - hex_dist(p - e.xy, i, aspect),
                                hex_dist(p + e.yx, i, aspect) - hex_dist(p - e.yx, i, aspect)) + 1e-6);
        // A wide bevel bends the light near the edge; the middle magnifies a bit.
        float bevel = clamp(-d / (0.35 * r), 0.0, 1.0);
        vec2 bent = w + n * 0.05 * (1.0 - bevel) * (1.0 - bevel) + (center - p) * 0.15;
        vec3 g = field_top(bent, aspect);
        g.x += 0.06;      // brighter behind the glass
        g.yz *= 1.25;     // and more colorful, not grey
        // Light falls from the top left: the pane is lighter there, with a soft sheen.
        vec2 q = (p - center) / r;
        // A square, not pow(): pow() is undefined for a negative base (NaN in WebGL).
        float sheen = dot(q, vec2(0.8, -0.6)) + 0.3;
        g.x += 0.06 * dot(q, -light) + 0.05 * exp(-sheen * sheen / 0.02);
        // The rim: a thin bright line, brightest where it faces the light, with
        // a faint rainbow that turns around the pane.
        float rim = exp(-abs(d) / (0.5 * soft + 0.001));
        float facing = max(dot(n, -light), 0.0);
        float hue = atan(n.y, n.x) * 2.0;
        g.x += rim * (0.08 + 0.30 * facing) * (0.4 + 0.6 * near);
        g.yz += rim * 0.05 * vec2(cos(hue), sin(hue));
        // See-through: the pane only partly covers what is behind it.
        lab = mix(lab, g, (0.3 + 0.35 * near) * (1.0 - smoothstep(-soft, soft, d)));
    }
    return lab;
}

float hash(float n) { return fract(sin(n * 127.1) * 43758.5453); }

// Glass stripes of random width over the soft colors, like GNOME 3's "Stripes".
// No waves: the stripes stay straight. Three layers at different scales drift
// at their own speed, like panes at different depths. Each stripe is lighter
// at one edge, and the screen is brighter in the middle.
vec3 stripes(vec2 p, float aspect) {
    vec3 lab = field_top(p, aspect);
    float x = u_stripes == 2 ? p.y : p.x;
    float px = 1.0 / u_size.y;
    for (int i = 0; i < 3; i++) {
        float fi = float(i);
        float fq = 7.0 * pow(2.1, fi); // stripes per screen height
        float xx = x * fq + u_drift[i] + fi * 13.0;
        float f = fract(xx);
        // The pattern repeats every 256 stripes, so the drift can wrap there.
        float c = mod(floor(xx), 256.0);
        float wd = 0.25 + 0.7 * hash(c + fi * 31.0);
        float soft = px * fq * 1.5 + 0.03;
        float bar = smoothstep(0.0, soft, f) * (1.0 - smoothstep(wd - soft, wd, f));
        float tone = hash(c * 1.7 + fi * 7.0) * 2.0 - 0.7; // some lighter, some darker
        float sheen = exp(-f / (0.15 * wd));                // the bright edge
        lab.x += bar * (0.07 / (1.0 + 0.5 * fi) * tone + 0.05 * sheen);
    }
    vec2 q = (p - vec2(0.5 * aspect, 0.5)) / vec2(aspect, 1.0);
    lab.x += 0.10 * exp(-dot(q, q) / 0.08) - 0.32 * dot(q, q);
    return lab;
}

void main() {
    float aspect = u_size.x / u_size.y;
    vec2 p = vec2(gl_FragCoord.x, u_size.y - gl_FragCoord.y) / u_size.y;
    if (u_stripes > 0) {
        frag = vec4(srgb_from_linear(linear_from_oklab(stripes(p, aspect))), 1.0);
        return;
    }
    float s = u_swirl;
    // Waves bend the space, so the blobs and the fold look like cloth.
    vec2 w = vec2(
        p.x + s * 0.18 * sin(2.1 * p.y + 1.3 * sin(1.7 * p.x + u_phase.x) + u_phase.y),
        p.y + s * 0.18 * sin(1.9 * p.x + 1.1 * sin(2.3 * p.y - u_phase.z) - u_phase.w));
    if (u_glass > 0) {
        frag = vec4(srgb_from_linear(linear_from_oklab(glass(p, w, aspect))), 1.0);
        return;
    }
    // The fold: the lower layer starts under a slow wave, with a soft edge and a light shadow.
    float wave = 0.55 + 0.14 * s * sin(3.14159265 * w.x / aspect * 1.5 - 0.6 + u_wave);
    float dy = w.y - wave;
    float m = smoothstep(0.0, 1.0, clamp((dy + 0.04) / 0.12, 0.0, 1.0));
    vec3 lab = mix(field_top(w, aspect), field_bottom(w, aspect), m);
    float under = max(dy, 0.0) / 0.18;
    float shade = 1.0 - 0.25 * min(s, 1.0) * under * exp(-under);
    frag = vec4(srgb_from_linear(linear_from_oklab(lab) * shade), 1.0);
}
