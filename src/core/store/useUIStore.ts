import { create } from 'zustand';
import { persist } from 'zustand/middleware';

export type SupportedTheme = 'dark' | 'light' | 'custom';
export type SupportedLanguage = 'ar' | 'en';
export type PrimaryColorPalette =
  | 'clonebox'
  | 'indigo'
  | 'emerald'
  | 'violet'
  | 'rose'
  | 'sky'
  | 'amber'
  | (string & {});

export type SupportedFontFamily =
  | 'Cairo'
  | 'Tajawal'
  | 'Almarai'
  | 'Inter'
  | 'Roboto'
  | 'Plus Jakarta Sans';

export interface CustomColorPalette {
  canvasBg: string;
  cardBg: string;
  cardBorder: string;
  titleColor: string;
  mutedColor: string;
  primaryAccent: string;
}

export const DEFAULT_LIGHT_PALETTE: CustomColorPalette = {
  canvasBg: '#F3F7FC',
  cardBg: '#FFFFFF',
  cardBorder: '#DDE7F3',
  titleColor: '#0E284D',
  mutedColor: '#475E7A',
  primaryAccent: '#00A0FF',
};

export const DEFAULT_DARK_PALETTE: CustomColorPalette = {
  canvasBg: '#07111F',
  cardBg: '#0E1C30',
  cardBorder: '#1C3252',
  titleColor: '#F0F7FF',
  mutedColor: '#7FB5E6',
  primaryAccent: '#00A0FF',
};

export const DEFAULT_SWATCHES: string[] = [
  '#00A0FF', // CloneBox Logo Blue
  '#0086D9', // CloneBox Hover Blue
  '#6366F1', // Electric Indigo
  '#0EA5E9', // Sky
  '#10B981', // Emerald
  '#14B8A6', // Teal
  '#F59E0B', // Amber
  '#EF4444', // Red
  '#EC4899', // Pink
  '#8B5CF6', // Purple
  '#0E284D', // Navy Title
  '#475E7A', // Slate Muted
];

export interface ThemePreset {
  id: string;
  nameAr: string;
  nameEn: string;
  accent: string;
  hoverAccent?: string;
  activeAccent?: string;
  dark: CustomColorPalette;
  light: CustomColorPalette;
}

/**
 * Safely parses any 3-digit or 6-digit hex color into RGB components (0-255).
 */
export function parseHexRgb(
  hex: string,
  fallback = { r: 0, g: 160, b: 255 }
): { r: number; g: number; b: number } {
  if (!hex || typeof hex !== 'string') return fallback;
  const clean = hex.replace('#', '').trim();
  let r = fallback.r;
  let g = fallback.g;
  let b = fallback.b;
  if (clean.length === 3) {
    r = parseInt(clean[0] + clean[0], 16);
    g = parseInt(clean[1] + clean[1], 16);
    b = parseInt(clean[2] + clean[2], 16);
  } else if (clean.length >= 6) {
    r = parseInt(clean.substring(0, 2), 16);
    g = parseInt(clean.substring(2, 4), 16);
    b = parseInt(clean.substring(4, 6), 16);
  }
  if (isNaN(r) || isNaN(g) || isNaN(b)) return fallback;
  return { r, g, b };
}

/**
 * Helper to convert RGB to HSL for perceptual color balancing.
 */
export function getHsl(r: number, g: number, b: number): { h: number; s: number; l: number } {
  const rn = r / 255;
  const gn = g / 255;
  const bn = b / 255;
  const max = Math.max(rn, gn, bn);
  const min = Math.min(rn, gn, bn);
  let h = 0;
  let s = 0;
  const l = (max + min) / 2;
  if (max !== min) {
    const d = max - min;
    s = l > 0.5 ? d / (2 - max - min) : d / (max + min);
    switch (max) {
      case rn:
        h = ((gn - bn) / d + (gn < bn ? 6 : 0)) / 6;
        break;
      case gn:
        h = ((bn - rn) / d + 2) / 6;
        break;
      case bn:
        h = ((rn - gn) / d + 4) / 6;
        break;
    }
    h = h * 360;
  }
  return { h, s, l };
}

/**
 * Helper to convert HSL to RGB Hex for rich perceptual harmony.
 */
