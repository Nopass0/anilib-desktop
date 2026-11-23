/**
 * WebGL2 renderer that draws video frames through a colour-grading shader (brightness, contrast,
 * saturation, gamma, temperature, tint, hue, shadows, highlight compression, B&W, sepia, matte,
 * vignette, film grain, sharpening). Runs entirely on the GPU, one
 * texture upload per decoded frame, so it does not affect playback smoothness.
 * @module player/glRenderer
 */
import type { ShaderParams } from "../lib/videoFilter";

/** Vertex shader: full-screen triangle strip. */
const VS = `#version 300 es
in vec2 p;
out vec2 v;
void main() {
  v = vec2((p.x + 1.0) * 0.5, 1.0 - (p.y + 1.0) * 0.5);
  gl_Position = vec4(p, 0.0, 1.0);
}`;

/** Fragment shader: colour grading pipeline. */
const FS = `#version 300 es
precision highp float;
in vec2 v;
out vec4 o;
uniform sampler2D t;
uniform vec2 texel;
uniform float br, ct, sat, gam, warm, hl, sharp, tint, hue, shad, mono, sepia, fade, vig, grain, time;
uniform vec2 aspect;
const vec3 L = vec3(0.2126, 0.7152, 0.0722);
void main() {
  vec3 c = texture(t, v).rgb;
  if (sharp > 0.001) {
    vec3 b = (texture(t, v + vec2(texel.x, 0.0)).rgb + texture(t, v - vec2(texel.x, 0.0)).rgb
            + texture(t, v + vec2(0.0, texel.y)).rgb + texture(t, v - vec2(0.0, texel.y)).rgb) * 0.25;
    c += (c - b) * sharp * 1.6;
  }
  c = pow(max(c, 0.0), vec3(1.0 / gam));
  c += br * 0.25;
  c = (c - 0.5) * (1.0 + ct * 0.6) + 0.5;
  float l = dot(c, L);
  c = mix(vec3(l), c, 1.0 + sat);
  // Soft-knee highlight compression: bright and white areas are pulled down smoothly.
  float knee = 0.62 - hl * 0.14;
  vec3 over = max(c - knee, 0.0);
  c = c - over + over / (1.0 + over * hl * 4.0);
  // Shadows: lift (+) or deepen (−) the dark range only.
  float ls = clamp(dot(c, L), 0.0, 1.0);
  c += shad * 0.22 * (1.0 - smoothstep(0.0, 0.55, ls)) * (shad > 0.0 ? 1.0 : 0.8);
  // Temperature: warm lowers blue (more in bright areas) and lifts red; cool does the opposite.
  float lw = clamp(dot(c, L), 0.0, 1.0);
  if (warm >= 0.0) c *= vec3(1.0 + 0.06 * warm, 1.0 - 0.025 * warm, 1.0 - 0.3 * warm * (0.55 + 0.45 * lw));
  else c *= vec3(1.0 + 0.16 * warm, 1.0 + 0.02 * warm, 1.0 - 0.18 * warm);
  // Tint: green (−) ↔ magenta (+).
  c *= vec3(1.0 + 0.08 * tint, 1.0 - 0.1 * tint, 1.0 + 0.08 * tint);
  // Hue rotation around the grey axis (Rodrigues), ±180°.
  if (abs(hue) > 0.001) {
    float a = hue * 3.14159265;
    vec3 k = vec3(0.57735);
    float ca = cos(a);
    c = c * ca + cross(k, c) * sin(a) + k * dot(k, c) * (1.0 - ca);
  }
  // Black-and-white and sepia toning.
  float lm = dot(c, L);
  c = mix(c, vec3(lm), mono);
  vec3 sp = vec3(dot(c, vec3(0.393, 0.769, 0.189)), dot(c, vec3(0.349, 0.686, 0.168)), dot(c, vec3(0.272, 0.534, 0.131)));
  c = mix(c, sp, sepia);
  // Matte: raise the black point, slightly lower the white point.
  c = fade * 0.14 + c * (1.0 - fade * 0.2);
  // Vignette: elliptical falloff towards the corners.
  vec2 q = (v - 0.5) * aspect;
  c *= 1.0 - vig * 0.75 * smoothstep(0.25, 0.85, length(q));
  // Film grain: per-frame hash noise, stronger in midtones.
  if (grain > 0.001) {
    float n = fract(sin(dot(v * 1000.0 + time, vec2(12.9898, 78.233))) * 43758.5453) - 0.5;
    float mid = 1.0 - abs(dot(c, L) - 0.5) * 1.4;
    c += n * grain * 0.16 * max(mid, 0.25);
  }
  o = vec4(clamp(c, 0.0, 1.0), 1.0);
}`;

/** GPU colour-grading renderer bound to a canvas. */
export class GlRenderer {
  private readonly gl: WebGL2RenderingContext;
  private readonly prog: WebGLProgram;
  private readonly tex: WebGLTexture;
  private readonly u: Record<string, WebGLUniformLocation | null>;

  /**
   * @param gl WebGL2 context.
   * @param prog Linked program.
   * @param tex Video texture.
   */
  private constructor(gl: WebGL2RenderingContext, prog: WebGLProgram, tex: WebGLTexture) {
    this.gl = gl;
    this.prog = prog;
    this.tex = tex;
    this.u = Object.fromEntries(["texel", "br", "ct", "sat", "gam", "warm", "hl", "sharp", "tint", "hue", "shad", "mono", "sepia", "fade", "vig", "grain", "time", "aspect"].map((n) => [n, gl.getUniformLocation(prog, n)]));
  }

