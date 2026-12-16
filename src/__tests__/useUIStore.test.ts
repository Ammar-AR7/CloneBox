import { beforeEach, describe, expect, it } from 'vitest';
import {
  DEFAULT_DARK_PALETTE,
  DEFAULT_LIGHT_PALETTE,
  THEME_PRESETS,
  calculateLuminance,
  createTintedPalette,
  ensureSmartPaletteContrast,
  getContrastRatio,
  getPaletteContrastReport,
  useUIStore,
  type CustomColorPalette,
} from '@/core/store/useUIStore';

describe('useUIStore & Color Contrast Engine', () => {
  beforeEach(() => {
    useUIStore.getState().resetUIStore();
  });

  it('defaults to Light Mode, Arabic RTL, and CloneBox Logo Blue (#00A0FF)', () => {
    const state = useUIStore.getState();
    expect(state.theme).toBe('light');
    expect(state.language).toBe('ar');
    expect(state.primaryColor).toBe('clonebox');
    expect(state.customColors).toEqual(DEFAULT_LIGHT_PALETTE);
    expect(state.customColors.primaryAccent).toBe('#00A0FF');
    expect(DEFAULT_LIGHT_PALETTE).toEqual({
      canvasBg: '#F3F7FC',
      cardBg: '#FFFFFF',
      cardBorder: '#DDE7F3',
      titleColor: '#0E284D',
      mutedColor: '#475E7A',
      primaryAccent: '#00A0FF',
    });

    const cloneboxPreset = THEME_PRESETS.find((p) => p.id === 'clonebox');
    expect(cloneboxPreset).toBeDefined();
    expect(cloneboxPreset?.accent).toBe('#00A0FF');
  });

  it('computes accurate WCAG 2.1 contrast ratios via getContrastRatio', () => {
    expect(getContrastRatio('#000000', '#FFFFFF')).toBeCloseTo(21, 2);
    expect(getContrastRatio('#FFFFFF', '#FFFFFF')).toBeCloseTo(1, 2);

    const lightTitleContrast = getContrastRatio(
      DEFAULT_LIGHT_PALETTE.titleColor,
      DEFAULT_LIGHT_PALETTE.cardBg
    );
    expect(lightTitleContrast).toBeGreaterThanOrEqual(7.0);

    const darkTitleContrast = getContrastRatio(
      DEFAULT_DARK_PALETTE.titleColor,
      DEFAULT_DARK_PALETTE.cardBg
    );
    expect(darkTitleContrast).toBeGreaterThanOrEqual(7.0);
  });

  it('auto-calibrates low-contrast palettes via ensureSmartPaletteContrast', () => {
    // Broken light palette: white title & white muted on white card + dark border
    const brokenLight: CustomColorPalette = {
      canvasBg: '#F5F7FA',
      cardBg: '#FFFFFF',
      cardBorder: '#111111',
      titleColor: '#F8FAFC',
      mutedColor: '#FFFFFF',
      primaryAccent: '#FFFFFF',
    };

    const fixedLight = ensureSmartPaletteContrast(brokenLight, 'cardBg');
    expect(getContrastRatio(fixedLight.titleColor, fixedLight.cardBg)).toBeGreaterThanOrEqual(4.5);
    expect(getContrastRatio(fixedLight.mutedColor, fixedLight.cardBg)).toBeGreaterThanOrEqual(3.0);
    expect(getContrastRatio(fixedLight.primaryAccent, fixedLight.cardBg)).toBeGreaterThanOrEqual(2.4);
    expect(calculateLuminance(fixedLight.cardBorder)).toBeGreaterThan(0.45);

    // Broken dark palette with canvasBg change and polarity mismatch
    const brokenDark: CustomColorPalette = {
      canvasBg: '#07111F',
      cardBg: '#FFFFFF',
      cardBorder: '#0E1C30',
      titleColor: '#090D16',
      mutedColor: '#0F172A',
      primaryAccent: '#0A0A0A',
    };

    const fixedDark = ensureSmartPaletteContrast(brokenDark, 'canvasBg');
    expect(calculateLuminance(fixedDark.cardBg)).toBeLessThan(0.5);
    expect(getContrastRatio(fixedDark.titleColor, fixedDark.cardBg)).toBeGreaterThanOrEqual(4.5);
    expect(getContrastRatio(fixedDark.mutedColor, fixedDark.cardBg)).toBeGreaterThanOrEqual(3.0);
    expect(getPaletteContrastReport(fixedDark).grade).not.toBe('Auto-Calibrated');
  });

  it('creates harmonized light and dark palettes via createTintedPalette', () => {
    const tinted = createTintedPalette('#10B981');

    expect(calculateLuminance(tinted.light.canvasBg)).toBeGreaterThan(0.7);
    expect(calculateLuminance(tinted.light.cardBg)).toBeGreaterThan(0.8);
    expect(getContrastRatio(tinted.light.titleColor, tinted.light.cardBg)).toBeGreaterThanOrEqual(4.5);
    expect(getContrastRatio(tinted.light.mutedColor, tinted.light.cardBg)).toBeGreaterThanOrEqual(3.2);

    expect(calculateLuminance(tinted.dark.canvasBg)).toBeLessThan(0.2);
    expect(calculateLuminance(tinted.dark.cardBg)).toBeLessThan(0.25);
    expect(getContrastRatio(tinted.dark.titleColor, tinted.dark.cardBg)).toBeGreaterThanOrEqual(4.5);
    expect(getContrastRatio(tinted.dark.mutedColor, tinted.dark.cardBg)).toBeGreaterThanOrEqual(3.2);
  });

  it('switches themes via setTheme and toggleTheme', () => {
    const store = useUIStore.getState();

    store.toggleTheme();
    expect(useUIStore.getState().theme).toBe('dark');
    expect(useUIStore.getState().customColors).toEqual(DEFAULT_DARK_PALETTE);

    store.toggleTheme();
    expect(useUIStore.getState().theme).toBe('light');
    expect(useUIStore.getState().customColors).toEqual(DEFAULT_LIGHT_PALETTE);

    store.setElementColor('primaryAccent', '#8B5CF6');
    expect(useUIStore.getState().theme).toBe('custom');

    store.setTheme('dark');
    expect(useUIStore.getState().theme).toBe('dark');
    expect(calculateLuminance(useUIStore.getState().customColors.canvasBg)).toBeLessThan(0.5);

    store.setTheme('light');
    expect(useUIStore.getState().theme).toBe('light');
    expect(calculateLuminance(useUIStore.getState().customColors.canvasBg)).toBeGreaterThan(0.5);

    store.setTheme('custom');
    expect(useUIStore.getState().theme).toBe('custom');
  });

  it('updates language between ar and en via setLanguage and toggleLanguage', () => {
    const store = useUIStore.getState();
    expect(store.language).toBe('ar');

    store.setLanguage('en');
    expect(useUIStore.getState().language).toBe('en');

    store.toggleLanguage();
    expect(useUIStore.getState().language).toBe('ar');

    store.setLanguage('en');
    expect(useUIStore.getState().language).toBe('en');
  });

  it('adds and removes custom presets via addCustomPreset and removeCustomPreset', () => {
    const store = useUIStore.getState();
    expect(store.customPresets).toHaveLength(0);

    // Blank name should be ignored
    store.addCustomPreset('   ', '#FF5500');
    expect(useUIStore.getState().customPresets).toHaveLength(0);

    store.addCustomPreset('Ocean Neon', '#06B6D4');
    const afterAdd = useUIStore.getState();
    expect(afterAdd.customPresets).toHaveLength(1);
    const created = afterAdd.customPresets[0];
    expect(created.nameEn).toBe('Ocean Neon');
    expect(created.nameAr).toBe('Ocean Neon');
    expect(created.accent).toBe('#06B6D4');
    expect(afterAdd.primaryColor).toBe(created.id);
    expect(calculateLuminance(created.light.cardBg)).toBeGreaterThan(0.5);
    expect(calculateLuminance(created.dark.cardBg)).toBeLessThan(0.5);

    store.removeCustomPreset(created.id);
    expect(useUIStore.getState().customPresets).toHaveLength(0);
  });
});