export function hslToHex(h: number, s: number, l: number): string {
  h = ((h % 360) + 360) % 360;
  l = Math.max(0, Math.min(1, l));
  s = Math.max(0, Math.min(1, s));
  const c = (1 - Math.abs(2 * l - 1)) * s;
  const x = c * (1 - Math.abs(((h / 60) % 2) - 1));
  const m = l - c / 2;
  let r = 0;
  let g = 0;
  let b = 0;
  if (h >= 0 && h < 60) {
    r = c;
    g = x;
  } else if (h >= 60 && h < 120) {
    r = x;
    g = c;
  } else if (h >= 120 && h < 180) {
    g = c;
    b = x;
  } else if (h >= 180 && h < 240) {
    g = x;
    b = c;
  } else if (h >= 240 && h < 300) {
    r = x;
    b = c;
  } else if (h >= 300 && h < 360) {
    r = c;
    b = x;
  }
  const red = Math.round((r + m) * 255)
    .toString(16)
    .padStart(2, '0');
  const green = Math.round((g + m) * 255)
    .toString(16)
    .padStart(2, '0');
  const blue = Math.round((b + m) * 255)
    .toString(16)
    .padStart(2, '0');
  return `#${red}${green}${blue}`.toUpperCase();
}

/**
 * Calculates standard ITU-R BT.601 perceptual luminance (0 to 1).
 */
export function calculateLuminance(hex: string): number {
  if (!hex || typeof hex !== 'string') return 0;
  const { r, g, b } = parseHexRgb(hex, { r: 0, g: 0, b: 0 });
  return (0.299 * r + 0.587 * g + 0.114 * b) / 255;
}

/**
 * Calculates WCAG 2.1 relative luminance (0 to 1) with gamma expansion.
 */
export function calculateRelativeLuminance(hex: string): number {
  const { r, g, b } = parseHexRgb(hex, { r: 0, g: 0, b: 0 });
  const toLinear = (c: number) => {
    const s = c / 255;
    return s <= 0.03928 ? s / 12.92 : Math.pow((s + 0.055) / 1.055, 2.4);
  };
  return 0.2126 * toLinear(r) + 0.7152 * toLinear(g) + 0.0722 * toLinear(b);
}

/**
 * Calculates WCAG 2.1 contrast ratio between two hex colors (1.0 to 21.0).
 */
export function getContrastRatio(hex1: string, hex2: string): number {
  const l1 = calculateRelativeLuminance(hex1);
  const l2 = calculateRelativeLuminance(hex2);
  const lighter = Math.max(l1, l2);
  const darker = Math.min(l1, l2);
  return (lighter + 0.05) / (darker + 0.05);
}

/**
 * Returns optimal foreground text color (#FFFFFF or #0F172A) for any solid accent/button background.
 */
export function getAccessibleTextOnBg(bgHex: string): '#FFFFFF' | '#0F172A' {
  const contrastWhite = getContrastRatio(bgHex, '#FFFFFF');
  const contrastDark = getContrastRatio(bgHex, '#0F172A');
  return contrastWhite >= contrastDark * 0.82 ? '#FFFFFF' : '#0F172A';
}

/**
 * Intelligently adjusts a foreground/accent color's lightness while preserving its Hue & Saturation
 * so that it achieves at least `minRatio` contrast against `bgHex`.
 */
export function ensureContrastColor(
  fgHex: string,
  bgHex: string,
  minRatio: number,
  secondaryBgHex?: string
): string {
  const passesBoth = (candidate: string) => {
    const r1 = getContrastRatio(candidate, bgHex);
    const r2 = secondaryBgHex ? getContrastRatio(candidate, secondaryBgHex) : r1;
    return r1 >= minRatio && r2 >= Math.max(2.2, minRatio - 0.6);
  };

  if (passesBoth(fgHex)) {
    return fgHex.toUpperCase();
  }

  const fgRgb = parseHexRgb(fgHex);
  const bgRgb = parseHexRgb(bgHex);
  const fgHsl = getHsl(fgRgb.r, fgRgb.g, fgRgb.b);
  const bgHsl = getHsl(bgRgb.r, bgRgb.g, bgRgb.b);
  const bgLum = calculateLuminance(bgHex);
  const isBgDark = bgLum < 0.5;

  const targetH = fgHsl.s > 0.06 ? fgHsl.h : bgHsl.h;
  const targetS =
    fgHsl.s > 0.06 ? Math.min(0.85, Math.max(0.18, fgHsl.s)) : Math.min(0.25, bgHsl.s * 0.5);

  if (isBgDark) {
    for (let l = Math.max(fgHsl.l, 0.52); l <= 0.97; l += 0.025) {
      const candidate = hslToHex(targetH, l > 0.88 ? Math.min(0.35, targetS * 0.45) : targetS, l);
      if (passesBoth(candidate)) return candidate;
    }
    return '#F8FAFC';
  } else {
    for (let l = Math.min(fgHsl.l, 0.48); l >= 0.06; l -= 0.025) {
      const candidate = hslToHex(targetH, l < 0.16 ? Math.min(0.45, targetS * 0.6) : targetS, l);
      if (passesBoth(candidate)) return candidate;
    }
    return '#0E284D';
  }
}