  /**
   * Creates a renderer.
   * @param canvas Target canvas.
   * @returns Renderer, or `null` when WebGL2 is unavailable or shaders fail to compile.
   */
  static create(canvas: HTMLCanvasElement): GlRenderer | null {
    const gl = canvas.getContext("webgl2", { alpha: false, antialias: false, premultipliedAlpha: false, preserveDrawingBuffer: false });
    if (!gl) return null;
    const compile = (type: number, src: string): WebGLShader | null => {
      const s = gl.createShader(type);
      if (!s) return null;
      gl.shaderSource(s, src);
      gl.compileShader(s);
      return gl.getShaderParameter(s, gl.COMPILE_STATUS) ? s : null;
    };
    const vs = compile(gl.VERTEX_SHADER, VS);
    const fs = compile(gl.FRAGMENT_SHADER, FS);
    const prog = gl.createProgram();
    if (!vs || !fs || !prog) return null;
    gl.attachShader(prog, vs);
    gl.attachShader(prog, fs);
    gl.linkProgram(prog);
    if (!gl.getProgramParameter(prog, gl.LINK_STATUS)) return null;
    const buf = gl.createBuffer();
    gl.bindBuffer(gl.ARRAY_BUFFER, buf);
    gl.bufferData(gl.ARRAY_BUFFER, new Float32Array([-1, -1, 1, -1, -1, 1, 1, 1]), gl.STATIC_DRAW);
    const loc = gl.getAttribLocation(prog, "p");
    gl.enableVertexAttribArray(loc);
    gl.vertexAttribPointer(loc, 2, gl.FLOAT, false, 0, 0);
    const tex = gl.createTexture();
    if (!tex) return null;
    gl.bindTexture(gl.TEXTURE_2D, tex);
    for (const [k, val] of [
      [gl.TEXTURE_MIN_FILTER, gl.LINEAR],
      [gl.TEXTURE_MAG_FILTER, gl.LINEAR],
      [gl.TEXTURE_WRAP_S, gl.CLAMP_TO_EDGE],
      [gl.TEXTURE_WRAP_T, gl.CLAMP_TO_EDGE],
    ] as const)
      gl.texParameteri(gl.TEXTURE_2D, k, val);
    return new GlRenderer(gl, prog, tex);
  }

  /**
   * Uploads the current video frame and draws it with the given parameters.
   * @param video Source video (must be CORS-clean).
   * @param p Shader parameters.
   */
  draw(video: HTMLVideoElement, p: ShaderParams): void {
    const { gl } = this;
    const w = video.videoWidth;
    const h = video.videoHeight;
    if (!w || !h) return;
    const canvas = gl.canvas as HTMLCanvasElement;
    if (canvas.width !== w || canvas.height !== h) {
      canvas.width = w;
      canvas.height = h;
    }
    gl.viewport(0, 0, w, h);
    gl.useProgram(this.prog);
    gl.bindTexture(gl.TEXTURE_2D, this.tex);
    gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA, gl.RGBA, gl.UNSIGNED_BYTE, video);
    gl.uniform2f(this.u["texel"] ?? null, 1 / w, 1 / h);
    gl.uniform1f(this.u["br"] ?? null, p.brightness);
    gl.uniform1f(this.u["ct"] ?? null, p.contrast);
    gl.uniform1f(this.u["sat"] ?? null, p.saturation);
    gl.uniform1f(this.u["gam"] ?? null, p.gamma);
    gl.uniform1f(this.u["warm"] ?? null, p.warmth);
    gl.uniform1f(this.u["hl"] ?? null, p.highlights);
    gl.uniform1f(this.u["sharp"] ?? null, p.sharpness);
    gl.uniform1f(this.u["tint"] ?? null, p.tint);
    gl.uniform1f(this.u["hue"] ?? null, p.hue);
    gl.uniform1f(this.u["shad"] ?? null, p.shadows);
    gl.uniform1f(this.u["mono"] ?? null, p.mono);
    gl.uniform1f(this.u["sepia"] ?? null, p.sepia);
    gl.uniform1f(this.u["fade"] ?? null, p.fade);
    gl.uniform1f(this.u["vig"] ?? null, p.vignette);
    gl.uniform1f(this.u["grain"] ?? null, p.grain);
    gl.uniform1f(this.u["time"] ?? null, (performance.now() / 41.7) % 997);
    gl.uniform2f(this.u["aspect"] ?? null, Math.min(1.6, w / h / 1.2), 1);
    gl.drawArrays(gl.TRIANGLE_STRIP, 0, 4);
  }
}

/**
 * Average luminance of a frame, sampled on a tiny canvas (cheap, ~0.1 ms).
 * @param video Source video.
 * @param probe Reusable 2D canvas.
 * @returns 0..1, or 0.5 when unavailable.
 */
export function frameLuma(video: HTMLVideoElement, probe: HTMLCanvasElement): number {
  if (video.readyState < 2) return 0.5;
  probe.width = 32;
  probe.height = 18;
  const ctx = probe.getContext("2d", { willReadFrequently: true });
  if (!ctx) return 0.5;
  ctx.drawImage(video, 0, 0, 32, 18);
  const d = ctx.getImageData(0, 0, 32, 18).data;
  let sum = 0;
  for (let i = 0; i < d.length; i += 4) sum += 0.2126 * (d[i] ?? 0) + 0.7152 * (d[i + 1] ?? 0) + 0.0722 * (d[i + 2] ?? 0);
  return sum / (d.length / 4) / 255;
}
