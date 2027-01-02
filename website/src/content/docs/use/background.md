---
title: Background
description: The wallpaper, the animated background, and custom shaders.
sidebar:
  order: 4
---

The Background module draws the wallpaper. Change it in **Settings >
Background**, or in the `[background]` part of
`~/.config/nirikara/config.toml`.

It has two modes:

- **Image**: a picture, with a color around it.
- **Generative**: soft colors that move slowly, drawn on the GPU.

## Image

```toml
[background]
mode = "image"
image = "/usr/share/backgrounds/gnome/adwaita-l.jxl"
fit = "zoom"
color = "#241f31"
```

| Key | What it does |
|---|---|
| `image` | The picture file. Empty: the color only. |
| `fit` | `"zoom"` fills the screen and cuts the edges. `"fit"` shows the whole picture. `"stretch"` fills the screen and changes the shape. `"center"` keeps the size, smaller if needed. |
| `color` | The color behind the picture, as `#rrggbb`. It shows around the picture with `"fit"` and `"center"`. |

## Generative

```toml
[background]
mode = "generative"

[background.generative]
pattern = "fold"
colors = ["#f8c825", "#f77f0c", "#e3242b", "#c051c8", "#3d82e0"]
colors_dark = ["#c64fcf", "#d51a25", "#2a3fb5", "#6a2ca0", "#2f6ee0"]
speed = 1.0
swirl = 1.0
```

| Key | What it does |
|---|---|
| `pattern` | What is drawn over the colors: `"fold"`, `"glass"`, `"stripes"` or `"custom"`. |
| `colors` | 2 to 12 colors, as `#rrggbb`. |
| `colors_dark` | The colors when the dark style is on. |
| `speed` | `1.0` is a slow drift. `0.0` stands still. At most `5.0` in the settings app. |
| `swirl` | How much the waves bend the colors, from `0.0` (flat) to `2.0`. Stripes have no swirl. |
| `hexagons` | Glass only: how many hexagons, 3 to 7. |
| `size` | Glass only: the size of the hexagons, 0.5 to 1.5. |
| `horizontal` | Stripes only: `true` for stripes that go across, `false` (the default) for stripes that go up and down. |
| `shader` | Custom only: the shader file. See below. |

The settings app has a few presets for the colors: Amber, Lagoon, Moss, Night
and Indigo, the Pride and Progress flags, and the colors of Arch, Debian,
Fedora and Ubuntu.

The patterns:

- **Fold**: a soft fold with a light shadow, like GNOME's "amber" wallpaper.
- **Glass**: glass hexagons that drift and turn slowly.
- **Stripes**: straight glass stripes that drift slowly, like GNOME 3's
  "Stripes" wallpaper.
- **Custom**: your own shader.

### When it stops

The animation uses a little CPU and GPU. It stops, and keeps its last frame:

- on a screen where a window covers the whole screen,
- in power-saver mode.

It moves again in niri's overview.

## Overview blur

```toml
[background]
overview_blur = true
```

In niri's overview, the space behind the workspaces shows a blurred copy of the
background, like GNOME. Set `overview_blur = false` for a sharp copy.

## Custom shader

With `pattern = "custom"`, the background runs your own GLSL fragment shader:

```toml
[background]
mode = "generative"

[background.generative]
pattern = "custom"
shader = "/home/me/.config/nirikara/rings.frag"
```

The shader draws every pixel of the screen. Some rules:

- Leave out the `#version` line. The shell adds `330 core` or `300 es`,
  whichever the GPU uses. Write code that works in both: on NVIDIA, for
  example, the shell uses `300 es`.
- Write the color to an `out vec4`, in sRGB.
- The shell reads the file again when the config changes, not when the file
  changes. To see an edit, choose the file again in the settings app.
- If the shader does not build, the shell draws the fold. Run `nirikara` in a
  terminal to see the error.

### Uniforms

The shell sets these uniforms. Declare the ones you use:

```glsl
uniform vec2 u_size;       // framebuffer size, in pixels
uniform float u_time;      // seconds times `speed`; wraps every hour
uniform int u_count;       // number of colors, 2 to 12
uniform vec3 u_colors[12]; // the colors (or the dark ones), in OKLab
uniform float u_swirl;     // the swirl setting, 0 to 2
```

A shader written for the old limit of 6 colors, with `u_colors[6]`, still
works with 6 colors or fewer. Declare 12 to use more.

`u_time` goes back to 0 every hour. Make your animation loop, or the hour
will show as a jump.

The colors are in [OKLab](https://bottosson.github.io/posts/oklab/), so they
mix without going grey. To get sRGB, copy `linear_from_oklab` and
`srgb_from_linear` from the built-in shader.

The built-in shader also gets `u_top`, `u_bottom`, `u_phase`, `u_wave`,
`u_glass`, `u_hex`, `u_stripes` and `u_drift`, the parts that move. To start from it, copy
[`generative.frag`](https://github.com/davinov/nirikara/blob/main/crates/modules/src/background/generative.frag).

### Example

Rings that move out from the center, in the first two colors:

```glsl title="rings.frag"
uniform vec2 u_size;
uniform float u_time;
uniform vec3 u_colors[12];

out vec4 frag;

vec3 srgb_from_oklab(vec3 c) {
    float l = c.x + 0.3963377774 * c.y + 0.2158037573 * c.z;
    float m = c.x - 0.1055613458 * c.y - 0.0638541728 * c.z;
    float s = c.x - 0.0894841775 * c.y - 1.2914855480 * c.z;
    vec3 lin = vec3(
        4.0767416621 * l*l*l - 3.3077115913 * m*m*m + 0.2309699292 * s*s*s,
        -1.2684380046 * l*l*l + 2.6097574011 * m*m*m - 0.3413193965 * s*s*s,
        -0.0041960863 * l*l*l - 0.7034186147 * m*m*m + 1.7076147010 * s*s*s);
    lin = clamp(lin, 0.0, 1.0);
    return mix(lin * 12.92, 1.055 * pow(lin, vec3(1.0 / 2.4)) - 0.055, step(0.0031308, lin));
}

void main() {
    vec2 p = (gl_FragCoord.xy - 0.5 * u_size) / u_size.y;
    // One ring every 10 s: an hour holds a whole number of rings, so the wrap shows no jump.
    float rings = 0.5 + 0.5 * sin(20.0 * length(p) - 6.2831853 / 10.0 * u_time);
    frag = vec4(srgb_from_oklab(mix(u_colors[0], u_colors[1], rings)), 1.0);
}