/**
 * Smart Contrast & Color Adaptation Engine:
 * Ensures all 6 palette tokens harmonize and maintain safe visual separation and WCAG readability.
 */
export function ensureSmartPaletteContrast(
  palette: CustomColorPalette,
  changedElement?: keyof CustomColorPalette
): CustomColorPalette {
  const next: CustomColorPalette = { ...palette };

  const canvasRgb = parseHexRgb(next.canvasBg, { r: 243, g: 247, b: 252 });
  const canvasHsl = getHsl(canvasRgb.r, canvasRgb.g, canvasRgb.b);
  const canvasLum = calculateLuminance(next.canvasBg);
  const isCanvasDark = canvasLum < 0.5;

  const cardRgbInitial = parseHexRgb(next.cardBg, { r: 255, g: 255, b: 255 });
  const cardHslInitial = getHsl(cardRgbInitial.r, cardRgbInitial.g, cardRgbInitial.b);
  const cardLumInitial = calculateLuminance(next.cardBg);
  const isCardDarkInitial = cardLumInitial < 0.5;

  if (changedElement === 'canvasBg') {
    const polarityMismatch =
      isCanvasDark !== isCardDarkInitial && Math.abs(canvasLum - cardLumInitial) > 0.38;
    const tooClose =
      Math.abs(canvasLum - cardLumInitial) < 0.022 &&
      getContrastRatio(next.canvasBg, next.cardBg) < 1.07;
    if (polarityMismatch || tooClose) {
      if (isCanvasDark) {
        const targetCardL =
          canvasHsl.l < 0.08 ? canvasHsl.l + 0.045 : Math.min(0.24, canvasHsl.l + 0.05);
        next.cardBg = hslToHex(
          canvasHsl.h,
          Math.min(0.48, Math.max(0.15, canvasHsl.s)),
          targetCardL
        );
      } else {
        const targetCardL =
          canvasHsl.l > 0.96 ? canvasHsl.l - 0.04 : Math.min(0.995, canvasHsl.l + 0.035);
        next.cardBg = hslToHex(canvasHsl.h, Math.min(0.25, canvasHsl.s * 0.45), targetCardL);
      }
    }
  } else if (changedElement === 'cardBg') {
    const tooClose =
      Math.abs(canvasLum - cardLumInitial) < 0.015 &&
      getContrastRatio(next.canvasBg, next.cardBg) < 1.04;
    if (tooClose) {
      const nudgedL = isCardDarkInitial
        ? Math.min(0.35, cardHslInitial.l + 0.04)
        : cardHslInitial.l > 0.95
          ? cardHslInitial.l - 0.035
          : Math.min(0.995, cardHslInitial.l + 0.035);
      next.cardBg = hslToHex(cardHslInitial.h, cardHslInitial.s, nudgedL);
    }
  }

  const cardRgb = parseHexRgb(next.cardBg);
  const cardHsl = getHsl(cardRgb.r, cardRgb.g, cardRgb.b);
  const cardLum = calculateLuminance(next.cardBg);
  const isSurfaceDark = cardLum < 0.5;

  const borderLum = calculateLuminance(next.cardBorder);
  const borderContrastWithCard = getContrastRatio(next.cardBorder, next.cardBg);
  const isBorderInvalidPolarity =
    (!isSurfaceDark && borderLum < 0.45) || (isSurfaceDark && borderLum > 0.72);
  const isBorderInvisible = borderContrastWithCard < 1.12;

  if (
    changedElement === 'canvasBg' ||
    changedElement === 'cardBg' ||
    isBorderInvalidPolarity ||
    isBorderInvisible
  ) {
    if (isSurfaceDark) {
      const borderL = Math.min(0.34, Math.max(0.15, cardHsl.l + 0.075));
      next.cardBorder = hslToHex(
        cardHsl.h,
        Math.min(0.52, Math.max(0.2, cardHsl.s * 1.1)),
        borderL
      );
    } else {
      const borderL = Math.max(0.76, Math.min(0.9, cardHsl.l - 0.1));
      next.cardBorder = hslToHex(
        cardHsl.h,
        Math.min(0.42, Math.max(0.16, cardHsl.s * 1.15)),
        borderL
      );
    }
  }

  const accentContrast = getContrastRatio(next.primaryAccent, next.cardBg);
  if (accentContrast < 2.15) {
    next.primaryAccent = ensureContrastColor(next.primaryAccent, next.cardBg, 2.6, next.canvasBg);
  }

  next.titleColor = ensureContrastColor(next.titleColor, next.cardBg, 4.5, next.canvasBg);
  next.mutedColor = ensureContrastColor(next.mutedColor, next.cardBg, 3.2, next.canvasBg);

  const titleLum = calculateLuminance(next.titleColor);
  const mutedLum = calculateLuminance(next.mutedColor);
  if (Math.abs(titleLum - mutedLum) < 0.08) {
    const mutedRgb = parseHexRgb(next.mutedColor);
    const mutedHsl = getHsl(mutedRgb.r, mutedRgb.g, mutedRgb.b);
    const adjustedMutedL = isSurfaceDark
      ? Math.max(0.55, Math.min(0.76, titleLum - 0.22))
      : Math.min(0.46, Math.max(0.26, titleLum + 0.24));
    const candidateMuted = hslToHex(
      mutedHsl.s > 0.05 ? mutedHsl.h : cardHsl.h,
      Math.min(0.65, Math.max(0.2, mutedHsl.s)),
      adjustedMutedL
    );
    if (getContrastRatio(candidateMuted, next.cardBg) >= 3.0) {
      next.mutedColor = candidateMuted;
    }
  }

  return next;
}

