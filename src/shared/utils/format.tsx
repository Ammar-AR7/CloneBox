import React from 'react';
import type { SupportedLanguage } from '@/core/store/useUIStore';
import { cn } from '@/shared/ui/cn';

export function resolveFormatLang(langOrRtl?: SupportedLanguage | boolean): SupportedLanguage {
  if (typeof langOrRtl === 'boolean') {
    return langOrRtl ? 'ar' : 'en';
  }
  if (langOrRtl === 'ar' || langOrRtl === 'en') {
    return langOrRtl;
  }
  if (typeof document !== 'undefined' && document.documentElement?.dir === 'rtl') {
    return 'ar';
  }
  return 'en';
}

export function formatBytes(
  bytes: number | undefined | null,
  langOrRtl?: SupportedLanguage | boolean
): string {
  const lang = resolveFormatLang(langOrRtl);
  if (bytes === undefined || bytes === null || !Number.isFinite(bytes) || bytes <= 0) {
    return lang === 'ar' ? '0 بايت' : '0 B';
  }
  const units =
    lang === 'ar' ? ['بايت', 'ك.ب', 'م.ب', 'ج.ب', 'ت.ب'] : ['B', 'KB', 'MB', 'GB', 'TB'];
  let val = bytes;
  let idx = 0;
  while (val >= 1024 && idx < units.length - 1) {
    val /= 1024;
    idx += 1;
  }
  const digits = idx === 0 || val >= 100 ? 0 : val >= 10 ? 1 : 2;
  return `${val.toFixed(digits)} ${units[idx]}`;
}

export function formatSpeedMbps(
  mbps: number | undefined | null,
  langOrRtl?: SupportedLanguage | boolean
): string {
  const lang = resolveFormatLang(langOrRtl);
  const safe = mbps !== undefined && mbps !== null && Number.isFinite(mbps) && mbps > 0 ? mbps : 0;
  const formatted = safe >= 100 ? safe.toFixed(0) : safe.toFixed(1);
  return lang === 'ar' ? `${formatted} م.ب/ث` : `${formatted} MB/s`;
}

export function formatEtaSeconds(
  etaSeconds: number | undefined | null,
  langOrRtl?: SupportedLanguage | boolean
): string {
  const lang = resolveFormatLang(langOrRtl);
  if (etaSeconds === undefined || etaSeconds === null || !Number.isFinite(etaSeconds) || etaSeconds < 0) {
    return '—';
  }
  const sec = Math.round(etaSeconds);
  if (sec < 60) {
    return lang === 'ar' ? `${sec} ث` : `${sec}s`;
  }
  const mins = Math.floor(sec / 60);
  const rem = sec % 60;
  return lang === 'ar' ? `${mins} د ${rem} ث` : `${mins}m ${rem}s`;
}

export interface BidiValueProps {
  children: React.ReactNode;
  className?: string;
}

export const BidiValue: React.FC<BidiValueProps> = ({ children, className }) => (
  <bdi
    dir="ltr"
    className={cn('inline-block [unicode-bidi:isolate] tabular-nums', className)}
  >
    {children}
  </bdi>
);

export interface BidiBytesProps {
  bytes: number | undefined | null;
  lang?: SupportedLanguage | boolean;
  className?: string;
}

export const BidiBytes: React.FC<BidiBytesProps> = ({ bytes, lang, className }) => (
  <BidiValue className={className}>{formatBytes(bytes, lang)}</BidiValue>
);

export interface BidiRatioProps {
  processed: number | undefined | null;
  total: number | undefined | null;
  lang?: SupportedLanguage | boolean;
  className?: string;
}

export const BidiRatio: React.FC<BidiRatioProps> = ({ processed, total, lang, className }) => (
  <bdi
    dir="ltr"
    className={cn('inline-flex items-center gap-1 [unicode-bidi:isolate] tabular-nums', className)}
  >
    <span>{formatBytes(processed, lang)}</span>
    <span>/</span>
    <span>{formatBytes(total, lang)}</span>
  </bdi>
);

export interface BidiSpeedProps {
  mbps: number | undefined | null;
  lang?: SupportedLanguage | boolean;
  className?: string;
}

export const BidiSpeed: React.FC<BidiSpeedProps> = ({ mbps, lang, className }) => (
  <BidiValue className={className}>{formatSpeedMbps(mbps, lang)}</BidiValue>
);
