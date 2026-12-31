export interface DefaultSkinPreset {
  id: string;
  name: string;
  subtitle: string;
  skin: string;
  skinShade: string;
  hair: string;
  hairShade: string;
  eye: string;
  shirt: string;
  shirtAccent: string;
  shirtShade: string;
  pants: string;
  pantsShade: string;
  boots: string;
  visor?: boolean;
  hood?: boolean;
  beard?: boolean;
}

export const DEFAULT_SKINS: DefaultSkinPreset[] = [
  {
    id: "steve",
    name: "Стив",
    subtitle: "Классика",
    skin: "#C99A7B",
    skinShade: "#B28061",
    hair: "#362519",
    hairShade: "#291B12",
    eye: "#3B4EC9",
    shirt: "#1FA6A8",
    shirtAccent: "#27BFC2",
    shirtShade: "#168082",
    pants: "#39469B",
    pantsShade: "#2C367A",
    boots: "#5A5A60",
    beard: true,
  },
  {
    id: "alex",
    name: "Алекс",
    subtitle: "Классика",
    skin: "#E2B99B",
    skinShade: "#CAA082",
    hair: "#C66A2B",
    hairShade: "#A1501C",
    eye: "#388E3C",
    shirt: "#64A844",
    shirtAccent: "#79BD57",
    shirtShade: "#4B8431",
    pants: "#695544",
    pantsShade: "#504033",
    boots: "#4B4B4F",
  },
  {
    id: "ranger",
    name: "Следопыт",
    subtitle: "Лесной плащ",
    skin: "#D7A887",
    skinShade: "#BC8C6B",
    hair: "#1F2933",
    hairShade: "#141B22",
    eye: "#10B981",
    shirt: "#183D32",
    shirtAccent: "#10B981",
    shirtShade: "#102B23",
    pants: "#27303A",
    pantsShade: "#1C232B",
    boots: "#4A3628",
    hood: true,
  },
  {
    id: "knight",
    name: "Рыцарь",
    subtitle: "Стальная броня",
    skin: "#94A3B8",
    skinShade: "#64748B",
    hair: "#CBD5E1",
    hairShade: "#94A3B8",
    eye: "#34D399",
    shirt: "#64748B",
    shirtAccent: "#10B981",
    shirtShade: "#475569",
    pants: "#475569",
    pantsShade: "#334155",
    boots: "#334155",
    visor: true,
  },
  {
    id: "obsidian",
    name: "Обсидиан",
    subtitle: "Неон-ядро",
    skin: "#1E222B",
    skinShade: "#14171F",
    hair: "#12151C",
    hairShade: "#0B0D12",
    eye: "#10B981",
    shirt: "#1B202A",
    shirtAccent: "#10B981",
    shirtShade: "#11151C",
    pants: "#161A22",
    pantsShade: "#0E1117",
    boots: "#0C0F14",
    visor: true,
  },
  {
    id: "frost",
    name: "Северянин",
    subtitle: "Тундра",
    skin: "#E5C1A7",
    skinShade: "#CDA68A",
    hair: "#4B3B2F",
    hairShade: "#382B22",
    eye: "#38BDF8",
    shirt: "#1E3A5F",
    shirtAccent: "#38BDF8",
    shirtShade: "#152B47",
    pants: "#2B384A",
    pantsShade: "#1E2836",
    boots: "#3F4A59",
    hood: true,
  },
];

const presetDataUrlCache = new Map<string, string>();

/**
 * Generates an authentic 64x64 Minecraft UV-layout PNG data URL for any default skin preset.
 * Compatible with Minecraft's standard Steve/Alex texture layout and CustomSkinLoader.
 */
