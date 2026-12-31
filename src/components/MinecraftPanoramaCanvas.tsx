import React, { useEffect, useRef } from "react";

interface MinecraftPanoramaCanvasProps {
  /** 6 data URLs for Minecraft's panorama_0.png .. panorama_5.png */
  faces: string[];
  className?: string;
}

const VERT_SRC = `
attribute vec2 aPos;
varying vec2 vUv;
void main() {
  vUv = aPos;
  gl_Position = vec4(aPos, 0.0, 1.0);
}
`;

const FRAG_SRC = `
precision mediump float;
varying vec2 vUv;
uniform samplerCube uCubeMap;
uniform float uAspect;
uniform float uYaw;
uniform float uPitch;

void main() {
  // Authentic Minecraft title-screen FOV (~85 deg vertical -> tan(42.5 deg) ~= 0.916)
  float tanHalfFov = 0.86;
  vec3 dir = normalize(vec3(vUv.x * uAspect * tanHalfFov, vUv.y * tanHalfFov, 1.0));

  // Pitch rotation around X
  float cp = cos(uPitch);
  float sp = sin(uPitch);
  vec3 pitched = vec3(
    dir.x,
    dir.y * cp + dir.z * sp,
    -dir.y * sp + dir.z * cp
  );

  // Yaw rotation around Y (360-degree continuous spin)
  float cy = cos(uYaw);
  float sy = sin(uYaw);
  vec3 worldDir = vec3(
    pitched.x * cy + pitched.z * sy,
    pitched.y,
    -pitched.x * sy + pitched.z * cy
  );

  vec4 col = textureCube(uCubeMap, worldDir);
  gl_FragColor = vec4(col.rgb, 1.0);
}
`;

function compileShader(gl: WebGLRenderingContext, type: number, src: string): WebGLShader | null {
  const shader = gl.createShader(type);
  if (!shader) return null;
  gl.shaderSource(shader, src);
  gl.compileShader(shader);
  if (!gl.getShaderParameter(shader, gl.COMPILE_STATUS)) {
    gl.deleteShader(shader);
    return null;
  }
  return shader;
}

/**
 * Renders Minecraft's authentic 360-degree title screen cubemap panorama in WebGL.
 * Isolated memoized leaf component: zero React re-renders during animation,
 * pauses when tab is hidden or prefers-reduced-motion is active.
 */