/**
 * Evaluates the overall contrast quality of a palette for UI feedback badges.
 */
export function getPaletteContrastReport(palette: CustomColorPalette): {
  titleRatio: number;
  mutedRatio: number;
  accentRatio: number;
  surfaceDelta: number;
  grade: 'AAA' | 'AA' | 'Auto-Calibrated';
} {
  const titleRatio = Number(getContrastRatio(palette.titleColor, palette.cardBg).toFixed(1));
  const mutedRatio = Number(getContrastRatio(palette.mutedColor, palette.cardBg).toFixed(1));
  const accentRatio = Number(getContrastRatio(palette.primaryAccent, palette.cardBg).toFixed(1));
  const surfaceDelta = Number(
    Math.abs(calculateLuminance(palette.canvasBg) - calculateLuminance(palette.cardBg)).toFixed(3)
  );
  const grade =
    titleRatio >= 7.0 && mutedRatio >= 4.0
      ? 'AAA'
      : titleRatio >= 4.5
        ? 'AA'
        : 'Auto-Calibrated';
  return { titleRatio, mutedRatio, accentRatio, surfaceDelta, grade };
}

/**
 * Creates harmonized light and dark palettes from any arbitrary accent color.
 */
export function createTintedPalette(accent: string): {
  light: CustomColorPalette;
  dark: CustomColorPalette;
} {
  const normalizedAccent = (
    accent?.trim().startsWith('#') ? accent.trim() : `#${accent?.trim() || '00A0FF'}`
  ).toUpperCase();
  const { r, g, b } = parseHexRgb(normalizedAccent, { r: 0, g: 160, b: 255 });
  const { h, s } = getHsl(r, g, b);

  const darkCanvasBg = hslToHex(h, Math.min(0.4, Math.max(0.22, s * 0.45)), 0.055);
  const darkCardBg = hslToHex(h, Math.min(0.42, Math.max(0.24, s * 0.48)), 0.095);
  const darkCardBorder = hslToHex(h, Math.min(0.5, Math.max(0.3, s * 0.55)), 0.165);
  const darkTitleColor = hslToHex(h, Math.min(0.2, s * 0.15), 0.96);
  const darkMutedColor = hslToHex(h, Math.min(0.7, Math.max(0.4, s * 0.65)), 0.7);

  const lightCanvasBg = hslToHex(h, Math.min(0.36, Math.max(0.18, s * 0.32)), 0.955);
  const lightCardBg = hslToHex(h, Math.min(0.15, s * 0.12), 0.99);
  const lightCardBorder = hslToHex(h, Math.min(0.42, Math.max(0.22, s * 0.42)), 0.87);
  const lightTitleColor = hslToHex(h, Math.min(0.35, Math.max(0.15, s * 0.3)), 0.1);
  const lightMutedColor = hslToHex(h, Math.min(0.32, Math.max(0.16, s * 0.35)), 0.34);

  const darkAccent = ensureContrastColor(normalizedAccent, darkCardBg, 2.8, darkCanvasBg);
  const lightAccent = ensureContrastColor(normalizedAccent, lightCardBg, 2.4, lightCanvasBg);

  return {
    light: ensureSmartPaletteContrast({
      canvasBg: lightCanvasBg,
      cardBg: lightCardBg,
      cardBorder: lightCardBorder,
      titleColor: lightTitleColor,
      mutedColor: lightMutedColor,
      primaryAccent: lightAccent,
    }),
    dark: ensureSmartPaletteContrast({
      canvasBg: darkCanvasBg,
      cardBg: darkCardBg,
      cardBorder: darkCardBorder,
      titleColor: darkTitleColor,
      mutedColor: darkMutedColor,
      primaryAccent: darkAccent,
    }),
  };
}

