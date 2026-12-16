import React, { useState } from 'react';
import {
  Check,
  CheckCircle2,
  Globe,
  Moon,
  Palette,
  Pipette,
  Plus,
  RotateCcw,
  Sparkles,
  Sun,
  Type,
  X,
} from 'lucide-react';
import { Badge, Button, Card, Input, Modal } from '@/shared/ui';
import {
  DEFAULT_SWATCHES,
  THEME_PRESETS,
  getAccessibleTextOnBg,
  getPaletteContrastReport,
  isDarkTheme,
  useUIStore,
  type CustomColorPalette,
  type SupportedFontFamily,
} from '@/core/store/useUIStore';

const TOKEN_DEFINITIONS: Array<{
  key: keyof CustomColorPalette;
  ar: string;
  en: string;
  descAr: string;
  descEn: string;
}> = [
  {
    key: 'canvasBg',
    ar: 'خلفية اللوحة',
    en: 'Canvas Bg',
    descAr: 'لون الخلفية الرئيسية للتطبيق',
    descEn: 'Main workspace backdrop color',
  },
  {
    key: 'cardBg',
    ar: 'خلفية البطاقات',
    en: 'Card Surface',
    descAr: 'خلفية البطاقات والنوافذ المنبثقة',
    descEn: 'Card and modal surface background',
  },
  {
    key: 'cardBorder',
    ar: 'حدود البطاقات',
    en: 'Card Border',
    descAr: 'لون الخطوط الفاصلة وحدود العناصر',
    descEn: 'Subtle divider and border stroke',
  },
  {
    key: 'titleColor',
    ar: 'لون العناوين',
    en: 'Title Text',
    descAr: 'لون العناوين والنصوص الأساسية',
    descEn: 'Primary headings and body ink',
  },
  {
    key: 'mutedColor',
    ar: 'النصوص الثانوية',
    en: 'Muted Text',
    descAr: 'لون الأوصاف والتسميات المساعدة',
    descEn: 'Subtitles, hints, and secondary labels',
  },
  {
    key: 'primaryAccent',
    ar: 'اللون الأساسي',
    en: 'Primary Accent',
    descAr: 'لون الأزرار والعناصر النشطة',
    descEn: 'Buttons, active tabs, and highlights',
  },
];

const FONT_FAMILIES: Array<{
  id: SupportedFontFamily;
  sample: string;
  tagAr: string;
  tagEn: string;
}> = [
  { id: 'Cairo', sample: 'CloneBox — استنساخ ذكي', tagAr: 'عربي / إنجليزي (افتراضي)', tagEn: 'AR / EN (Default)' },
  { id: 'Tajawal', sample: 'CloneBox — أداء سريع', tagAr: 'عربي عصري', tagEn: 'Modern Arabic' },
  { id: 'Almarai', sample: 'CloneBox — وضوح تام', tagAr: 'عربي هندسي', tagEn: 'Geometric Arabic' },
  { id: 'Inter', sample: 'CloneBox — Precision UI', tagAr: 'إنجليزي تقني', tagEn: 'Technical Sans' },
  { id: 'Roboto', sample: 'CloneBox — Clean Desktop', tagAr: 'كلاسيكي متوازن', tagEn: 'Balanced Sans' },
  { id: 'Plus Jakarta Sans', sample: 'CloneBox — Modern Studio', tagAr: 'عصري أنيق', tagEn: 'Modern Geometric' },
];

const FONT_SIZES = [13, 14, 15, 16, 17, 18] as const;

