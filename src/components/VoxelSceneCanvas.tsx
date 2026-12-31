import React, { useEffect, useRef } from "react";

export type BiomeTheme = "overworld" | "cavern" | "skylands";

interface VoxelSceneCanvasProps {
  theme: BiomeTheme;
  className?: string;
}

interface Particle {
  x: number;
  y: number;
  vx: number;
  vy: number;
  size: number;
  phase: number;
  hue: string;
}

/**
 * High-craft animated stylized voxel diorama canvas.
 * Isolated leaf component: runs on requestAnimationFrame, pauses when hidden or under reduced-motion,
 * tracks mouse parallax via ref with zero React re-renders.
 */
export const VoxelSceneCanvas: React.FC<VoxelSceneCanvasProps> = React.memo(
  ({ theme, className = "" }) => {
    const canvasRef = useRef<HTMLCanvasElement | null>(null);
    const mouseRef = useRef({ tx: 0, ty: 0, cx: 0, cy: 0 });

    useEffect(() => {
      const canvas = canvasRef.current;
      if (!canvas) return;
      const ctx = canvas.getContext("2d");
      if (!ctx) return;

      const reducedMotion = window.matchMedia("(prefers-reduced-motion: reduce)").matches;
      let rafId = 0;
      let width = 0;
      let height = 0;

      const resize = () => {
        const dpr = Math.min(window.devicePixelRatio || 1, 2);
        const rect = canvas.getBoundingClientRect();
        width = Math.max(320, Math.floor(rect.width));
        height = Math.max(180, Math.floor(rect.height));
        canvas.width = Math.floor(width * dpr);
        canvas.height = Math.floor(height * dpr);
        ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
      };

      resize();
      const ro = new ResizeObserver(resize);
      ro.observe(canvas);

      const onMouseMove = (e: MouseEvent) => {
        const nx = (e.clientX / Math.max(1, window.innerWidth) - 0.5) * 2;
        const ny = (e.clientY / Math.max(1, window.innerHeight) - 0.5) * 2;
        mouseRef.current.tx = nx * 16;
        mouseRef.current.ty = ny * 8;
      };
      window.addEventListener("mousemove", onMouseMove, { passive: true });

      // Deterministic star & particle seeds
      const stars = Array.from({ length: 42 }, (_, i) => ({
        x: ((i * 197.3) % 100) / 100,
        y: ((i * 73.7) % 58) / 100,
        size: (i % 3 === 0 ? 2 : 1.3),
        phase: i * 1.13,
      }));

      const particles: Particle[] = Array.from({ length: 28 }, (_, i) => ({
        x: ((i * 131.1) % 100) / 100,
        y: ((i * 89.3) % 100) / 100,
        vx: ((i % 5) - 2) * 0.00008,
        vy: -0.00014 - (i % 4) * 0.00005,
        size: 2 + (i % 3),
        phase: i * 0.7,
        hue:
          theme === "overworld"
            ? i % 3 === 0
              ? "#FBBF24"
              : "#34D399"
            : theme === "cavern"
              ? i % 2 === 0
                ? "#2DD4BF"
                : "#10B981"
              : i % 2 === 0
                ? "#F59E0B"
                : "#38BDF8",
      }));

      const drawVoxelBlock = (
        x: number,
        y: number,
        w: number,
        h: number,
        topColor: string,
        leftColor: string,
        rightColor: string
      ) => {
        const hw = w / 2;
        const hh = w * 0.28;
        // Top diamond
        ctx.fillStyle = topColor;
        ctx.beginPath();
        ctx.moveTo(x, y - hh);
        ctx.lineTo(x + hw, y);
        ctx.lineTo(x, y + hh);
        ctx.lineTo(x - hw, y);
        ctx.closePath();
        ctx.fill();
        // Left face
        ctx.fillStyle = leftColor;
        ctx.beginPath();
        ctx.moveTo(x - hw, y);
        ctx.lineTo(x, y + hh);
        ctx.lineTo(x, y + hh + h);
        ctx.lineTo(x - hw, y + h);
        ctx.closePath();
        ctx.fill();
        // Right face
        ctx.fillStyle = rightColor;
        ctx.beginPath();
        ctx.moveTo(x + hw, y);
        ctx.lineTo(x, y + hh);
        ctx.lineTo(x, y + hh + h);
        ctx.lineTo(x + hw, y + h);
        ctx.closePath();
        ctx.fill();
      };

      const drawSteppedRidge = (
        yBase: number,
        stepW: number,
        heights: number[],
        fill: string,
        highlight: string,
        offsetX: number
      ) => {
        ctx.fillStyle = fill;
        ctx.beginPath();
        ctx.moveTo(-40, height + 20);
        for (let i = 0; i < heights.length; i++) {
          const sx = i * stepW + offsetX;
          const sy = yBase - heights[i];
          ctx.lineTo(sx, sy);
          ctx.lineTo(sx + stepW, sy);
        }
        ctx.lineTo(width + 60, height + 20);
        ctx.closePath();
        ctx.fill();

        // Crisp top-edge pixel snow/moss highlight
        ctx.fillStyle = highlight;
        for (let i = 0; i < heights.length; i++) {
          const sx = i * stepW + offsetX;
          const sy = yBase - heights[i];
          ctx.fillRect(sx, sy, stepW, 3);
        }
      };

      const render = (t: number) => {
        if (document.hidden) {
          rafId = requestAnimationFrame(render);
          return;
        }

        const time = reducedMotion ? 0 : t * 0.001;
        const m = mouseRef.current;
        m.cx += (m.tx - m.cx) * 0.06;
        m.cy += (m.ty - m.cy) * 0.06;
        const px = reducedMotion ? 0 : m.cx;
        const py = reducedMotion ? 0 : m.cy;

        // 1. Sky / Cave Atmosphere Gradient
        const sky = ctx.createLinearGradient(0, 0, width, height);
        if (theme === "overworld") {
          sky.addColorStop(0, "#0A0E16");
          sky.addColorStop(0.55, "#0D1A22");
          sky.addColorStop(1, "#112824");
        } else if (theme === "cavern") {
          sky.addColorStop(0, "#090C11");
          sky.addColorStop(0.5, "#0B171D");
          sky.addColorStop(1, "#0D2424");
        } else {
          sky.addColorStop(0, "#0B0E17");
          sky.addColorStop(0.55, "#151A28");
          sky.addColorStop(1, "#2A1F1A");
        }
        ctx.fillStyle = sky;
        ctx.fillRect(0, 0, width, height);

        // 2. Soft Atmospheric Glow Orb (Moon / Skylight / Sun Rim)
        const orbX = width * 0.78 - px * 0.4;
        const orbY = height * (theme === "skylands" ? 0.34 : 0.24) - py * 0.4;
        const orbGrad = ctx.createRadialGradient(orbX, orbY, 8, orbX, orbY, width * 0.34);
        if (theme === "overworld") {
          orbGrad.addColorStop(0, "rgba(52, 211, 153, 0.22)");
          orbGrad.addColorStop(0.45, "rgba(16, 185, 129, 0.08)");
          orbGrad.addColorStop(1, "rgba(16, 185, 129, 0)");
        } else if (theme === "cavern") {
          orbGrad.addColorStop(0, "rgba(45, 212, 191, 0.24)");
          orbGrad.addColorStop(0.45, "rgba(16, 185, 129, 0.09)");
          orbGrad.addColorStop(1, "rgba(16, 185, 129, 0)");
        } else {
          orbGrad.addColorStop(0, "rgba(251, 191, 36, 0.24)");
          orbGrad.addColorStop(0.45, "rgba(245, 158, 11, 0.09)");
          orbGrad.addColorStop(1, "rgba(245, 158, 11, 0)");
        }
        ctx.fillStyle = orbGrad;
        ctx.fillRect(0, 0, width, height);

        // 3. Pixel Moon / Stars (Overworld & Skylands)
        if (theme !== "cavern") {
          for (const s of stars) {
            const alpha = 0.25 + 0.45 * (0.5 + 0.5 * Math.sin(time * 1.4 + s.phase));
            ctx.fillStyle = `rgba(226, 232, 240, ${alpha.toFixed(2)})`;
            ctx.fillRect(
              Math.floor(s.x * width - px * 0.2),
              Math.floor(s.y * height - py * 0.2),
              s.size,
              s.size
            );
          }
          // Blocky square Minecraft moon
          const mx = Math.floor(orbX - 18);
          const my = Math.floor(orbY - 18);
          ctx.fillStyle = theme === "skylands" ? "rgba(254, 243, 199, 0.85)" : "rgba(226, 248, 240, 0.82)";
          ctx.fillRect(mx, my, 30, 30);
          ctx.fillStyle = "rgba(15, 23, 42, 0.14)";
          ctx.fillRect(mx + 6, my + 6, 8, 8);
          ctx.fillRect(mx + 18, my + 16, 6, 6);
        }

        // 4. Aurora ribbons for Overworld
        if (theme === "overworld") {
          ctx.save();
          ctx.globalAlpha = 0.14;
          for (let r = 0; r < 3; r++) {
            const grad = ctx.createLinearGradient(width * 0.35, 0, width, height * 0.55);
            grad.addColorStop(0, "rgba(16,185,129,0)");
            grad.addColorStop(0.5, r === 1 ? "#34D399" : "#10B981");
            grad.addColorStop(1, "rgba(16,185,129,0)");
            ctx.strokeStyle = grad;
            ctx.lineWidth = 24 - r * 5;
            ctx.beginPath();
            for (let x = width * 0.3; x <= width + 20; x += 24) {
              const wave =
                Math.sin(x * 0.008 + time * 0.55 + r * 1.4) * 18 +
                Math.cos(x * 0.004 - time * 0.3) * 12;
              const y = height * 0.22 + r * 22 + wave - py * 0.3;
              if (x === width * 0.3) ctx.moveTo(x, y);
              else ctx.lineTo(x, y);
            }
            ctx.stroke();
          }
          ctx.restore();
        }

        // 5. Biome-specific Voxel Terrain & Diorama Focal Pieces (Concentrated on Right Half!)
        if (theme === "overworld") {
          // Far stepped voxel mountains
          drawSteppedRidge(
            height * 0.86 - py * 0.35,
            26,
            [20, 32, 24, 48, 66, 52, 34, 58, 92, 118, 102, 74, 86, 134, 152, 128, 94, 112, 80, 62, 95, 124, 144, 110, 78, 96, 118, 84, 60, 72, 90, 108, 96, 70, 50, 44],
            "#101C22",
            "rgba(52, 211, 153, 0.14)",
            -20 - px * 0.45
          );
          // Mid voxel ridge
          drawSteppedRidge(
            height * 0.94 - py * 0.6,
            22,
            [12, 18, 10, 26, 36, 22, 18, 42, 62, 54, 38, 48, 72, 88, 76, 52, 44, 66, 82, 96, 78, 56, 42, 58, 74, 64, 46, 36, 52, 68, 80, 62, 48, 34, 28, 22, 36, 48, 40, 24],
            "#0D161B",
            "rgba(16, 185, 129, 0.22)",
            -16 - px * 0.75
          );

          // Isometric Voxel Island + Cozy Lantern Cabin on the right side
          const cx = width * 0.77 - px * 1.1;
          const cy = height * 0.64 - py * 0.9;
          // Water shimmer strips below
          for (let w = 0; w < 5; w++) {
            const wy = height * 0.84 + w * 9 - py * 0.5;
            const shift = Math.sin(time * 1.5 + w) * 8;
            ctx.fillStyle = `rgba(52, 211, 153, ${0.1 - w * 0.015})`;
            ctx.fillRect(cx - 80 + shift + w * 14, wy, 120 - w * 14, 2);
          }
          // Stacked voxel terrace blocks
          drawVoxelBlock(cx - 42, cy + 28, 48, 24, "#1E4D3B", "#14332A", "#0E251F");
          drawVoxelBlock(cx + 42, cy + 28, 48, 24, "#1A4535", "#122F26", "#0D221C");
          drawVoxelBlock(cx, cy + 12, 64, 32, "#245C46", "#183D31", "#102B23");
          // Cabin walls & roof
          drawVoxelBlock(cx + 4, cy - 12, 36, 20, "#3F2E23", "#2E2119", "#231912");
          drawVoxelBlock(cx + 4, cy - 28, 42, 8, "#4B3629", "#36261D", "#281C15");
          // Warm glowing cabin window
          ctx.fillStyle = "#FBBF24";
          ctx.fillRect(cx - 8, cy - 6, 7, 7);
          const winGlow = ctx.createRadialGradient(cx - 4, cy - 3, 2, cx - 4, cy - 3, 38);
          winGlow.addColorStop(0, "rgba(251, 191, 36, 0.45)");
          winGlow.addColorStop(1, "rgba(251, 191, 36, 0)");
          ctx.fillStyle = winGlow;
          ctx.fillRect(cx - 42, cy - 40, 76, 76);

          // Voxel spruce tree beside cabin
          drawVoxelBlock(cx - 34, cy - 4, 10, 18, "#4A3527", "#36261C", "#291C14");
          drawVoxelBlock(cx - 34, cy - 20, 28, 12, "#10B981", "#059669", "#047857");
          drawVoxelBlock(cx - 34, cy - 34, 20, 10, "#34D399", "#10B981", "#059669");
          drawVoxelBlock(cx - 34, cy - 44, 12, 8, "#6EE7B7", "#34D399", "#10B981");
        } else if (theme === "cavern") {
          // Basalt stalactite ceiling silhouettes
          ctx.fillStyle = "#080B10";
          for (let i = 0; i < 24; i++) {
            const x = i * (width / 20) - px * 0.6;
            const h = 18 + ((i * 37) % 52);
            ctx.fillRect(x, 0, 22, h);
            ctx.fillRect(x + 5, h, 12, 16);
          }
          // Glowing hanging vines on right half
          for (let v = 0; v < 7; v++) {
            const vx = width * (0.52 + v * 0.075) - px * 0.9;
            const vlen = 54 + ((v * 29) % 70);
            ctx.fillStyle = "rgba(16, 185, 129, 0.35)";
            ctx.fillRect(vx, 0, 3, vlen);
            const pulse = 0.65 + 0.35 * Math.sin(time * 2.2 + v * 1.3);
            ctx.fillStyle = `rgba(52, 211, 153, ${pulse.toFixed(2)})`;
            ctx.fillRect(vx - 2, vlen - 4, 7, 7);
            const g = ctx.createRadialGradient(vx + 1, vlen, 1, vx + 1, vlen, 26);
            g.addColorStop(0, `rgba(45, 212, 191, ${(0.35 * pulse).toFixed(2)})`);
            g.addColorStop(1, "rgba(45, 212, 191, 0)");
            ctx.fillStyle = g;
            ctx.fillRect(vx - 25, vlen - 25, 52, 52);
          }
          // Crystalline voxel cluster bottom right
          const cx = width * 0.78 - px * 1.1;
          const cy = height * 0.74 - py * 0.8;
          drawVoxelBlock(cx - 38, cy + 16, 48, 28, "#16202A", "#101820", "#0B1117");
          drawVoxelBlock(cx + 26, cy + 10, 52, 32, "#1A2733", "#121D26", "#0D151C");
          drawVoxelBlock(cx - 6, cy - 6, 32, 34, "#2DD4BF", "#14B8A6", "#0F766E");
          drawVoxelBlock(cx + 24, cy - 18, 22, 28, "#5EEAD4", "#2DD4BF", "#0D9488");
        } else {
          // Skylands floating islands with gentle bobbing
          const bob1 = Math.sin(time * 1.1) * 5;
          const bob2 = Math.cos(time * 0.9 + 1.2) * 6;
          const ix1 = width * 0.76 - px * 1.15;
          const iy1 = height * 0.56 - py * 0.9 + bob1;
          const ix2 = width * 0.6 - px * 0.75;
          const iy2 = height * 0.42 - py * 0.6 + bob2;

          // Far floating island
          drawVoxelBlock(ix2, iy2 + 12, 34, 16, "#334155", "#1E293B", "#0F172A");
          drawVoxelBlock(ix2, iy2, 46, 12, "#2B6CB0", "#1E3A5F", "#152943");
          drawVoxelBlock(ix2, iy2 - 4, 46, 5, "#10B981", "#059669", "#047857");

          // Main floating sky ruin island
          // Waterfall ribbon
          ctx.fillStyle = "rgba(56, 189, 248, 0.22)";
          ctx.fillRect(ix1 + 14, iy1 + 14, 10, height - iy1);
          drawVoxelBlock(ix1, iy1 + 26, 38, 22, "#475569", "#334155", "#1E293B");
          drawVoxelBlock(ix1 - 24, iy1 + 10, 54, 18, "#22543D", "#1A4030", "#112B20");
          drawVoxelBlock(ix1 + 22, iy1 + 10, 54, 18, "#276749", "#1C4D37", "#133626");
          drawVoxelBlock(ix1, iy1, 68, 14, "#34D399", "#10B981", "#059669");
          // Ancient archway pillars
          drawVoxelBlock(ix1 - 18, iy1 - 24, 14, 24, "#94A3B8", "#64748B", "#475569");
          drawVoxelBlock(ix1 + 18, iy1 - 24, 14, 24, "#94A3B8", "#64748B", "#475569");
          drawVoxelBlock(ix1, iy1 - 36, 52, 10, "#CBD5E1", "#94A3B8", "#64748B");
        }

        // 6. Floating Atmospheric Particles (Fireflies / Spores / Embers)
        for (const pt of particles) {
          if (!reducedMotion) {
            pt.x += pt.vx;
            pt.y += pt.vy;
            if (pt.y < -0.05) {
              pt.y = 1.05;
              pt.x = (pt.x + 0.37) % 1;
            }
            if (pt.x < -0.05) pt.x = 1.05;
            if (pt.x > 1.05) pt.x = -0.05;
          }
          const alpha = 0.25 + 0.65 * (0.5 + 0.5 * Math.sin(time * 2.4 + pt.phase));
          const sx = pt.x * width - px * 1.3;
          const sy = pt.y * height - py * 1.1;
          ctx.save();
          ctx.globalAlpha = alpha;
          ctx.fillStyle = pt.hue;
          ctx.fillRect(Math.floor(sx), Math.floor(sy), pt.size, pt.size);
          ctx.restore();
        }

        // 7. Directional Scrim for Crisp Left-Aligned Typography Readability
        const leftScrim = ctx.createLinearGradient(0, 0, width * 0.72, 0);
        leftScrim.addColorStop(0, "rgba(9, 11, 15, 0.94)");
        leftScrim.addColorStop(0.55, "rgba(9, 11, 15, 0.64)");
        leftScrim.addColorStop(1, "rgba(9, 11, 15, 0.08)");
        ctx.fillStyle = leftScrim;
        ctx.fillRect(0, 0, width, height);

        const bottomScrim = ctx.createLinearGradient(0, height * 0.45, 0, height);
        bottomScrim.addColorStop(0, "rgba(9, 11, 15, 0)");
        bottomScrim.addColorStop(1, "rgba(9, 11, 15, 0.98)");
        ctx.fillStyle = bottomScrim;
        ctx.fillRect(0, 0, width, height);

        if (!reducedMotion) {
          rafId = requestAnimationFrame(render);
        }
      };

      rafId = requestAnimationFrame(render);

      return () => {
        cancelAnimationFrame(rafId);
        ro.disconnect();
        window.removeEventListener("mousemove", onMouseMove);
      };
    }, [theme]);

    return (
      <canvas
        ref={canvasRef}
        className={`block w-full h-full pointer-events-none ${className}`}
        aria-hidden="true"
      />
    );
  }
);

VoxelSceneCanvas.displayName = "VoxelSceneCanvas";