export function isDarkTheme(theme: SupportedTheme, canvasBg?: string): boolean {
  if (theme === 'dark') return true;
  if (theme === 'light') return false;
  if (theme === 'custom' && canvasBg) {
    return calculateLuminance(canvasBg) < 0.5;
  }
  return false;
}

export const THEME_PRESETS: ThemePreset[] = [
  {
    id: 'clonebox',
    nameAr: 'أزرق كلون بوكس (الشعار)',
    nameEn: 'CloneBox Blue (Logo)',
    accent: '#00A0FF',
    hoverAccent: '#0086D9',
    activeAccent: '#006EB8',
    dark: { ...DEFAULT_DARK_PALETTE },
    light: { ...DEFAULT_LIGHT_PALETTE },
  },
  {
    id: 'indigo',
    nameAr: 'إنديجو سايبر',
    nameEn: 'Cyber Indigo',
    accent: '#6366F1',
    hoverAccent: '#4F46E5',
    activeAccent: '#4338CA',
    dark: {
      canvasBg: '#090D16',
      cardBg: '#111827',
      cardBorder: '#1F2937',
      titleColor: '#F8FAFC',
      mutedColor: '#94A3B8',
      primaryAccent: '#6366F1',
    },
    light: {
      canvasBg: '#F2F4F9',
      cardBg: '#FCFCFE',
      cardBorder: '#E2E6F0',
      titleColor: '#0F172A',
      mutedColor: '#475569',
      primaryAccent: '#6366F1',
    },
  },
  {
    id: 'emerald',
    nameAr: 'غابة الزمرد',
    nameEn: 'Emerald Forest',
    accent: '#10B981',
    hoverAccent: '#059669',
    activeAccent: '#047857',
    dark: {
      canvasBg: '#061410',
      cardBg: '#0C201A',
      cardBorder: '#14382E',
      titleColor: '#ECFDF5',
      mutedColor: '#34D399',
      primaryAccent: '#10B981',
    },
    light: {
      canvasBg: '#EEF7F3',
      cardBg: '#FCFDFC',
      cardBorder: '#D2ECE0',
      titleColor: '#0F172A',
      mutedColor: '#475569',
      primaryAccent: '#10B981',
    },
  },
  {
    id: 'violet',
    nameAr: 'البنفسج الملكي',
    nameEn: 'Royal Violet',
    accent: '#8B5CF6',
    hoverAccent: '#7C3AED',
    activeAccent: '#6D28D9',
    dark: {
      canvasBg: '#0E0918',
      cardBg: '#171026',
      cardBorder: '#2B1C47',
      titleColor: '#F5F3FF',
      mutedColor: '#A78BFA',
      primaryAccent: '#8B5CF6',
    },
    light: {
      canvasBg: '#F5F1FC',
      cardBg: '#FDFBFE',
      cardBorder: '#E7DCF8',
      titleColor: '#0F172A',
      mutedColor: '#475569',
      primaryAccent: '#8B5CF6',
    },
  },
  {
    id: 'rose',
    nameAr: 'الوردي المخملي',
    nameEn: 'Velvet Rose',
    accent: '#F43F5E',
    hoverAccent: '#E11D48',
    activeAccent: '#BE123C',
    dark: {
      canvasBg: '#14060A',
      cardBg: '#210C14',
      cardBorder: '#3C1524',
      titleColor: '#FFF1F2',
      mutedColor: '#FB7185',
      primaryAccent: '#F43F5E',
    },
    light: {
      canvasBg: '#FCF0F3',
      cardBg: '#FCFAFB',
      cardBorder: '#F9D6DF',
      titleColor: '#0F172A',
      mutedColor: '#475569',
      primaryAccent: '#F43F5E',
    },
  },
  {
    id: 'sky',
    nameAr: 'السماء الزرقاء',
    nameEn: 'Ocean Sky',
    accent: '#0EA5E9',
    hoverAccent: '#0284C7',
    activeAccent: '#0369A1',
    dark: {
      canvasBg: '#05101A',
      cardBg: '#0A1C2E',
      cardBorder: '#123452',
      titleColor: '#F0F9FF',
      mutedColor: '#38BDF8',
      primaryAccent: '#0EA5E9',
    },
    light: {
      canvasBg: '#EDF6FC',
      cardBg: '#FBFCFE',
      cardBorder: '#CEE5F6',
      titleColor: '#0F172A',
      mutedColor: '#475569',
      primaryAccent: '#0EA5E9',
    },
  },
  {
    id: 'amber',
    nameAr: 'العنبر الدافئ',
    nameEn: 'Warm Amber',
    accent: '#F59E0B',
    hoverAccent: '#D97706',
    activeAccent: '#B45309',
    dark: {
      canvasBg: '#120E08',
      cardBg: '#1C160E',
      cardBorder: '#332616',
      titleColor: '#FFFBEB',
      mutedColor: '#FCD34D',
      primaryAccent: '#F59E0B',
    },
    light: {
      canvasBg: '#FAF5EA',
      cardBg: '#FCFCFA',
      cardBorder: '#F2E5C8',
      titleColor: '#0F172A',
      mutedColor: '#475569',
      primaryAccent: '#D97706',
    },
  },
];