export function getDefaultSkinDataUrl(skinId: string): string {
  const existing = presetDataUrlCache.get(skinId);
  if (existing) return existing;

  const preset = DEFAULT_SKINS.find((s) => s.id === skinId) ?? DEFAULT_SKINS[0];
  const canvas = document.createElement("canvas");
  canvas.width = 64;
  canvas.height = 64;
  const ctx = canvas.getContext("2d");
  if (!ctx) return "";

  ctx.clearRect(0, 0, 64, 64);

  const fill = (x: number, y: number, w: number, h: number, color: string) => {
    ctx.fillStyle = color;
    ctx.fillRect(x, y, w, h);
  };

  // === 1. HEAD (base cube at x=0..32, y=0..16; front face at x=8..16, y=8..16) ===
  fill(0, 8, 32, 8, preset.skin);
  fill(8, 0, 8, 8, preset.hair); // top of head
  fill(16, 0, 8, 8, preset.skinShade); // bottom of head
  fill(24, 8, 8, 8, preset.hair); // back of head
  fill(0, 8, 8, 3, preset.hair); // right side hair
  fill(16, 8, 8, 3, preset.hair); // left side hair

  // Front face (8..16, 8..16)
  fill(8, 8, 8, 2, preset.hair);
  fill(8, 10, 1, 2, preset.hairShade);
  fill(15, 10, 1, 2, preset.hairShade);

  if (preset.visor) {
    // Helmet visor bar + glowing eyes
    fill(8, 8, 8, 8, preset.shirt);
    fill(8, 8, 8, 2, preset.hair);
    fill(9, 11, 6, 2, "#0B0E14");
    fill(10, 11, 2, 1, preset.eye);
    fill(13, 11, 2, 1, preset.eye);
    fill(10, 14, 4, 1, preset.shirtShade);
  } else {
    // Eyes
    fill(9, 12, 1, 1, "#F4F4F5");
    fill(10, 12, 1, 1, preset.eye);
    fill(13, 12, 1, 1, preset.eye);
    fill(14, 12, 1, 1, "#F4F4F5");
    // Nose
    fill(11, 13, 2, 1, preset.skinShade);
    // Mouth / Beard
    if (preset.beard) {
      fill(10, 14, 4, 2, preset.hairShade);
      fill(11, 14, 2, 1, "#A87458");
    } else {
      fill(11, 14, 2, 1, "#8D5B47");
    }
  }

  // Hat / Hood overlay layer (front at 40..48, 8..16)
  if (preset.hood) {
    fill(40, 8, 8, 2, preset.shirt);
    fill(40, 10, 1, 6, preset.shirtShade);
    fill(47, 10, 1, 6, preset.shirtShade);
    fill(41, 8, 6, 1, preset.shirtAccent);
  } else if (preset.visor) {
    fill(43, 8, 2, 2, preset.shirtAccent);
  }

  // === 2. TORSO (front at 20..28, 20..32; back at 32..40, 20..32; sides at 16..20 & 28..32) ===
  fill(16, 20, 24, 12, preset.shirt);
  fill(20, 16, 8, 4, preset.shirtShade); // top
  fill(28, 16, 8, 4, preset.pants); // bottom
  // Front torso shading & tunic detail
  fill(20, 20, 8, 1, preset.shirtShade);
  fill(23, 20, 2, 2, preset.visor ? preset.shirtAccent : preset.skin); // collar
  fill(20, 29, 8, 2, preset.shirtShade); // belt
  fill(23, 29, 2, 2, preset.shirtAccent); // belt buckle
  if (preset.hood || preset.visor) {
    fill(23, 22, 2, 6, preset.shirtAccent); // center emblem stripe
  }

  // === 3. RIGHT ARM (40..56, 20..32; front at 44..48, 20..32) ===
  fill(40, 20, 16, 12, preset.skin);
  fill(44, 16, 4, 4, preset.shirt);
  fill(40, 20, 16, 5, preset.shirt); // sleeves
  fill(44, 24, 4, 1, preset.shirtAccent);
  if (preset.visor) {
    fill(40, 25, 16, 7, preset.shirtShade);
  }

  // === 4. LEFT ARM (32..48, 52..64; front at 36..40, 52..64) ===
  fill(32, 52, 16, 12, preset.skin);
  fill(36, 48, 4, 4, preset.shirt);
  fill(32, 52, 16, 5, preset.shirt);
  fill(36, 56, 4, 1, preset.shirtAccent);
  if (preset.visor) {
    fill(32, 57, 16, 7, preset.shirtShade);
  }

  // === 5. RIGHT LEG (0..16, 20..32; front at 4..8, 20..32) ===
  fill(0, 20, 16, 12, preset.pants);
  fill(4, 16, 4, 4, preset.pantsShade);
  fill(0, 29, 16, 3, preset.boots);
  fill(4, 20, 4, 1, preset.pantsShade);

  // === 6. LEFT LEG (16..32, 52..64; front at 20..24, 52..64) ===
  fill(16, 52, 16, 12, preset.pants);
  fill(20, 48, 4, 4, preset.pantsShade);
  fill(16, 61, 16, 3, preset.boots);
  fill(20, 52, 4, 1, preset.pantsShade);

  const url = canvas.toDataURL("image/png");
  presetDataUrlCache.set(skinId, url);
  return url;
}

export function readUploadedSkinPng(file: File): Promise<string> {
  return new Promise((resolve, reject) => {
    if (!file.type.includes("png") && !file.name.toLowerCase().endsWith(".png")) {
      reject("Нужен файл скина в формате PNG (.png).");
      return;
    }
    if (file.size > 2 * 1024 * 1024) {
      reject("Файл скина слишком большой (максимум 2 МБ).");
      return;
    }
    const reader = new FileReader();
    reader.onerror = () => reject("Не удалось прочитать файл скина.");
    reader.onload = () => {
      const dataUrl = String(reader.result ?? "");
      const img = new Image();
      img.onerror = () => reject("Файл повреждён или не является PNG-изображением.");
      img.onload = () => {
        const ratioOk =
          (img.width === img.height && img.width >= 64) ||
          (img.width === img.height * 2 && img.width >= 64);
        if (!ratioOk) {
          reject(
            `Неподходящий размер скина (${img.width}×${img.height}). Нужен стандартный PNG 64×64 или 64×32.`
          );
          return;
        }
        resolve(dataUrl);
      };
      img.src = dataUrl;
    };
    reader.readAsDataURL(file);
  });
}
