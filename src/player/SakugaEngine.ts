/**
 * High-Efficiency GPU Sakuga Engine v3 (`Сакуга-движок` — Ghost-Free + D3-Omni):
 *
 * Architectural breakthroughs:
 * 1. **Anime 2s/3s Duplicate Unpacker (`24×14` Probe)**: Anime runs on 8–12 distinct drawings per second
 *    inside a 24fps container. Duplicate holds (`frameDiff < 0.0045`) do NOT reset `prevTex`, so optical
 *    flow runs between TRUE drawings (`41.7–135 ms` intervals) and synthesizes fluid multi-subframe motion!
 * 2. **3-Stage Multi-Scale Flow + Spatial Median Smooth (`160×90` L1 Luma)**: Coarse `4× -> 2× -> 1×` diamond
 *    motion search plus a spatial flow smoother prevents block tearing across anime flat-shaded surfaces.
 * 3. **Occlusion & Divergence Anti-Ghosting**: Uses local flow divergence + post-warp photometric error so
 *    occluded character edges snap to the crispest real keyframe instead of double-exposure 50/50 ghosting.
 * 4. **D3-Omni Adaptive Telemetry**: Real-time `Action Boost` (line crispness during sakuga cuts), `Flash Guard`
 *    (white/strobe softening), and `Ambilight` (throttled ambient glow color callback).
 *
 * @module player/SakugaEngine
 */
import { useEffect, useState } from "react";
import type { D3SmartSettings, SakugaSettings } from "../lib/types";

const FLOW_W = 160;
const FLOW_H = 90;
const PROBE_W = 24;
const PROBE_H = 14;

const DEFAULT_D3_SMART: D3SmartSettings = { actionBoost: true, flashGuard: true, ambilight: true };

const VS = `#version 300 es
in vec2 p;
out vec2 v;
void main() {
  v = vec2((p.x + 1.0) * 0.5, 1.0 - (p.y + 1.0) * 0.5);
  gl_Position = vec4(p, 0.0, 1.0);
}`;

const LUMA_FS = `#version 300 es
precision mediump float;
in vec2 v;
out vec4 o;
uniform sampler2D uSrc;
void main() {
  vec3 c = texture(uSrc, vec2(v.x, 1.0 - v.y)).rgb;
  float y = dot(c, vec3(0.299, 0.587, 0.114));
  o = vec4(y, y, y, 1.0);
}`;

/** 3-stage multi-scale (`4x -> 2x -> 1x`) diamond motion estimator on `160x90` L1-cached luma. */
const FLOW_FS = `#version 300 es
precision mediump float;
in vec2 v;
out vec4 o;
uniform sampler2D uPrevLuma;
uniform sampler2D uCurrLuma;
uniform vec2 uStep;

float crossSad(vec2 uvA, vec2 uvB) {
  float e = abs(texture(uPrevLuma, uvA).r - texture(uCurrLuma, uvB).r) * 2.0;
  e += abs(texture(uPrevLuma, uvA + vec2(uStep.x, 0.0)).r - texture(uCurrLuma, uvB + vec2(uStep.x, 0.0)).r);
  e += abs(texture(uPrevLuma, uvA - vec2(uStep.x, 0.0)).r - texture(uCurrLuma, uvB - vec2(uStep.x, 0.0)).r);
  e += abs(texture(uPrevLuma, uvA + vec2(0.0, uStep.y)).r - texture(uCurrLuma, uvB + vec2(0.0, uStep.y)).r);
  e += abs(texture(uPrevLuma, uvA - vec2(0.0, uStep.y)).r - texture(uCurrLuma, uvB - vec2(0.0, uStep.y)).r);
  return e * (1.0 / 6.0);
}

void main() {
  vec2 uv = clamp(vec2(v.x, 1.0 - v.y), uStep * 5.0, 1.0 - uStep * 5.0);
  float bestErr = crossSad(uv, uv);
  vec2 bestVel = vec2(0.0);

  const vec2 D4[4] = vec2[4](vec2(1.0, 0.0), vec2(-1.0, 0.0), vec2(0.0, 1.0), vec2(0.0, -1.0));
  if (bestErr > 0.007) {
    // Stage 1: Coarse 4-texel wide search for fast anime pans & sakuga camera moves
    for (int i = 0; i < 4; i++) {
      vec2 c4 = D4[i] * uStep * 4.0;
      float e4 = crossSad(uv - c4 * 0.5, uv + c4 * 0.5);
      if (e4 + 0.004 < bestErr) {
        bestErr = e4;
        bestVel = c4;
      }
    }
    // Stage 2: Mid 2-texel refinement
    vec2 center2 = bestVel;
    for (int i = 0; i < 4; i++) {
      vec2 c2 = center2 + D4[i] * uStep * 2.0;
      float e2 = crossSad(uv - c2 * 0.5, uv + c2 * 0.5);
      if (e2 + 0.0025 < bestErr) {
        bestErr = e2;
        bestVel = c2;
      }
    }
    // Stage 3: Fine 1-texel lock
    vec2 center1 = bestVel;
    for (int i = 0; i < 4; i++) {
      vec2 c1 = center1 + D4[i] * uStep;
      float e1 = crossSad(uv - c1 * 0.5, uv + c1 * 0.5);
      if (e1 + 0.0015 < bestErr) {
        bestErr = e1;
        bestVel = c1;
      }
    }
  }

  float conf = 1.0 - smoothstep(0.032, 0.095, bestErr);
  vec2 enc = clamp(bestVel * 6.0 + 0.5, 0.0, 1.0);
  o = vec4(enc, conf, 1.0);
}`;