export function sanitizePreset(preset: ThemePreset): ThemePreset {
  const calibrated = createTintedPalette(preset.accent);

  const isBuiltInId = THEME_PRESETS.some((bp) => bp.id === preset.id);
  const isPollutedFromOtherBuiltInDark =
    !isBuiltInId &&
    Boolean(preset.dark) &&
    THEME_PRESETS.some(
      (bp) =>
        bp.accent.toLowerCase() !== preset.accent.toLowerCase() &&
        bp.dark.canvasBg.toLowerCase() === preset.dark.canvasBg?.toLowerCase() &&
        bp.dark.cardBg.toLowerCase() === preset.dark.cardBg?.toLowerCase()
    );

  const isPollutedFromOtherBuiltInLight =
    !isBuiltInId &&
    Boolean(preset.light) &&
    THEME_PRESETS.some(
      (bp) =>
        bp.accent.toLowerCase() !== preset.accent.toLowerCase() &&
        bp.light.canvasBg.toLowerCase() === preset.light.canvasBg?.toLowerCase() &&
        bp.light.cardBg.toLowerCase() === preset.light.cardBg?.toLowerCase()
    );

  const isDarkCorrupted =
    !preset.dark ||
    !preset.dark.cardBg ||
    !preset.dark.canvasBg ||
    calculateLuminance(preset.dark.cardBg) > 0.6 ||
    calculateLuminance(preset.dark.canvasBg) > 0.6 ||
    isPollutedFromOtherBuiltInDark;

  const isLightCorrupted =
    !preset.light ||
    !preset.light.cardBg ||
    !preset.light.canvasBg ||
    calculateLuminance(preset.light.cardBg) < 0.4 ||
    calculateLuminance(preset.light.canvasBg) < 0.4 ||
    isPollutedFromOtherBuiltInLight;

  return {
    ...preset,
    light: isLightCorrupted ? calibrated.light : ensureSmartPaletteContrast(preset.light),
    dark: isDarkCorrupted ? calibrated.dark : ensureSmartPaletteContrast(preset.dark),
  };
}

export function getActivePreset(
  presets: ThemePreset[],
  primaryColor?: string,
  currentAccent?: string
): ThemePreset {
  const found =
    presets.find((p) => p.id === primaryColor) ||
    presets.find(
      (p) => currentAccent && p.accent.toLowerCase() === currentAccent.toLowerCase()
    ) ||
    THEME_PRESETS[0];

  return sanitizePreset(found);
}

export interface UIState {
  theme: SupportedTheme;
  language: SupportedLanguage;
  fontSize: number;
  fontFamily: SupportedFontFamily;
  primaryColor: PrimaryColorPalette;
  customColors: CustomColorPalette;
  savedCustomPalette: CustomColorPalette;
  swatches: string[];
  customPresets: ThemePreset[];
  sidebarCollapsed: boolean;

