// A soft, prismatic glow that rises from the bottom edge with the sound.
// u_bands: bass, mids, highs (0..1, smoothed). u_fade: 0..1, to show and hide.
// The output is premultiplied: GTK blends it over what is behind.
uniform vec2 u_size;
uniform float u_time;
uniform vec3 u_bands;
uniform float u_fade;
out vec4 frag;

// A prism palette: cyan, violet, pink, and back. No muddy greens.
vec3 prism(float h) {
    vec3 cyan = vec3(0.30, 0.85, 1.00);
    vec3 violet = vec3(0.55, 0.40, 1.00);
    vec3 pink = vec3(1.00, 0.45, 0.85);
    float f = fract(h) * 3.0;
    vec3 c = mix(cyan, violet, smoothstep(0.0, 1.0, f));
    c = mix(c, pink, smoothstep(1.0, 2.0, f));
    return mix(c, cyan, smoothstep(2.0, 3.0, f));
}

// Height of the glow at x: bass lifts it in slow swells, mids and highs ripple it.
float crest(float x, float t) {
    float b = u_bands.x, m = u_bands.y, h = u_bands.z;
    return 0.08
        + 0.50 * b * (0.6 + 0.4 * sin(x * 1.7 + t * 0.4))
        + 0.18 * m * (0.5 + 0.5 * sin(x * 4.3 - t * 0.7))
        + 0.05 * h * (0.5 + 0.5 * sin(x * 8.9 + t * 1.3));
}

// One long, low hill: a thin line near the corners, rising toward the middle.
// `u` is the position across the screen, 0..1.
float hill(float u) {
    return pow(sin(3.14159 * clamp(u, 0.0, 1.0)), 0.6);
}

// A soft body under the crest, and a thin veil along it.
float glow(float x, float y, float t) {
    float c = max(crest(x, t) * hill(x / 4.0), 0.01);
    float body = exp(-2.2 * (y / c) * (y / c));
    float d = (y - 0.8 * c) / (0.09 + 0.06 * u_bands.z);
    return 0.7 * body + 0.3 * exp(-d * d) * (0.4 + u_bands.z);
}

void main() {
    vec2 uv = gl_FragCoord.xy / u_size;
    float x = uv.x * 4.0;
    float t = u_time;
    // Chromatic aberration: red and blue see the glow slightly shifted.
    float shift = 0.02 + 0.06 * u_bands.z;
    vec3 light = vec3(
        glow(x + shift, uv.y * 0.97, t),
        glow(x, uv.y, t),
        glow(x - shift, uv.y * 1.03, t)
    );
    // The prism drifts slowly across the screen, washed a little toward white.
    vec3 tint = mix(prism(uv.x * 0.6 + t * 0.015), vec3(1.0), 0.2);
    float energy = 0.5 + 0.7 * max(u_bands.x, max(u_bands.y, u_bands.z));
    // The light also dims toward the corners, along the same hill.
    float sides = 0.35 + 0.65 * hill(uv.x);
    vec3 col = light * tint * energy * sides * u_fade * 0.8;
    float a = clamp(max(col.r, max(col.g, col.b)), 0.0, 1.0);
    frag = vec4(min(col, vec3(a)), a);
}