/** Spatial confidence-weighted smoother over `160x90` optical flow to prevent cel block tearing. */
const FLOW_SMOOTH_FS = `#version 300 es
precision mediump float;
in vec2 v;
out vec4 o;
uniform sampler2D uRawFlow;
uniform vec2 uStep;

void main() {
  vec2 uv = clamp(vec2(v.x, 1.0 - v.y), uStep, 1.0 - uStep);
  vec4 c = texture(uRawFlow, uv);
  vec4 l = texture(uRawFlow, uv - vec2(uStep.x, 0.0));
  vec4 r = texture(uRawFlow, uv + vec2(uStep.x, 0.0));
  vec4 u = texture(uRawFlow, uv - vec2(0.0, uStep.y));
  vec4 d = texture(uRawFlow, uv + vec2(0.0, uStep.y));

  float wC = 0.40 * (0.2 + c.b);
  float wL = 0.15 * (0.2 + l.b);
  float wR = 0.15 * (0.2 + r.b);
  float wU = 0.15 * (0.2 + u.b);
  float wD = 0.15 * (0.2 + d.b);
  float sumW = max(1e-4, wC + wL + wR + wU + wD);

  vec2 vel = (c.rg * wC + l.rg * wL + r.rg * wR + u.rg * wU + d.rg * wD) / sumW;
  float conf = (c.b * wC + l.b * wL + r.b * wR + u.b * wU + d.b * wD) / sumW;
  o = vec4(vel, conf, 1.0);
}`;