export const VisualIdentityStudio: React.FC = () => {
  const {
    theme,
    setTheme,
    language,
    setLanguage,
    fontSize,
    setFontSize,
    fontFamily,
    setFontFamily,
    primaryColor,
    customColors,
    setElementColor,
    autoBalancePaletteContrast,
    swatches,
    addCustomSwatch,
    removeCustomSwatch,
    customPresets,
    addCustomPreset,
    removeCustomPreset,
    copyPresetPalette,
    applyColorPreset,
    resetColorsToDefault,
  } = useUIStore();

  const isRtl = language === 'ar';
  const isDark = isDarkTheme(theme, customColors?.canvasBg);
  const contrastReport = getPaletteContrastReport(customColors);

  const [activeToken, setActiveToken] = useState<keyof CustomColorPalette>('primaryAccent');
  const [hexDraft, setHexDraft] = useState<string>(customColors.primaryAccent);
  const [isSavePresetOpen, setIsSavePresetOpen] = useState(false);
  const [presetNameDraft, setPresetNameDraft] = useState('');
  const [presetAccentDraft, setPresetAccentDraft] = useState(customColors.primaryAccent);

  const activeTokenValue = customColors[activeToken] || '#00A0FF';

  const handleSelectToken = (tokenKey: keyof CustomColorPalette) => {
    setActiveToken(tokenKey);
    setHexDraft(customColors[tokenKey] || '#00A0FF');
  };

  const handleApplyColor = (hex: string) => {
    const clean = hex.trim().startsWith('#') ? hex.trim() : `#${hex.trim()}`;
    setHexDraft(clean.toUpperCase());
    if (/^#([0-9A-Fa-f]{3}|[0-9A-Fa-f]{6})$/.test(clean)) {
      setElementColor(activeToken, clean.toUpperCase());
    }
  };

  const handleSaveCustomPreset = () => {
    if (!presetNameDraft.trim()) return;
    addCustomPreset(presetNameDraft.trim(), presetAccentDraft, customColors);
    setPresetNameDraft('');
    setIsSavePresetOpen(false);
  };

  const isDefaultSwatch = (hex: string) =>
    DEFAULT_SWATCHES.some((s) => s.toLowerCase() === hex.toLowerCase());

  const allPresets = [...THEME_PRESETS, ...customPresets];
  const hasDirectPresetMatch = allPresets.some((p) => p.id === primaryColor);

  return (
    <div className="space-y-4">
      {/* 1. Theme Mode & Presets */}
      <Card className="p-4 sm:p-5 space-y-5">
        <div className="flex flex-wrap items-center justify-between gap-2">
          <div className="flex items-center gap-2.5 min-w-0">
            <div className="w-9 h-9 rounded-xl bg-[#00A0FF]/12 border border-[#00A0FF]/25 flex items-center justify-center text-[var(--color-primary,#00A0FF)] shrink-0">
              <Palette className="w-4 h-4" />
            </div>
            <div className="min-w-0">
              <h2 className="text-sm sm:text-base font-bold text-[var(--color-title,#0E284D)] truncate">
                {isRtl ? 'الهوية البصرية واستوديو الألوان' : 'Visual Identity & Color Studio'}
              </h2>
              <p className="text-xs text-[var(--color-muted,#475E7A)] truncate">
                {isRtl
                  ? 'اختر نمط المظهر أو صمّم لوحة ألوانك الخاصة مع موازنة التباين الذكية.'
                  : 'Choose a theme mode, preset palette, or customize all 6 UI color tokens.'}
              </p>
            </div>
          </div>

          <Button variant="outline" size="sm" onClick={resetColorsToDefault}>
            <RotateCcw className="w-3.5 h-3.5" />
            <span>{isRtl ? 'استعادة الافتراضي' : 'Reset Default'}</span>
          </Button>
        </div>

        {/* Theme Mode Selector */}
        <div className="space-y-2">
          <label className="text-xs font-bold text-[var(--color-title,#0E284D)] block">
            {isRtl ? 'وضع المظهر (Theme Mode):' : 'Theme Mode:'}
          </label>
          <div className="grid grid-cols-1 sm:grid-cols-3 gap-2.5">
            {(
              [
                {
                  id: 'light',
                  icon: Sun,
                  iconColor: 'text-amber-500',
                  ar: 'الوضع الفاتح (الافتراضي Light)',
                  en: 'Light Mode (Default)',
                },
                {
                  id: 'dark',
                  icon: Moon,
                  iconColor: 'text-indigo-400',
                  ar: 'الوضع الداكن (Dark)',
                  en: 'Dark Mode',
                },
                {
                  id: 'custom',
                  icon: Sparkles,
                  iconColor: 'text-emerald-500',
                  ar: 'مخصص (Custom)',
                  en: 'Custom Studio',
                },
              ] as const
            ).map((mode) => {
              const Icon = mode.icon;
              const selected = theme === mode.id;
              return (
                <button
                  key={mode.id}
                  type="button"
                  onClick={() => setTheme(mode.id)}
                  className={`p-3 rounded-xl border text-xs font-bold flex items-center justify-center gap-2 transition-all ${
                    selected
                      ? 'border-[var(--color-primary,#00A0FF)] bg-[#00A0FF]/12 text-[var(--color-primary,#00A0FF)] shadow-xs'
                      : 'border-[var(--surface-border,#DDE7F3)] bg-[var(--background,#F3F7FC)]/50 dark:bg-slate-900/40 text-[var(--color-title,#0E284D)] hover:border-[var(--color-primary,#00A0FF)]/50'
                  }`}
                >
                  <Icon className={`w-4 h-4 shrink-0 ${mode.iconColor}`} />
                  <span className="truncate">{isRtl ? mode.ar : mode.en}</span>
                </button>
              );
            })}
          </div>
        </div>

        {/* Preset Palette Grid */}
        <div className="space-y-2.5">
          <div className="flex flex-wrap items-center justify-between gap-2">
            <label className="text-xs font-bold text-[var(--color-title,#0E284D)]">
              {isRtl ? 'قوالب الألوان المنسجمة:' : 'Preset Color Palettes:'}
            </label>
            <Button
              variant="outline"
              size="sm"
              onClick={() => {
                setPresetAccentDraft(customColors.primaryAccent || '#00A0FF');
                setIsSavePresetOpen(true);
              }}
              className="h-8 text-xs border-[#00A0FF]/35 text-[var(--color-primary,#00A0FF)] bg-[#00A0FF]/8"
            >
              <Plus className="w-3.5 h-3.5" />
              <span>{isRtl ? 'حفظ كقالب مخصص' : 'Save as Custom Preset'}</span>
            </Button>
          </div>

          <div className="grid grid-cols-2 sm:grid-cols-4 lg:grid-cols-7 gap-2">
            {THEME_PRESETS.map((preset) => {
              const isSelected = hasDirectPresetMatch
                ? primaryColor === preset.id
                : customColors.primaryAccent.toLowerCase() === preset.accent.toLowerCase();
              const isLogoPreset = preset.id === 'clonebox';

              return (
                <button
                  key={preset.id}
                  type="button"
                  onClick={() => applyColorPreset(preset.id)}
                  style={
                    isSelected
                      ? {
                          borderColor: preset.accent,
                          backgroundColor: `${preset.accent}15`,
                        }
                      : undefined
                  }
                  className={`p-2.5 rounded-xl border text-xs font-bold flex flex-col items-center gap-1.5 transition-all text-center relative group ${
                    isSelected
                      ? 'shadow-xs'
                      : 'border-[var(--surface-border,#DDE7F3)] bg-[var(--background,#F3F7FC)]/40 dark:bg-slate-900/40 hover:border-[var(--color-primary,#00A0FF)]/50'
                  }`}
                >
                  {isLogoPreset && (
                    <span className="text-[9px] font-black px-1.5 py-0.2 rounded-full bg-[#00A0FF]/15 text-[#0086D9] dark:text-[#60C8FF]">
                      {isRtl ? 'لون الشعار' : 'Logo'}
                    </span>
                  )}
                  <div
                    className="w-6 h-6 rounded-full shadow-xs flex items-center justify-center transition-transform group-hover:scale-110"
                    style={{ backgroundColor: preset.accent }}
                  >
                    {isSelected && (
                      <Check
                        className="w-3.5 h-3.5"
                        style={{ color: getAccessibleTextOnBg(preset.accent) }}
                      />
                    )}
                  </div>
                  <span
                    className="text-[11px] line-clamp-1"
                    style={{ color: isSelected ? preset.accent : undefined }}
                  >
                    {isRtl ? preset.nameAr : preset.nameEn}
                  </span>
                </button>
              );
            })}

            {customPresets.map((preset) => {
              const isSelected = hasDirectPresetMatch
                ? primaryColor === preset.id
                : customColors.primaryAccent.toLowerCase() === preset.accent.toLowerCase();

              return (
                <div
                  key={preset.id}
                  role="button"
                  tabIndex={0}
                  onClick={() => applyColorPreset(preset.id)}
                  onKeyDown={(e) => {
                    if (e.key === 'Enter' || e.key === ' ') {
                      e.preventDefault();
                      applyColorPreset(preset.id);
                    }
                  }}
                  style={
                    isSelected
                      ? {
                          borderColor: preset.accent,
                          backgroundColor: `${preset.accent}15`,
                        }
                      : undefined
                  }
                  className={`p-2.5 rounded-xl border text-xs font-bold flex flex-col items-center justify-center gap-1.5 transition-all text-center relative group cursor-pointer ${
                    isSelected
                      ? 'shadow-xs'
                      : 'border-[var(--surface-border,#DDE7F3)] bg-[var(--background,#F3F7FC)]/40 dark:bg-slate-900/40 hover:border-[var(--color-primary,#00A0FF)]/50'
                  }`}
                >
                  <div
                    className="w-6 h-6 rounded-full shadow-xs flex items-center justify-center"
                    style={{ backgroundColor: preset.accent }}
                  >
                    {isSelected && (
                      <Check
                        className="w-3.5 h-3.5"
                        style={{ color: getAccessibleTextOnBg(preset.accent) }}
                      />
                    )}
                  </div>
                  <span
                    className="text-[11px] line-clamp-1"
                    style={{ color: isSelected ? preset.accent : undefined }}
                  >
                    {isRtl ? preset.nameAr : preset.nameEn}
                  </span>
                  <button
                    type="button"
                    onClick={(e) => {
                      e.stopPropagation();
                      removeCustomPreset(preset.id);
                    }}
                    title={isRtl ? 'حذف القالب المخصص' : 'Delete custom preset'}
                    aria-label={isRtl ? 'حذف القالب المخصص' : 'Delete custom preset'}
                    className="absolute -top-1.5 -end-1.5 w-4 h-4 rounded-full bg-rose-600 text-white flex items-center justify-center opacity-90 sm:opacity-0 sm:group-hover:opacity-100 transition-opacity shadow-xs"
                  >
                    <X className="w-2.5 h-2.5" />
                  </button>
                </div>
              );
            })}
          </div>
        </div>
      </Card>

      {/* 2. 6-Token Custom Color Studio + WCAG Contrast */}
      <Card className="p-4 sm:p-5 space-y-4">
        <div className="flex flex-col sm:flex-row sm:items-center justify-between gap-2.5">
          <div className="space-y-1 min-w-0">
            <div className="flex flex-wrap items-center gap-2">
              <h3 className="text-sm font-bold text-[var(--color-title,#0E284D)] flex items-center gap-1.5">
                <Pipette className="w-4 h-4 text-[var(--color-primary,#00A0FF)]" />
                <span>{isRtl ? 'محرر الـ 6 ألوان المخصصة (6-Token Studio)' : '6-Token Custom Color Studio'}</span>
              </h3>

              <Badge
                variant={
                  contrastReport.grade === 'AAA'
                    ? 'success'
                    : contrastReport.grade === 'AA'
                      ? 'primary'
                      : 'warning'
                }
              >
                <CheckCircle2 className="w-3 h-3" />
                <span>
                  {`WCAG ${contrastReport.grade} • ${contrastReport.titleRatio}:1`}
                </span>
              </Badge>
            </div>
            <p className="text-[11px] text-[var(--color-muted,#475E7A)]">
              {isRtl
                ? `تباين العناوين ${contrastReport.titleRatio}:1 | النصوص الفرعية ${contrastReport.mutedRatio}:1 | اللون المميز ${contrastReport.accentRatio}:1`
                : `Title ${contrastReport.titleRatio}:1 | Muted ${contrastReport.mutedRatio}:1 | Accent ${contrastReport.accentRatio}:1`}
            </p>
          </div>

          <div className="flex flex-wrap items-center gap-1.5">
            <Button
              variant="outline"
              size="sm"
              onClick={autoBalancePaletteContrast}
              className="h-8 text-xs border-[#00A0FF]/40 bg-[#00A0FF]/10 text-[var(--color-primary,#00A0FF)]"
            >
              <Sparkles className="w-3.5 h-3.5" />
              <span>{isRtl ? 'موازنة التباين الذكية' : 'Smart Contrast Balance'}</span>
            </Button>
            <Button
              variant="outline"
              size="sm"
              onClick={() => copyPresetPalette('light')}
              className="h-8 text-xs"
            >
              <Sun className="w-3.5 h-3.5 text-amber-500" />
              <span>{isRtl ? 'بذرة فاتحة' : 'Seed Light'}</span>
            </Button>
            <Button
              variant="outline"
              size="sm"
              onClick={() => copyPresetPalette('dark')}
              className="h-8 text-xs"
            >
              <Moon className="w-3.5 h-3.5 text-indigo-400" />
              <span>{isRtl ? 'بذرة داكنة' : 'Seed Dark'}</span>
            </Button>
          </div>
        </div>

        {/* 6 Token Selector Cards */}
        <div className="grid grid-cols-2 sm:grid-cols-3 lg:grid-cols-6 gap-2">
          {TOKEN_DEFINITIONS.map((tok) => {
            const val = customColors[tok.key] || '#00A0FF';
            const active = activeToken === tok.key;
            return (
              <button
                key={tok.key}
                type="button"
                onClick={() => handleSelectToken(tok.key)}
                className={`p-2.5 rounded-xl border text-start transition-all space-y-1.5 min-w-0 ${
                  active
                    ? 'border-[var(--color-primary,#00A0FF)] bg-[#00A0FF]/10 ring-2 ring-[#00A0FF]/20'
                    : 'border-[var(--surface-border,#DDE7F3)] bg-[var(--background,#F3F7FC)]/40 dark:bg-slate-900/40 hover:border-[var(--color-primary,#00A0FF)]/50'
                }`}
              >
                <div className="flex items-center justify-between gap-1.5">
                  <span
                    className="w-4 h-4 rounded-full border border-black/15 shrink-0"
                    style={{ backgroundColor: val }}
                  />
                  <span className="text-[10px] font-mono text-[var(--color-muted,#475E7A)] truncate">
                    {val}
                  </span>
                </div>
                <span className="block text-xs font-bold text-[var(--color-title,#0E284D)] truncate">
                  {isRtl ? tok.ar : tok.en}
                </span>
              </button>
            );
          })}
        </div>

        {/* Active Token Color Picker + Swatches */}
        <div className="rounded-xl border border-[var(--surface-border,#DDE7F3)] bg-[var(--background,#F3F7FC)]/50 dark:bg-slate-900/40 p-3.5 space-y-3">
          <div className="flex flex-wrap items-center justify-between gap-3">
            <div className="min-w-0">
              <p className="text-xs font-bold text-[var(--color-title,#0E284D)]">
                {(() => {
                  const def = TOKEN_DEFINITIONS.find((d) => d.key === activeToken);
                  return def ? (isRtl ? def.ar : def.en) : activeToken;
                })()}
              </p>
              <p className="text-[11px] text-[var(--color-muted,#475E7A)]">
                {(() => {
                  const def = TOKEN_DEFINITIONS.find((d) => d.key === activeToken);
                  return def ? (isRtl ? def.descAr : def.descEn) : '';
                })()}
              </p>
            </div>

            <div className="flex flex-wrap items-center gap-2">
              <input
                type="color"
                value={activeTokenValue}
                onChange={(e) => handleApplyColor(e.target.value)}
                aria-label="Color Picker"
                className="w-10 h-10 rounded-xl border border-[var(--surface-border,#DDE7F3)] cursor-pointer bg-transparent p-0.5"
              />
              <div className="w-28">
                <Input
                  value={hexDraft}
                  onChange={(e) => handleApplyColor(e.target.value)}
                  placeholder="#00A0FF"
                  className="font-mono text-xs h-10"
                />
              </div>
              <Button
                variant="outline"
                size="sm"
                onClick={() => addCustomSwatch(activeTokenValue)}
                className="h-10 text-xs"
              >
                <Plus className="w-3.5 h-3.5" />
                <span>{isRtl ? 'حفظ العينة' : 'Save Swatch'}</span>
              </Button>
            </div>
          </div>

          {/* Live Swatches */}
          <div className="flex flex-wrap items-center gap-2 pt-1">
            {swatches.map((hex, idx) => {
              const selected = activeTokenValue.toLowerCase() === hex.toLowerCase();
              const removable = !isDefaultSwatch(hex);
              return (
                <div key={`${hex}-${idx}`} className="relative group">
                  <button
                    type="button"
                    onClick={() => handleApplyColor(hex)}
                    title={hex}
                    style={{ backgroundColor: hex }}
                    className={`w-7 h-7 rounded-full border-2 flex items-center justify-center transition-transform hover:scale-110 ${
                      selected
                        ? 'border-[var(--color-title,#0E284D)] scale-110 shadow-xs'
                        : 'border-black/15 dark:border-white/20'
                    }`}
                  >
                    {selected && (
                      <Check
                        className="w-3.5 h-3.5"
                        style={{ color: getAccessibleTextOnBg(hex) }}
                      />
                    )}
                  </button>
                  {removable && (
                    <button
                      type="button"
                      onClick={() => removeCustomSwatch(hex)}
                      aria-label={`Remove ${hex}`}
                      className="absolute -top-1.5 -end-1.5 w-4 h-4 rounded-full bg-rose-600 text-white flex items-center justify-center opacity-90 sm:opacity-0 sm:group-hover:opacity-100 transition-opacity"
                    >
                      <X className="w-2.5 h-2.5" />
                    </button>
                  )}
                </div>
              );
            })}
          </div>
        </div>

        {/* Live Mini Preview */}
        <div
          className="rounded-xl border p-3.5 transition-colors"
          style={{
            backgroundColor: customColors.canvasBg,
            borderColor: customColors.cardBorder,
          }}
        >
          <div
            className="rounded-xl border p-3 flex flex-wrap items-center justify-between gap-3"
            style={{
              backgroundColor: customColors.cardBg,
              borderColor: customColors.cardBorder,
            }}
          >
            <div className="min-w-0">
              <p className="text-xs font-extrabold" style={{ color: customColors.titleColor }}>
                {isRtl ? 'معاينة فورية لتناسق الألوان' : 'Live Palette Contrast Preview'}
              </p>
              <p className="text-[11px]" style={{ color: customColors.mutedColor }}>
                {isRtl
                  ? 'هكذا تبدو البطاقات والعناوين والنصوص الثانوية في الوضع الحالي.'
                  : 'Preview of canvas, card surface, borders, titles, and muted text.'}
              </p>
            </div>
            <span
              className="px-3 py-1.5 rounded-lg text-xs font-bold shrink-0"
              style={{
                backgroundColor: customColors.primaryAccent,
                color: getAccessibleTextOnBg(customColors.primaryAccent),
              }}
            >
              {isRtl ? 'زر أساسي' : 'Primary Action'}
            </span>
          </div>
        </div>
      </Card>

      {/* 3. Typography & Locale */}
      <Card className="p-4 sm:p-5 space-y-4">
        <div className="flex items-center gap-2.5">
          <div className="w-9 h-9 rounded-xl bg-[#00A0FF]/12 border border-[#00A0FF]/25 flex items-center justify-center text-[var(--color-primary,#00A0FF)] shrink-0">
            <Type className="w-4 h-4" />
          </div>
          <div>
            <h3 className="text-sm font-bold text-[var(--color-title,#0E284D)]">
              {isRtl ? 'اللغة والخطوط وحجم النص' : 'Language, Typography & Font Scaling'}
            </h3>
            <p className="text-xs text-[var(--color-muted,#475E7A)]">
              {isRtl
                ? 'تبديل فوري بين العربية RTL والإنجليزية LTR مع ضبط عائلة الخط وحجمه.'
                : 'Switch seamlessly between Arabic RTL and English LTR, font family, and base size.'}
            </p>
          </div>
        </div>

        {/* Language */}
        <div className="grid grid-cols-1 sm:grid-cols-2 gap-2.5">
          <button
            type="button"
            onClick={() => setLanguage('ar')}
            className={`p-3 rounded-xl border flex items-center justify-between gap-2 transition-all ${
              language === 'ar'
                ? 'border-[var(--color-primary,#00A0FF)] bg-[#00A0FF]/12 text-[var(--color-primary,#00A0FF)]'
                : 'border-[var(--surface-border,#DDE7F3)] hover:border-[var(--color-primary,#00A0FF)]/50'
            }`}
          >
            <div className="flex items-center gap-2">
              <Globe className="w-4 h-4 shrink-0" />
              <span className="text-xs font-bold">العربية (RTL)</span>
            </div>
            {language === 'ar' && <Check className="w-4 h-4" />}
          </button>

          <button
            type="button"
            onClick={() => setLanguage('en')}
            className={`p-3 rounded-xl border flex items-center justify-between gap-2 transition-all ${
              language === 'en'
                ? 'border-[var(--color-primary,#00A0FF)] bg-[#00A0FF]/12 text-[var(--color-primary,#00A0FF)]'
                : 'border-[var(--surface-border,#DDE7F3)] hover:border-[var(--color-primary,#00A0FF)]/50'
            }`}
          >
            <div className="flex items-center gap-2">
              <Globe className="w-4 h-4 shrink-0" />
              <span className="text-xs font-bold">English (LTR)</span>
            </div>
            {language === 'en' && <Check className="w-4 h-4" />}
          </button>
        </div>

        {/* Font Family */}
        <div className="space-y-2">
          <label className="text-xs font-bold text-[var(--color-title,#0E284D)] block">
            {isRtl ? 'عائلة الخط (Font Family):' : 'Font Family:'}
          </label>
          <div className="grid grid-cols-1 sm:grid-cols-2 lg:grid-cols-3 gap-2">
            {FONT_FAMILIES.map((f) => {
              const selected = fontFamily === f.id;
              return (
                <button
                  key={f.id}
                  type="button"
                  onClick={() => setFontFamily(f.id)}
                  style={{ fontFamily: `'${f.id}', system-ui, sans-serif` }}
                  className={`p-2.5 rounded-xl border text-start transition-all space-y-0.5 ${
                    selected
                      ? 'border-[var(--color-primary,#00A0FF)] bg-[#00A0FF]/10'
                      : 'border-[var(--surface-border,#DDE7F3)] hover:border-[var(--color-primary,#00A0FF)]/50'
                  }`}
                >
                  <div className="flex items-center justify-between gap-2">
                    <span className="text-xs font-extrabold">{f.id}</span>
                    <Badge variant={selected ? 'primary' : 'neutral'} className="text-[10px]">
                      {isRtl ? f.tagAr : f.tagEn}
                    </Badge>
                  </div>
                  <p className="text-[11px] text-[var(--color-muted,#475E7A)] truncate">
                    {f.sample}
                  </p>
                </button>
              );
            })}
          </div>
        </div>

        {/* Font Size Slider & Pills */}
        <div className="space-y-2 pt-2 border-t border-[var(--surface-border,#DDE7F3)]">
          <div className="flex flex-wrap items-center justify-between gap-2">
            <label className="text-xs font-bold text-[var(--color-title,#0E284D)]">
              {isRtl ? 'حجم الخط الأساسي (13px – 18px):' : 'Base Font Size (13px – 18px):'}
            </label>
            <Badge variant="primary" className="tabular-nums">
              {fontSize} px
            </Badge>
          </div>

          <div className="flex flex-col sm:flex-row sm:items-center gap-3">
            <input
              type="range"
              min={13}
              max={18}
              step={1}
              value={fontSize}
              onChange={(e) => setFontSize(Number(e.target.value))}
              aria-label="Font size slider"
              className="flex-1 accent-[var(--color-primary,#00A0FF)] cursor-pointer"
            />
            <div className="flex flex-wrap items-center gap-1.5">
              {FONT_SIZES.map((sz) => (
                <button
                  key={sz}
                  type="button"
                  onClick={() => setFontSize(sz)}
                  className={`px-2.5 py-1 rounded-lg text-xs font-bold border tabular-nums transition-all ${
                    fontSize === sz
                      ? 'border-[var(--color-primary,#00A0FF)] bg-[var(--color-primary,#00A0FF)] text-white'
                      : 'border-[var(--surface-border,#DDE7F3)] text-[var(--color-muted,#475E7A)] hover:text-[var(--color-title,#0E284D)]'
                  }`}
                >
                  {sz}px
                </button>
              ))}
            </div>
          </div>
        </div>
      </Card>

      {/* Save Custom Preset Modal */}
      <Modal
        open={isSavePresetOpen}
        onClose={() => setIsSavePresetOpen(false)}
        title={isRtl ? 'حفظ لوحة الألوان كقالب مخصص' : 'Save Palette as Custom Preset'}
        description={
          isRtl
            ? 'أدخل اسماً مميزاً للقالب ليظهر في شبكة القوالب المحفوظة.'
            : 'Give your color palette a memorable name to reuse anytime.'
        }
        size="sm"
        footer={
          <>
            <Button variant="outline" onClick={() => setIsSavePresetOpen(false)}>
              {isRtl ? 'إلغاء' : 'Cancel'}
            </Button>
            <Button
              variant="primary"
              disabled={!presetNameDraft.trim()}
              onClick={handleSaveCustomPreset}
            >
              {isRtl ? 'حفظ القالب' : 'Save Preset'}
            </Button>
          </>
        }
      >
        <div className="space-y-3">
          <Input
            label={isRtl ? 'اسم القالب' : 'Preset Name'}
            value={presetNameDraft}
            onChange={(e) => setPresetNameDraft(e.target.value)}
            placeholder={isRtl ? 'مثال: أزرق ليلي مريح' : 'e.g. Midnight Ocean'}
          />
          <div className="flex items-center justify-between gap-3">
            <span className="text-xs font-semibold text-[var(--color-title,#0E284D)]">
              {isRtl ? 'اللون الأساسي للقالب:' : 'Preset Accent Color:'}
            </span>
            <div className="flex items-center gap-2">
              <input
                type="color"
                value={presetAccentDraft}
                onChange={(e) => setPresetAccentDraft(e.target.value.toUpperCase())}
                className="w-9 h-9 rounded-lg border border-[var(--surface-border,#DDE7F3)] cursor-pointer p-0.5"
              />
              <span className="text-xs font-mono text-[var(--color-muted,#475E7A)]">
                {presetAccentDraft}
              </span>
            </div>
          </div>
          {isDark && (
            <p className="text-[11px] text-[var(--color-muted,#475E7A)]">
              {isRtl
                ? 'سيتم حفظ نسختي الوضع الداكن والفاتح تلقائياً مع الحفاظ على تباين WCAG.'
                : 'Both dark and light variants will be generated with WCAG contrast safety.'}
            </p>
          )}
        </div>
      </Modal>
    </div>
  );
};
