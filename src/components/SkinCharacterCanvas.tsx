import React, { useEffect, useRef } from "react";

interface SkinCharacterCanvasProps {
  skinDataUrl: string;
  height?: number;
  className?: string;
}

/**
 * Renders a crisp full-body front preview (16x32 pixel grid) of any 64x64 or 64x32 Minecraft skin PNG.
 */
export const SkinCharacterCanvas: React.FC<SkinCharacterCanvasProps> = ({
  skinDataUrl,
  height = 128,
  className = "",
}) => {
  const canvasRef = useRef<HTMLCanvasElement | null>(null);
  const width = Math.round(height / 2);

  useEffect(() => {
    const canvas = canvasRef.current;
    if (!canvas || !skinDataUrl) return;
    const ctx = canvas.getContext("2d");
    if (!ctx) return;

    let cancelled = false;
    const img = new Image();
    img.onload = () => {
      if (cancelled) return;
      const scale = Math.max(1, Math.floor(height / 32));
      canvas.width = 16 * scale;
      canvas.height = 32 * scale;
      ctx.clearRect(0, 0, canvas.width, canvas.height);
      ctx.imageSmoothingEnabled = false;

      const u = img.width / 64; // supports 64x64, 64x32, 128x128 HD skins
      const isModern64 = img.height >= img.width;

      const drawPart = (
        sx: number,
        sy: number,
        sw: number,
        sh: number,
        dx: number,
        dy: number,
        dw: number,
        dh: number
      ) => {
        ctx.drawImage(
          img,
          sx * u,
          sy * u,
          sw * u,
          sh * u,
          dx * scale,
          dy * scale,
          dw * scale,
          dh * scale
        );
      };

      // Head base + Hat overlay
      drawPart(8, 8, 8, 8, 4, 0, 8, 8);
      drawPart(40, 8, 8, 8, 4, 0, 8, 8);

      // Torso base + Jacket overlay
      drawPart(20, 20, 8, 12, 4, 8, 8, 12);
      if (isModern64) {
        drawPart(20, 36, 8, 12, 4, 8, 8, 12);
      }

      // Right arm (viewer's left) + sleeve
      drawPart(44, 20, 4, 12, 0, 8, 4, 12);
      if (isModern64) {
        drawPart(44, 36, 4, 12, 0, 8, 4, 12);
      }

      // Left arm (viewer's right) + sleeve
      if (isModern64) {
        drawPart(36, 52, 4, 12, 12, 8, 4, 12);
        drawPart(52, 52, 4, 12, 12, 8, 4, 12);
      } else {
        drawPart(44, 20, 4, 12, 12, 8, 4, 12);
      }

      // Right leg (viewer's left) + trouser overlay
      drawPart(4, 20, 4, 12, 4, 20, 4, 12);
      if (isModern64) {
        drawPart(4, 36, 4, 12, 4, 20, 4, 12);
      }

      // Left leg (viewer's right) + trouser overlay
      if (isModern64) {
        drawPart(20, 52, 4, 12, 8, 20, 4, 12);
        drawPart(4, 52, 4, 12, 8, 20, 4, 12);
      } else {
        drawPart(4, 20, 4, 12, 8, 20, 4, 12);
      }
    };
    img.src = skinDataUrl;

    return () => {
      cancelled = true;
    };
  }, [skinDataUrl, height]);

  return (
    <canvas
      ref={canvasRef}
      style={{ width, height, imageRendering: "pixelated" }}
      className={`block shrink-0 ${className}`}
      aria-label="Превью скина"
    />
  );
};