/** Occlusion-Resolved Sub-Frame Synthesizer + Anime4K/FSR RCAS + D3-Omni Adaptation. */
const SYNTH_FS = `#version 300 es
precision mediump float;
in vec2 v;
out vec4 o;
uniform sampler2D uPrev;
uniform sampler2D uCurr;
uniform sampler2D uFlow;
uniform vec2 uTexel;
uniform float uPhase;
uniform float uInterp;
uniform float uUpscale;
uniform float uNight;
uniform float uActionBoost;
uniform float uFlashGuard;

const vec3 LUMA = vec3(0.299, 0.587, 0.114);

vec3 sampleFrame(vec2 uv, vec2 velPrev, vec2 velCurr, float blendT, float divergence, out float ghostFreeT) {
  vec2 cUv = clamp(uv, 0.001, 0.999);
  if (blendT >= 0.995) {
    ghostFreeT = 1.0;
    return texture(uCurr, clamp(cUv + velCurr, 0.001, 0.999)).rgb;
  }
  if (blendT <= 0.005) {
    ghostFreeT = 0.0;
    return texture(uPrev, clamp(cUv + velPrev, 0.001, 0.999)).rgb;
  }
  vec3 a = texture(uPrev, clamp(cUv + velPrev, 0.001, 0.999)).rgb;
  vec3 b = texture(uCurr, clamp(cUv + velCurr, 0.001, 0.999)).rgb;
  float warpErr = length(a - b);
  // Anti-ghosting occlusion gate: whenever warped pixels disagree or flow diverges strongly,
  // snap cleanly toward the nearest crisp real keyframe instead of double-exposure 50/50 blending!
  float occ = smoothstep(0.08, 0.24, warpErr + divergence * 0.45);
  ghostFreeT = mix(blendT, step(0.5, blendT), occ);
  return mix(a, b, ghostFreeT);
}

void main() {
  float t = clamp(uPhase, 0.0, 1.0);
  vec2 velPrev = vec2(0.0);
  vec2 velCurr = vec2(0.0);
  float blendT = 1.0;
  float div = 0.0;
  float localSpeed = 0.0;

  if (uInterp > 0.01 && t < 0.995) {
    vec2 fUv = vec2(v.x, 1.0 - v.y);
    vec2 fStep = vec2(1.0 / 160.0, 1.0 / 90.0) * 1.5;
    vec4 fl = texture(uFlow, fUv);
    vec2 flL = texture(uFlow, clamp(fUv - vec2(fStep.x, 0.0), 0.002, 0.998)).rg;
    vec2 flR = texture(uFlow, clamp(fUv + vec2(fStep.x, 0.0), 0.002, 0.998)).rg;
    vec2 flU = texture(uFlow, clamp(fUv - vec2(0.0, fStep.y), 0.002, 0.998)).rg;
    vec2 flD = texture(uFlow, clamp(fUv + vec2(0.0, fStep.y), 0.002, 0.998)).rg;
    div = (length(flR - flL) + length(flD - flU)) * 0.85;

    vec2 vel = (fl.rg - 0.5) / 6.0;
    localSpeed = length(vel);
    float conf = fl.b * uInterp * (1.0 - smoothstep(0.18, 0.48, div));
    velPrev = -vel * t * conf;
    velCurr = vel * (1.0 - t) * conf;
    blendT = mix(step(0.5, t), t, conf);
  }

  float effectiveT = 1.0;
  vec3 mc = sampleFrame(v, velPrev, velCurr, blendT, div, effectiveT);
  bool useCurr = effectiveT >= 0.5;
  vec2 nBase = clamp(v + (useCurr ? velCurr : velPrev), 0.001, 0.999);

  float dynSharp = uUpscale * (1.0 + uActionBoost * clamp(localSpeed * 28.0, 0.0, 0.45));
  if (dynSharp > 0.02) {
    vec3 tc = useCurr ? texture(uCurr, clamp(nBase + vec2(0.0, -uTexel.y), 0.001, 0.999)).rgb : texture(uPrev, clamp(nBase + vec2(0.0, -uTexel.y), 0.001, 0.999)).rgb;
    vec3 bc = useCurr ? texture(uCurr, clamp(nBase + vec2(0.0,  uTexel.y), 0.001, 0.999)).rgb : texture(uPrev, clamp(nBase + vec2(0.0,  uTexel.y), 0.001, 0.999)).rgb;
    vec3 lc = useCurr ? texture(uCurr, clamp(nBase + vec2(-uTexel.x, 0.0), 0.001, 0.999)).rgb : texture(uPrev, clamp(nBase + vec2(-uTexel.x, 0.0), 0.001, 0.999)).rgb;
    vec3 rc = useCurr ? texture(uCurr, clamp(nBase + vec2( uTexel.x, 0.0), 0.001, 0.999)).rgb : texture(uPrev, clamp(nBase + vec2( uTexel.x, 0.0), 0.001, 0.999)).rgb;

    float lM = dot(mc, LUMA);
    float lT = dot(tc, LUMA);
    float lB = dot(bc, LUMA);
    float lL = dot(lc, LUMA);
    float lR = dot(rc, LUMA);

    vec3 lightest = mc;
    float maxL = lM;
    if (lT > maxL) { maxL = lT; lightest = tc; }
    if (lB > maxL) { maxL = lB; lightest = bc; }
    if (lL > maxL) { maxL = lL; lightest = lc; }
    if (lR > maxL) { maxL = lR; lightest = rc; }

    float grad = abs(lR - lL) + abs(lB - lT);
    vec3 pushed = mix(mc, lightest, clamp(grad * 0.40 * dynSharp, 0.0, 0.34));

    vec3 min4 = min(min(tc, bc), min(lc, rc));
    vec3 max4 = max(max(tc, bc), max(lc, rc));
    vec3 hitMin = min(min4, pushed) / max(4.0 * max4, vec3(1e-4));
    vec3 hitMax = (1.0 - max(max4, pushed)) / max(4.0 * min4 - 4.0, vec3(-4.0));
    vec3 lobe = max(-hitMin, hitMax);
    float w = max(-0.20, min(max(lobe.r, max(lobe.g, lobe.b)), 0.0)) * min(1.25, dynSharp);
    mc = clamp((w * (tc + bc + lc + rc) + pushed) / (4.0 * w + 1.0), 0.0, 1.0);
  }

  if (uFlashGuard > 0.01) {
    float luma = dot(mc, LUMA);
    float roll = max(0.0, luma - 0.72);
    mc = mix(mc, mc / (1.0 + roll * 1.45), clamp(uFlashGuard, 0.0, 1.0));
  }

  if (uNight > 0.5) {
    float lum = dot(mc, LUMA);
    mc = mix(vec3(lum), mc, 0.88);
    mc *= vec3(0.96, 0.92, 0.80);
  }

  o = vec4(mc, 1.0);
}`;