export const MinecraftPanoramaCanvas: React.FC<MinecraftPanoramaCanvasProps> = React.memo(
  ({ faces, className = "" }) => {
    const canvasRef = useRef<HTMLCanvasElement | null>(null);
    const mouseRef = useRef({ tx: 0, ty: 0, cx: 0, cy: 0 });

    useEffect(() => {
      const canvas = canvasRef.current;
      if (!canvas || faces.length !== 6) return;

      const gl =
        (canvas.getContext("webgl2", {
          alpha: false,
          antialias: true,
          powerPreference: "low-power",
        }) as WebGLRenderingContext | null) ||
        canvas.getContext("webgl", {
          alpha: false,
          antialias: true,
          powerPreference: "low-power",
        }) ||
        (canvas.getContext("experimental-webgl") as WebGLRenderingContext | null);
      if (!gl) return;

      const vert = compileShader(gl, gl.VERTEX_SHADER, VERT_SRC);
      const frag = compileShader(gl, gl.FRAGMENT_SHADER, FRAG_SRC);
      if (!vert || !frag) return;

      const program = gl.createProgram();
      if (!program) return;
      gl.attachShader(program, vert);
      gl.attachShader(program, frag);
      gl.linkProgram(program);
      if (!gl.getProgramParameter(program, gl.LINK_STATUS)) {
        gl.deleteProgram(program);
        return;
      }
      gl.useProgram(program);

      // Fullscreen quad
      const quadBuf = gl.createBuffer();
      gl.bindBuffer(gl.ARRAY_BUFFER, quadBuf);
      gl.bufferData(
        gl.ARRAY_BUFFER,
        new Float32Array([-1, -1, 1, -1, -1, 1, -1, 1, 1, -1, 1, 1]),
        gl.STATIC_DRAW
      );
      const aPos = gl.getAttribLocation(program, "aPos");
      gl.enableVertexAttribArray(aPos);
      gl.vertexAttribPointer(aPos, 2, gl.FLOAT, false, 0, 0);

      const uCubeMap = gl.getUniformLocation(program, "uCubeMap");
      const uAspect = gl.getUniformLocation(program, "uAspect");
      const uYaw = gl.getUniformLocation(program, "uYaw");
      const uPitch = gl.getUniformLocation(program, "uPitch");

      // Minecraft cubemap face mapping (UNPACK_FLIP_Y_WEBGL = false):
      // 0 = Front (+Z), 1 = Right (+X), 2 = Back (-Z), 3 = Left (-X), 4 = Top (+Y), 5 = Bottom (-Y)
      const faceTargets = [
        gl.TEXTURE_CUBE_MAP_POSITIVE_Z,
        gl.TEXTURE_CUBE_MAP_POSITIVE_X,
        gl.TEXTURE_CUBE_MAP_NEGATIVE_Z,
        gl.TEXTURE_CUBE_MAP_NEGATIVE_X,
        gl.TEXTURE_CUBE_MAP_POSITIVE_Y,
        gl.TEXTURE_CUBE_MAP_NEGATIVE_Y,
      ];

      const cubeTex = gl.createTexture();
      gl.activeTexture(gl.TEXTURE0);
      gl.bindTexture(gl.TEXTURE_CUBE_MAP, cubeTex);
      gl.pixelStorei(gl.UNPACK_FLIP_Y_WEBGL, 0);
      gl.texParameteri(gl.TEXTURE_CUBE_MAP, gl.TEXTURE_MIN_FILTER, gl.LINEAR);
      gl.texParameteri(gl.TEXTURE_CUBE_MAP, gl.TEXTURE_MAG_FILTER, gl.LINEAR);
      gl.texParameteri(gl.TEXTURE_CUBE_MAP, gl.TEXTURE_WRAP_S, gl.CLAMP_TO_EDGE);
      gl.texParameteri(gl.TEXTURE_CUBE_MAP, gl.TEXTURE_WRAP_T, gl.CLAMP_TO_EDGE);

      // Placeholder 1x1 dark pixels until PNGs decode
      const placeholder = new Uint8Array([12, 16, 22, 255]);
      for (const target of faceTargets) {
        gl.texImage2D(target, 0, gl.RGBA, 1, 1, 0, gl.RGBA, gl.UNSIGNED_BYTE, placeholder);
      }
      gl.uniform1i(uCubeMap, 0);

      let cancelled = false;
      let loadedCount = 0;

      const resize = () => {
        const dpr = Math.min(window.devicePixelRatio || 1, 2);
        const rect = canvas.getBoundingClientRect();
        const w = Math.max(320, Math.floor(rect.width * dpr));
        const h = Math.max(180, Math.floor(rect.height * dpr));
        if (canvas.width !== w || canvas.height !== h) {
          canvas.width = w;
          canvas.height = h;
          gl.viewport(0, 0, w, h);
        }
      };

      resize();
      const ro = new ResizeObserver(resize);
      ro.observe(canvas);

      const onMouseMove = (e: MouseEvent) => {
        const nx = (e.clientX / Math.max(1, window.innerWidth) - 0.5) * 2;
        const ny = (e.clientY / Math.max(1, window.innerHeight) - 0.5) * 2;
        mouseRef.current.tx = nx * 0.12;
        mouseRef.current.ty = -ny * 0.06;
      };
      window.addEventListener("mousemove", onMouseMove, { passive: true });

      const reducedMotion = window.matchMedia("(prefers-reduced-motion: reduce)").matches;
      let rafId = 0;
      let lastTime = performance.now();
      let spinAngle = 0;

      const drawFrame = (now: number) => {
        if (cancelled) return;
        const dt = Math.min(0.1, (now - lastTime) * 0.001);
        lastTime = now;

        if (!document.hidden) {
          if (!reducedMotion) {
            // Classic Minecraft panorama rotation speed (~3.6 deg/sec -> full 360 in ~100s)
            spinAngle += dt * 0.065;
          }
          const m = mouseRef.current;
          m.cx += (m.tx - m.cx) * 0.05;
          m.cy += (m.ty - m.cy) * 0.05;

          const aspect = canvas.width / Math.max(1, canvas.height);
          // Gentle vertical sine wave matching Minecraft's PanoramaRenderer + subtle mouse look
          const pitch =
            (reducedMotion ? -0.06 : Math.sin(spinAngle * 0.7) * 0.075 - 0.05) +
            (reducedMotion ? 0 : m.cy);
          const yaw = spinAngle + (reducedMotion ? 0 : m.cx);

          gl.uniform1f(uAspect, aspect);
          gl.uniform1f(uYaw, yaw);
          gl.uniform1f(uPitch, pitch);
          gl.drawArrays(gl.TRIANGLES, 0, 6);
        }

        if (!reducedMotion || loadedCount < 6) {
          rafId = requestAnimationFrame(drawFrame);
        }
      };

      const decoded: (HTMLImageElement | null)[] = [null, null, null, null, null, null];
      faces.forEach((src, i) => {
        const img = new Image();
        img.onload = () => {
          if (cancelled) return;
          decoded[i] = img;
          loadedCount += 1;
          // Upload all 6 cubemap faces atomically so dimensions always match
          if (loadedCount === 6) {
            gl.bindTexture(gl.TEXTURE_CUBE_MAP, cubeTex);
            gl.pixelStorei(gl.UNPACK_FLIP_Y_WEBGL, 0);
            for (let f = 0; f < 6; f++) {
              const faceImg = decoded[f];
              if (faceImg) {
                gl.texImage2D(faceTargets[f], 0, gl.RGBA, gl.RGBA, gl.UNSIGNED_BYTE, faceImg);
              }
            }
            if (reducedMotion) {
              drawFrame(performance.now());
            }
          }
        };
        img.src = src;
      });

      rafId = requestAnimationFrame(drawFrame);

      return () => {
        cancelled = true;
        cancelAnimationFrame(rafId);
        ro.disconnect();
        window.removeEventListener("mousemove", onMouseMove);
        gl.deleteTexture(cubeTex);
        gl.deleteBuffer(quadBuf);
        gl.deleteProgram(program);
        gl.deleteShader(vert);
        gl.deleteShader(frag);
      };
    }, [faces]);

    return (
      <div className={`relative w-full h-full overflow-hidden pointer-events-none ${className}`}>
        <canvas ref={canvasRef} className="block w-full h-full" aria-hidden="true" />
        {/* Soft Minecraft-style readability vignette + bottom blend into dark cockpit */}
        <div
          className="absolute inset-0"
          style={{
            background:
              "linear-gradient(90deg, rgba(9,11,15,0.68) 0%, rgba(9,11,15,0.18) 44%, rgba(9,11,15,0.05) 100%), linear-gradient(180deg, rgba(9,11,15,0.22) 0%, rgba(9,11,15,0) 35%, rgba(9,11,15,0.84) 100%)",
          }}
        />
      </div>
    );
  }
);

MinecraftPanoramaCanvas.displayName = "MinecraftPanoramaCanvas";
