import React, { useEffect, useMemo, useRef } from "react";
import { getDefaultSkinDataUrl } from "../lib/skins";

interface PixelAvatarProps {
  username: string;
  size?: number;
  skinDataUrl?: string | null;
  skinId?: string | null;
  className?: string;
}

function hashString(str: string): number {
  let h = 2166136261;
  for (let i = 0; i < str.length; i++) {
    h ^= str.charCodeAt(i);
    h = Math.imul(h, 16777619);
  }
  return h >>> 0;
}

/**
 * Renders the player's actual Minecraft skin head (8x8 face + 8x8 hat layer) when a skin is set,
 * or falls back to a deterministic blocky 8x8 Minecraft-head SVG avatar.
 */
export const PixelAvatar: React.FC<PixelAvatarProps> = ({
  username,
  size = 34,
  skinDataUrl,
  skinId,
  className = "",
}) => {
  const canvasRef = useRef<HTMLCanvasElement | null>(null);

  const resolvedSkinUrl = useMemo(() => {
    if (skinDataUrl) return skinDataUrl;
    if (skinId && skinId !== "custom") {
      return getDefaultSkinDataUrl(skinId);
    }
    return null;
  }, [skinDataUrl, skinId]);

  useEffect(() => {
    const canvas = canvasRef.current;
    if (!canvas || !resolvedSkinUrl) return;
    const ctx = canvas.getContext("2d");
    if (!ctx) return;

    let cancelled = false;
    const img = new Image();
    img.onload = () => {
      if (cancelled) return;
      canvas.width = 64;
      canvas.height = 64;
      ctx.clearRect(0, 0, 64, 64);
      ctx.imageSmoothingEnabled = false;
      const u = img.width / 64;
      // Head face (8,8,8,8) + Hat overlay (40,8,8,8)
      ctx.drawImage(img, 8 * u, 8 * u, 8 * u, 8 * u, 0, 0, 64, 64);
      ctx.drawImage(img, 40 * u, 8 * u, 8 * u, 8 * u, 0, 0, 64, 64);
    };
    img.src = resolvedSkinUrl;
    return () => {
      cancelled = true;
    };
  }, [resolvedSkinUrl]);

  const palette = useMemo(() => {
    const h = hashString(username.toLowerCase() || "player");
    const skins = ["#D7A887", "#C6906B", "#E2BC9E", "#A67454", "#8C5B3E"];
    const hairs = ["#27272A", "#4A3222", "#78350F", "#3F3F46", "#1F2937", "#065F46"];
    const eyes = ["#10B981", "#38BDF8", "#F59E0B", "#E4E4E7", "#34D399"];
    const skin = skins[h % skins.length];
    const hair = hairs[(h >>> 4) % hairs.length];
    const eye = eyes[(h >>> 8) % eyes.length];
    const hasFringe = ((h >>> 12) & 1) === 1;
    const hasBeard = ((h >>> 13) & 1) === 1;
    return { skin, hair, eye, hasFringe, hasBeard };
  }, [username]);

  if (resolvedSkinUrl) {
    return (
      <canvas
        ref={canvasRef}
        style={{ width: size, height: size, imageRendering: "pixelated" }}
        className={`rounded-md border border-white/10 shrink-0 block bg-[#12161E] ${className}`}
        aria-label={username}
      />
    );
  }

  return (
    <svg
      width={size}
      height={size}
      viewBox="0 0 8 8"
      shapeRendering="crispEdges"
      className={`rounded-md border border-white/10 shrink-0 ${className}`}
      aria-label={username}
    >
      <rect x="0" y="0" width="8" height="8" fill={palette.skin} />
      <rect x="0" y="0" width="8" height="2" fill={palette.hair} />
      <rect x="0" y="2" width="1" height="2" fill={palette.hair} />
      <rect x="7" y="2" width="1" height="2" fill={palette.hair} />
      {palette.hasFringe && <rect x="2" y="2" width="4" height="1" fill={palette.hair} />}
      <rect x="1" y="4" width="1" height="1" fill="#F4F4F5" />
      <rect x="2" y="4" width="1" height="1" fill={palette.eye} />
      <rect x="5" y="4" width="1" height="1" fill={palette.eye} />
      <rect x="6" y="4" width="1" height="1" fill="#F4F4F5" />
      <rect x="3" y="5" width="2" height="1" fill="rgba(0,0,0,0.14)" />
      {palette.hasBeard ? (
        <>
          <rect x="2" y="6" width="4" height="2" fill={palette.hair} />
          <rect x="3" y="6" width="2" height="1" fill="rgba(255,255,255,0.18)" />
        </>
      ) : (
        <rect x="3" y="6" width="2" height="1" fill="rgba(0,0,0,0.28)" />
      )}
    </svg>
  );
};