function compile(gl: WebGL2RenderingContext, type: number, src: string): WebGLShader | null {
  const s = gl.createShader(type);
  if (!s) return null;
  gl.shaderSource(s, src);
  gl.compileShader(s);
  if (!gl.getShaderParameter(s, gl.COMPILE_STATUS)) {
    gl.deleteShader(s);
    return null;
  }
  return s;
}

function link(gl: WebGL2RenderingContext, vsSrc: string, fsSrc: string): WebGLProgram | null {
  const vs = compile(gl, gl.VERTEX_SHADER, vsSrc);
  const fs = compile(gl, gl.FRAGMENT_SHADER, fsSrc);
  const p = gl.createProgram();
  if (!vs || !fs || !p) return null;
  gl.attachShader(p, vs);
  gl.attachShader(p, fs);
  gl.linkProgram(p);
  gl.deleteShader(vs);
  gl.deleteShader(fs);
  if (!gl.getProgramParameter(p, gl.LINK_STATUS)) {
    gl.deleteProgram(p);
    return null;
  }
  return p;
}

function makeLinearTex(gl: WebGL2RenderingContext): WebGLTexture | null {
  const t = gl.createTexture();
  if (!t) return null;
  gl.bindTexture(gl.TEXTURE_2D, t);
  gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_S, gl.CLAMP_TO_EDGE);
  gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_T, gl.CLAMP_TO_EDGE);
  gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MIN_FILTER, gl.LINEAR);
  gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MAG_FILTER, gl.LINEAR);
  return t;
}

export class SakugaRenderer {
  private prevTex: WebGLTexture;
  private currTex: WebGLTexture;
  private prevLuma: WebGLTexture;
  private currLuma: WebGLTexture;
  private allocW = 0;
  private allocH = 0;
  private hasPrev = false;

  private constructor(
    private readonly gl: WebGL2RenderingContext,
    private readonly lumaProg: WebGLProgram,
    private readonly flowProg: WebGLProgram,
    private readonly smoothProg: WebGLProgram,
    private readonly synthProg: WebGLProgram,
    private readonly fbo: WebGLFramebuffer,
    private readonly flowRawTex: WebGLTexture,
    private readonly flowTex: WebGLTexture,
    texA: WebGLTexture,
    texB: WebGLTexture,
    lumaA: WebGLTexture,
    lumaB: WebGLTexture,
    private readonly uFlowStep: WebGLUniformLocation | null,
    private readonly uSmoothStep: WebGLUniformLocation | null,
    private readonly uTexel: WebGLUniformLocation | null,
    private readonly uPhase: WebGLUniformLocation | null,
    private readonly uInterp: WebGLUniformLocation | null,
    private readonly uUpscale: WebGLUniformLocation | null,
    private readonly uNight: WebGLUniformLocation | null,
    private readonly uActionBoost: WebGLUniformLocation | null,
    private readonly uFlashGuard: WebGLUniformLocation | null,
  ) {
    this.prevTex = texA;
    this.currTex = texB;
    this.prevLuma = lumaA;
    this.currLuma = lumaB;
  }