  toggleTheme: () => void;
  setTheme: (theme: SupportedTheme) => void;
  toggleLanguage: () => void;
  setLanguage: (lang: SupportedLanguage) => void;
  setFontSize: (size: number) => void;
  setFontFamily: (font: SupportedFontFamily) => void;
  setPrimaryColor: (color: PrimaryColorPalette) => void;
  setElementColor: (element: keyof CustomColorPalette, color: string) => void;
  autoBalancePaletteContrast: () => void;
  addCustomSwatch: (hex: string) => void;
  removeCustomSwatch: (hex: string) => void;
  addCustomPreset: (name: string, accent?: string, basePalette?: CustomColorPalette) => void;
  removeCustomPreset: (id: string) => void;
  copyPresetPalette: (source: 'light' | 'dark') => void;
  applyColorPreset: (presetId: string) => void;
  resetColorsToDefault: () => void;
  toggleSidebarCollapsed: () => void;
  setSidebarCollapsed: (collapsed: boolean) => void;
  resetUIStore: () => void;
}

export const useUIStore = create<UIState>()(
  persist(
    (set) => ({
      theme: 'light',
      language: 'ar',
      fontSize: 16,
      fontFamily: 'Cairo',
      primaryColor: 'clonebox',
      customColors: { ...DEFAULT_LIGHT_PALETTE },
      savedCustomPalette: { ...DEFAULT_LIGHT_PALETTE },
      swatches: [...DEFAULT_SWATCHES],
      customPresets: [],
      sidebarCollapsed: false,

      toggleTheme: () =>
        set((state) => {
          const newTheme: SupportedTheme = state.theme === 'dark' ? 'light' : 'dark';
          const allPresets = [...THEME_PRESETS, ...state.customPresets];
          const activePreset = getActivePreset(
            allPresets,
            state.primaryColor,
            state.customColors?.primaryAccent
          );
          const palette =
            newTheme === 'dark' ? { ...activePreset.dark } : { ...activePreset.light };
          return {
            theme: newTheme,
            customColors: palette,
          };
        }),

      setTheme: (theme) =>
        set((state) => {
          const allPresets = [...THEME_PRESETS, ...state.customPresets];
          const activePreset = getActivePreset(
            allPresets,
            state.primaryColor,
            state.customColors?.primaryAccent
          );
          let palette = state.customColors;
          if (theme === 'dark') {
            palette = { ...activePreset.dark };
          } else if (theme === 'light') {
            palette = { ...activePreset.light };
          } else if (theme === 'custom') {
            palette = ensureSmartPaletteContrast({ ...state.savedCustomPalette });
          }
          return {
            theme,
            customColors: palette,
          };
        }),

      toggleLanguage: () =>
        set((state) => ({ language: state.language === 'ar' ? 'en' : 'ar' })),

      setLanguage: (language) => set({ language }),
      setFontSize: (fontSize) => set({ fontSize }),
      setFontFamily: (fontFamily) => set({ fontFamily }),
      setPrimaryColor: (primaryColor) => set({ primaryColor }),

      setElementColor: (element, color) =>
        set((state) => {
          const base = state.theme === 'custom' ? state.savedCustomPalette : state.customColors;
          const rawPalette: CustomColorPalette = {
            ...base,
            [element]: color,
          };
          const updatedPalette = ensureSmartPaletteContrast(rawPalette, element);
          return {
            theme: 'custom',
            customColors: updatedPalette,
            savedCustomPalette: updatedPalette,
          };
        }),

      autoBalancePaletteContrast: () =>
        set((state) => {
          const current = state.customColors || DEFAULT_LIGHT_PALETTE;
          const isDark = calculateLuminance(current.canvasBg) < 0.5;
          const tinted = createTintedPalette(current.primaryAccent || '#00A0FF');
          const reference = isDark ? tinted.dark : tinted.light;
          const balanced = ensureSmartPaletteContrast(
            {
              canvasBg: current.canvasBg,
              cardBg:
                Math.abs(calculateLuminance(current.canvasBg) - calculateLuminance(current.cardBg)) <
                0.03
                  ? reference.cardBg
                  : current.cardBg,
              cardBorder: reference.cardBorder,
              titleColor: current.titleColor,
              mutedColor: current.mutedColor,
              primaryAccent: current.primaryAccent,
            },
            'canvasBg'
          );
          return {
            customColors: balanced,
            savedCustomPalette: balanced,
          };
        }),

      addCustomSwatch: (hex) =>
        set((state) => {
          const cleanHex = hex.trim();
          if (!cleanHex || state.swatches.includes(cleanHex)) return state;
          return { swatches: [cleanHex, ...state.swatches] };
        }),

      removeCustomSwatch: (hex) =>
        set((state) => ({
          swatches: state.swatches.filter((s) => s.toLowerCase() !== hex.toLowerCase()),
        })),

      addCustomPreset: (name, accent, basePalette) =>
        set((state) => {
          const trimmed = name.trim();
          if (!trimmed) return state;
          const rawAccent = (accent || state.customColors?.primaryAccent || '#00A0FF').trim();
          const chosenAccent = (
            rawAccent.startsWith('#') ? rawAccent : `#${rawAccent}`
          ).toUpperCase();
          const generated = createTintedPalette(chosenAccent);

          const isExplicitCustomSameAccent =
            state.theme === 'custom' &&
            Boolean(basePalette) &&
            basePalette!.primaryAccent?.toLowerCase() === chosenAccent.toLowerCase();

          const isCustomSurfaceDark = basePalette
            ? calculateLuminance(basePalette.canvasBg) < 0.5
            : false;

          const id = `custom_${Date.now()}`;
          const newPreset: ThemePreset = {
            id,
            nameAr: trimmed,
            nameEn: trimmed,
            accent: chosenAccent,
            dark:
              isExplicitCustomSameAccent && isCustomSurfaceDark && basePalette
                ? ensureSmartPaletteContrast({ ...basePalette, primaryAccent: chosenAccent })
                : generated.dark,
            light:
              isExplicitCustomSameAccent && !isCustomSurfaceDark && basePalette
                ? ensureSmartPaletteContrast({ ...basePalette, primaryAccent: chosenAccent })
                : generated.light,
          };

          const isDark = isDarkTheme(state.theme, state.customColors?.canvasBg);
          const targetPalette = isDark ? { ...newPreset.dark } : { ...newPreset.light };

          return {
            customPresets: [...state.customPresets, newPreset],
            primaryColor: id as PrimaryColorPalette,
            customColors: targetPalette,
            savedCustomPalette: targetPalette,
          };
        }),

      removeCustomPreset: (id) =>
        set((state) => ({
          customPresets: state.customPresets.filter((p) => p.id !== id),
        })),

      copyPresetPalette: (source) =>
        set(() => {
          const palette =
            source === 'light' ? { ...DEFAULT_LIGHT_PALETTE } : { ...DEFAULT_DARK_PALETTE };
          return {
            theme: 'custom',
            customColors: { ...palette },
            savedCustomPalette: { ...palette },
          };
        }),

      applyColorPreset: (presetId) =>
        set((state) => {
          const allPresets = [...THEME_PRESETS, ...state.customPresets];
          const rawPreset = allPresets.find((p) => p.id === presetId);
          if (!rawPreset) return state;

          const preset = sanitizePreset(rawPreset);
          const isDark = isDarkTheme(state.theme, state.customColors?.canvasBg);
          const targetPalette: CustomColorPalette = isDark
            ? { ...preset.dark }
            : { ...preset.light };

          return {
            theme: state.theme === 'custom' ? (isDark ? 'dark' : 'light') : state.theme,
            primaryColor: preset.id as PrimaryColorPalette,
            customColors: targetPalette,
            savedCustomPalette: targetPalette,
            customPresets: state.customPresets.map((p) =>
              p.id === preset.id ? sanitizePreset(p) : p
            ),
          };
        }),

      resetColorsToDefault: () =>
        set(() => ({
          theme: 'light',
          primaryColor: 'clonebox',
          customColors: { ...DEFAULT_LIGHT_PALETTE },
          savedCustomPalette: { ...DEFAULT_LIGHT_PALETTE },
        })),

      toggleSidebarCollapsed: () =>
        set((state) => ({ sidebarCollapsed: !state.sidebarCollapsed })),
      setSidebarCollapsed: (sidebarCollapsed) => set({ sidebarCollapsed }),

      resetUIStore: () =>
        set(() => ({
          theme: 'light',
          language: 'ar',
          fontSize: 16,
          fontFamily: 'Cairo',
          primaryColor: 'clonebox',
          customColors: { ...DEFAULT_LIGHT_PALETTE },
          savedCustomPalette: { ...DEFAULT_LIGHT_PALETTE },
          swatches: [...DEFAULT_SWATCHES],
          customPresets: [],
          sidebarCollapsed: false,
        })),
    }),
    {
      name: 'clonebox-ui-preferences',
      version: 1,
    }
  )
);