  static create(canvas: HTMLCanvasElement): SakugaRenderer | null {
    let gl: WebGL2RenderingContext | null = null;
    try {
      gl = canvas.getContext("webgl2", {
        alpha: false,
        antialias: false,
        depth: false,
        stencil: false,
        desynchronized: true,
        powerPreference: "high-performance",
      }) as WebGL2RenderingContext | null;
    } catch {
      return null;
    }
    if (!gl) return null;

    const lumaProg = link(gl, VS, LUMA_FS);
    const flowProg = link(gl, VS, FLOW_FS);
    const smoothProg = link(gl, VS, FLOW_SMOOTH_FS);
    const synthProg = link(gl, VS, SYNTH_FS);
    const texA = makeLinearTex(gl);
    const texB = makeLinearTex(gl);
    const lumaA = makeLinearTex(gl);
    const lumaB = makeLinearTex(gl);
    const flowRawTex = makeLinearTex(gl);
    const flowTex = makeLinearTex(gl);
    const fbo = gl.createFramebuffer();
    const quad = gl.createBuffer();
    if (!lumaProg || !flowProg || !smoothProg || !synthProg || !texA || !texB || !lumaA || !lumaB || !flowRawTex || !flowTex || !fbo || !quad) {
      return null;
    }

    for (const lt of [lumaA, lumaB, flowRawTex, flowTex]) {
      gl.bindTexture(gl.TEXTURE_2D, lt);
      gl.texStorage2D(gl.TEXTURE_2D, 1, gl.RGBA8, FLOW_W, FLOW_H);
    }

    gl.bindBuffer(gl.ARRAY_BUFFER, quad);
    gl.bufferData(gl.ARRAY_BUFFER, new Float32Array([-1, -1, 1, -1, -1, 1, 1, 1]), gl.STATIC_DRAW);

    for (const prog of [lumaProg, flowProg, smoothProg, synthProg]) {
      gl.useProgram(prog);
      const loc = gl.getAttribLocation(prog, "p");
      gl.enableVertexAttribArray(loc);
      gl.vertexAttribPointer(loc, 2, gl.FLOAT, false, 0, 0);
    }

    gl.useProgram(lumaProg);
    gl.uniform1i(gl.getUniformLocation(lumaProg, "uSrc"), 0);

    gl.useProgram(flowProg);
    gl.uniform1i(gl.getUniformLocation(flowProg, "uPrevLuma"), 0);
    gl.uniform1i(gl.getUniformLocation(flowProg, "uCurrLuma"), 1);

    gl.useProgram(smoothProg);
    gl.uniform1i(gl.getUniformLocation(smoothProg, "uRawFlow"), 0);

    gl.useProgram(synthProg);
    gl.uniform1i(gl.getUniformLocation(synthProg, "uPrev"), 0);
    gl.uniform1i(gl.getUniformLocation(synthProg, "uCurr"), 1);
    gl.uniform1i(gl.getUniformLocation(synthProg, "uFlow"), 2);

    return new SakugaRenderer(
      gl,
      lumaProg,
      flowProg,
      smoothProg,
      synthProg,
      fbo,
      flowRawTex,
      flowTex,
      texA,
      texB,
      lumaA,
      lumaB,
      gl.getUniformLocation(flowProg, "uStep"),
      gl.getUniformLocation(smoothProg, "uStep"),
      gl.getUniformLocation(synthProg, "uTexel"),
      gl.getUniformLocation(synthProg, "uPhase"),
      gl.getUniformLocation(synthProg, "uInterp"),
      gl.getUniformLocation(synthProg, "uUpscale"),
      gl.getUniformLocation(synthProg, "uNight"),
      gl.getUniformLocation(synthProg, "uActionBoost"),
      gl.getUniformLocation(synthProg, "uFlashGuard"),
    );
  }

  private ensureVideoStorage(vw: number, vh: number): void {
    if (this.allocW === vw && this.allocH === vh) return;
    const { gl } = this;
    gl.deleteTexture(this.prevTex);
    gl.deleteTexture(this.currTex);
    const a = makeLinearTex(gl);
    const b = makeLinearTex(gl);
    if (!a || !b) return;
    gl.bindTexture(gl.TEXTURE_2D, a);
    gl.texStorage2D(gl.TEXTURE_2D, 1, gl.RGBA8, vw, vh);
    gl.bindTexture(gl.TEXTURE_2D, b);
    gl.texStorage2D(gl.TEXTURE_2D, 1, gl.RGBA8, vw, vh);
    this.prevTex = a;
    this.currTex = b;
    this.allocW = vw;
    this.allocH = vh;
    this.hasPrev = false;
  }

  /** Uploads a newly drawn keyframe via `texSubImage2D` and computes 3-stage + smoothed `160×90` optical flow. */
  pushVideoFrame(source: HTMLVideoElement, vw: number, vh: number, computeFlow: boolean): void {
    if (vw < 4 || vh < 4) return;
    this.ensureVideoStorage(vw, vh);
    const { gl } = this;

    const tmpT = this.prevTex;
    this.prevTex = this.currTex;
    this.currTex = tmpT;
    const tmpL = this.prevLuma;
    this.prevLuma = this.currLuma;
    this.currLuma = tmpL;

    gl.activeTexture(gl.TEXTURE0);
    gl.bindTexture(gl.TEXTURE_2D, this.currTex);
    gl.texSubImage2D(gl.TEXTURE_2D, 0, 0, 0, gl.RGBA, gl.UNSIGNED_BYTE, source);

    gl.bindFramebuffer(gl.FRAMEBUFFER, this.fbo);
    gl.viewport(0, 0, FLOW_W, FLOW_H);
    if (computeFlow) {
      gl.framebufferTexture2D(gl.FRAMEBUFFER, gl.COLOR_ATTACHMENT0, gl.TEXTURE_2D, this.currLuma, 0);
      gl.useProgram(this.lumaProg);
      gl.drawArrays(gl.TRIANGLE_STRIP, 0, 4);
    }

    if (!this.hasPrev) {
      gl.bindTexture(gl.TEXTURE_2D, this.prevTex);
      gl.texSubImage2D(gl.TEXTURE_2D, 0, 0, 0, gl.RGBA, gl.UNSIGNED_BYTE, source);
      if (computeFlow) {
        gl.framebufferTexture2D(gl.FRAMEBUFFER, gl.COLOR_ATTACHMENT0, gl.TEXTURE_2D, this.prevLuma, 0);
        gl.useProgram(this.lumaProg);
        gl.drawArrays(gl.TRIANGLE_STRIP, 0, 4);
      }
      this.hasPrev = true;
    }

    if (computeFlow) {
      // Pass 1: 3-stage multi-scale motion search -> flowRawTex
      gl.framebufferTexture2D(gl.FRAMEBUFFER, gl.COLOR_ATTACHMENT0, gl.TEXTURE_2D, this.flowRawTex, 0);
      gl.useProgram(this.flowProg);
      gl.activeTexture(gl.TEXTURE0);
      gl.bindTexture(gl.TEXTURE_2D, this.prevLuma);
      gl.activeTexture(gl.TEXTURE1);
      gl.bindTexture(gl.TEXTURE_2D, this.currLuma);
      gl.uniform2f(this.uFlowStep, 1 / FLOW_W, 1 / FLOW_H);
      gl.drawArrays(gl.TRIANGLE_STRIP, 0, 4);

      // Pass 2: Confidence-weighted spatial smooth -> flowTex (prevents block tearing across cel fills)
      gl.framebufferTexture2D(gl.FRAMEBUFFER, gl.COLOR_ATTACHMENT0, gl.TEXTURE_2D, this.flowTex, 0);
      gl.useProgram(this.smoothProg);
      gl.activeTexture(gl.TEXTURE0);
      gl.bindTexture(gl.TEXTURE_2D, this.flowRawTex);
      gl.uniform2f(this.uSmoothStep, 1 / FLOW_W, 1 / FLOW_H);
      gl.drawArrays(gl.TRIANGLE_STRIP, 0, 4);
    }
    gl.bindFramebuffer(gl.FRAMEBUFFER, null);
  }

  /** Renders an anti-ghosting sub-frame with Anime4K/FSR & D3-Omni adaptation. */
  renderSubFrame(
    vw: number,
    vh: number,
    outW: number,
    outH: number,
    phase: number,
    cfg: SakugaSettings,
    night: boolean,
    actionBoost = 0,
    flashGuard = 0,
  ): void {
    if (!this.hasPrev || vw < 4 || vh < 4) return;
    const { gl } = this;
    const c = gl.canvas as HTMLCanvasElement;
    if (c.width !== outW || c.height !== outH) {
      c.width = outW;
      c.height = outH;
    }

    gl.bindFramebuffer(gl.FRAMEBUFFER, null);
    gl.viewport(0, 0, outW, outH);
    gl.useProgram(this.synthProg);
    gl.activeTexture(gl.TEXTURE0);
    gl.bindTexture(gl.TEXTURE_2D, this.prevTex);
    gl.activeTexture(gl.TEXTURE1);
    gl.bindTexture(gl.TEXTURE_2D, this.currTex);
    gl.activeTexture(gl.TEXTURE2);
    gl.bindTexture(gl.TEXTURE_2D, this.flowTex);

    gl.uniform2f(this.uTexel, 1 / vw, 1 / vh);
    gl.uniform1f(this.uPhase, phase);
    gl.uniform1f(this.uInterp, cfg.enabled ? cfg.interpolation : 0);
    gl.uniform1f(this.uUpscale, cfg.enabled ? cfg.upscale : 0);
    gl.uniform1f(this.uNight, night ? 1 : 0);
    gl.uniform1f(this.uActionBoost, actionBoost);
    gl.uniform1f(this.uFlashGuard, flashGuard);
    gl.drawArrays(gl.TRIANGLE_STRIP, 0, 4);
  }

  hasFrames(): boolean {
    return this.hasPrev;
  }

  reset(): void {
    this.hasPrev = false;
  }
}

type RvfcVideo = HTMLVideoElement & {
  requestVideoFrameCallback?: (cb: (now: number, meta?: { mediaTime?: number }) => void) => number;
  cancelVideoFrameCallback?: (id: number) => void;
};

interface ProbeSample {
  changed: boolean;
  motionEnergy: number;
  luma: number;
  ambientRgb: string | null;
}

/**
 * React hook driving the GPU Sakuga Engine + D3-Omni Smart Features on `<canvas className="p-sakuga">`.
 */
export function useSakugaEngine(
  video: HTMLVideoElement | null,
  outCanvas: HTMLCanvasElement | null,
  sakuga: SakugaSettings,
  playing: boolean,
  night = false,
  d3Smart: D3SmartSettings = DEFAULT_D3_SMART,
  onAmbientGlow?: (rgbCss: string | null) => void,
): boolean {
  const [unsupported, setUnsupported] = useState(false);
  const active =
    sakuga.enabled &&
    !unsupported &&
    !!video &&
    !!outCanvas &&
    (sakuga.interpolation > 0.01 || sakuga.upscale > 0.01);

  useEffect(() => {
    if (!active || !video || !outCanvas) {
      onAmbientGlow?.(null);
      return;
    }
    const renderer = SakugaRenderer.create(outCanvas);
    if (!renderer) {
      setUnsupported(true);
      return;
    }

    const probeCanvas = typeof document !== "undefined" ? document.createElement("canvas") : null;
    if (probeCanvas) {
      probeCanvas.width = PROBE_W;
      probeCanvas.height = PROBE_H;
    }
    let probeCtx: CanvasRenderingContext2D | null = null;
    try {
      probeCtx = probeCanvas?.getContext("2d", { willReadFrequently: true }) ?? null;
    } catch {
      probeCtx = null;
    }
    let prevProbeBytes: Uint8ClampedArray | null = null;

    const v = video as RvfcVideo;
    let alive = true;
    let rvfcId = 0;
    let rafId = 0;
    let lastDrawAt = performance.now();
    let lastMediaTime = -1;
    let drawingInterval = 83.33; // Default anime on-2s cadence (12 drawings/s)
    let lastRenderedPhase = -1;
    let containerW = outCanvas.clientWidth || 1280;
    let actionLevel = 0;
    let flashLevel = 0;
    let prevAvgLuma = 0.35;
    let lastGlowAt = 0;

    const ro =
      typeof ResizeObserver !== "undefined"
        ? new ResizeObserver(([entry]) => {
            if (entry) containerW = Math.max(320, entry.contentRect.width);
          })
        : null;
    ro?.observe(outCanvas);

    const computeOutSize = (vw: number, vh: number): [number, number] => {
      const dpr = Math.min(window.devicePixelRatio || 1, 1.5);
      const targetW = Math.min(2560, Math.max(vw, Math.round(containerW * dpr)));
      const scale = Math.min(targetW / vw, 1440 / vh);
      return [Math.max(2, Math.round(vw * scale)), Math.max(2, Math.round(vh * scale))];
    };

    const analyzeProbe = (now: number): ProbeSample => {
      if (!probeCtx) {
        return { changed: true, motionEnergy: 0, luma: 0.4, ambientRgb: null };
      }
      try {
        probeCtx.drawImage(video, 0, 0, PROBE_W, PROBE_H);
        const data = probeCtx.getImageData(0, 0, PROBE_W, PROBE_H).data;
        const pxCount = PROBE_W * PROBE_H;
        let diffSum = 0;
        let lumSum = 0;
        let rSum = 0;
        let gSum = 0;
        let bSum = 0;
        let cCount = 0;

        for (let i = 0; i < data.length; i += 4) {
          const r = data[i] ?? 0;
          const g = data[i + 1] ?? 0;
          const b = data[i + 2] ?? 0;
          lumSum += (0.299 * r + 0.587 * g + 0.114 * b) / 255;
          if (r + g + b > 36) {
            rSum += r;
            gSum += g;
            bSum += b;
            cCount++;
          }
          if (prevProbeBytes) {
            diffSum +=
              (Math.abs(r - (prevProbeBytes[i] ?? 0)) +
                Math.abs(g - (prevProbeBytes[i + 1] ?? 0)) +
                Math.abs(b - (prevProbeBytes[i + 2] ?? 0))) /
              765;
          }
        }

        const meanDiff = prevProbeBytes ? diffSum / pxCount : 1;
        const changed = !renderer.hasFrames() || meanDiff >= 0.0045;
        if (changed) {
          if (!prevProbeBytes) {
            prevProbeBytes = new Uint8ClampedArray(data);
          } else {
            prevProbeBytes.set(data);
          }
        }

        let ambientRgb: string | null = null;
        if (d3Smart.ambilight && cCount > 8 && now - lastGlowAt > 220) {
          lastGlowAt = now;
          const ar = Math.round(rSum / cCount);
          const ag = Math.round(gSum / cCount);
          const ab = Math.round(bSum / cCount);
          ambientRgb = `rgb(${ar}, ${ag}, ${ab})`;
        }

        return {
          changed,
          motionEnergy: Math.min(1, meanDiff * 14),
          luma: lumSum / pxCount,
          ambientRgb,
        };
      } catch {
        return { changed: true, motionEnergy: 0, luma: 0.4, ambientRgb: null };
      }
    };

    const wantFlow = (): boolean => sakuga.enabled && sakuga.interpolation > 0.02;

    const pushCurrentVideoFrame = (now: number, mediaTime?: number): boolean => {
      const vw = video.videoWidth;
      const vh = video.videoHeight;
      if (vw <= 0 || vh <= 0 || video.readyState < 2) return false;
      const mt = mediaTime ?? video.currentTime;
      if (renderer.hasFrames() && Math.abs(mt - lastMediaTime) < 0.004) {
        return false;
      }
      const probe = analyzeProbe(now);
      if (probe.ambientRgb && onAmbientGlow) {
        onAmbientGlow(probe.ambientRgb);
      }

      if (d3Smart.actionBoost) {
        actionLevel = actionLevel * 0.65 + probe.motionEnergy * 0.35;
      } else {
        actionLevel = 0;
      }

      if (d3Smart.flashGuard) {
        const spike = probe.luma > 0.78 || probe.luma - prevAvgLuma > 0.28;
        flashLevel = spike ? Math.min(1, Math.max(flashLevel, 0.72)) : flashLevel * 0.72;
        prevAvgLuma = probe.luma;
      } else {
        flashLevel = 0;
      }

      lastMediaTime = mt;
      if (!probe.changed && wantFlow()) {
        return false;
      }

      renderer.pushVideoFrame(video, vw, vh, wantFlow());
      lastRenderedPhase = -1;
      return true;
    };

    const drawPhase = (phase: number): void => {
      const vw = video.videoWidth;
      const vh = video.videoHeight;
      if (vw <= 0 || vh <= 0) return;
      const [outW, outH] = computeOutSize(vw, vh);
      renderer.renderSubFrame(
        vw,
        vh,
        outW,
        outH,
        phase,
        sakuga,
        night,
        d3Smart.actionBoost ? actionLevel : 0,
        d3Smart.flashGuard ? flashLevel : 0,
      );
      lastRenderedPhase = phase;
    };

    if (pushCurrentVideoFrame(performance.now())) {
      drawPhase(1);
    }

    const captureFrame = (now: number, meta?: { mediaTime?: number }): void => {
      if (!alive) return;
      if (pushCurrentVideoFrame(now, meta?.mediaTime)) {
        const dt = now - lastDrawAt;
        if (dt > 14 && dt < 160) {
          const clamped = Math.max(41.67, Math.min(135, dt));
          drawingInterval = drawingInterval * 0.72 + clamped * 0.28;
        }
        lastDrawAt = now;
        if (!wantFlow()) {
          drawPhase(1);
        }
      }
      if (v.requestVideoFrameCallback) {
        rvfcId = v.requestVideoFrameCallback(captureFrame);
      }
    };

    if (v.requestVideoFrameCallback) {
      rvfcId = v.requestVideoFrameCallback(captureFrame);
    }

    const displayLoop = (now: number): void => {
      if (!alive) return;
      if (video.videoWidth > 0 && video.videoHeight > 0 && video.readyState >= 2) {
        if (!renderer.hasFrames() || (!v.requestVideoFrameCallback && !video.paused && now - lastDrawAt >= 38)) {
          if (pushCurrentVideoFrame(now)) lastDrawAt = now;
        }
        if (wantFlow() || !v.requestVideoFrameCallback) {
          const phase = !video.paused && wantFlow() ? Math.min(1, Math.max(0, (now - lastDrawAt) / Math.max(24, drawingInterval))) : 1;
          if (Math.abs(phase - lastRenderedPhase) > 0.005) {
            drawPhase(phase);
          }
        }
      }
      if (!video.paused && (wantFlow() || !v.requestVideoFrameCallback)) {
        rafId = window.requestAnimationFrame(displayLoop);
      } else {
        rafId = 0;
      }
    };

    const startRaf = (): void => {
      if (!rafId && alive && (wantFlow() || !v.requestVideoFrameCallback || !renderer.hasFrames())) {
        rafId = window.requestAnimationFrame(displayLoop);
      }
    };
    startRaf();

    const onPlay = (): void => startRaf();
    const onPauseOrSeek = (): void => {
      lastMediaTime = -1;
      prevProbeBytes = null;
      renderer.reset();
      if (pushCurrentVideoFrame(performance.now())) {
        drawPhase(1);
      }
    };

    video.addEventListener("play", onPlay);
    video.addEventListener("pause", onPauseOrSeek);
    video.addEventListener("seeked", onPauseOrSeek);
    video.addEventListener("loadeddata", onPauseOrSeek);

    return () => {
      alive = false;
      ro?.disconnect();
      onAmbientGlow?.(null);
      video.removeEventListener("play", onPlay);
      video.removeEventListener("pause", onPauseOrSeek);
      video.removeEventListener("seeked", onPauseOrSeek);
      video.removeEventListener("loadeddata", onPauseOrSeek);
      if (rvfcId && v.cancelVideoFrameCallback) v.cancelVideoFrameCallback(rvfcId);
      if (rafId) window.cancelAnimationFrame(rafId);
    };
  }, [active, video, outCanvas, sakuga, d3Smart, night, onAmbientGlow]);

  void playing;
  return active;
}
