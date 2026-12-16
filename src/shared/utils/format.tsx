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

export function formatBytesParts(
  bytes: number | undefined | null,
  langOrRtl?: SupportedLanguage | boolean
): { value: string; unit: string } {
  const lang = resolveFormatLang(langOrRtl);
  if (bytes === undefined || bytes === null || !Number.isFinite(bytes) || bytes <= 0) {
    return { value: '0', unit: lang === 'ar' ? 'بايت' : 'B' };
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
  return { value: val.toFixed(digits), unit: units[idx] };
}

export function formatBytes(
  bytes: number | undefined | null,
  langOrRtl?: SupportedLanguage | boolean
): string {
  const parts = formatBytesParts(bytes, langOrRtl);
  return `${parts.value} ${parts.unit}`;
}

export function formatSpeedParts(
  mbps: number | undefined | null,
  langOrRtl?: SupportedLanguage | boolean
): { value: string; unit: string } {
  const lang = resolveFormatLang(langOrRtl);
  const safe = mbps !== undefined && mbps !== null && Number.isFinite(mbps) && mbps > 0 ? mbps : 0;
  const formatted = safe >= 100 ? safe.toFixed(0) : safe.toFixed(1);
  return { value: formatted, unit: lang === 'ar' ? 'م.ب/ث' : 'MB/s' };
}

export function formatSpeedMbps(
  mbps: number | undefined | null,
  langOrRtl?: SupportedLanguage | boolean
): string {
  const parts = formatSpeedParts(mbps, langOrRtl);
  return `${parts.value} ${parts.unit}`;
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

export interface DurationSegment {
  value: string;
  unit: string;
}

export function getDurationSegments(params: {
  seconds?: number | null;
  ms?: number | null;
  lang?: SupportedLanguage | boolean;
  decimalUnderMinute?: boolean;
}): DurationSegment[] | null {
  const isAr = resolveFormatLang(params.lang) === 'ar';

  if (params.ms !== undefined && params.ms !== null) {
    if (!Number.isFinite(params.ms) || params.ms < 0) {
      return [{ value: '0', unit: isAr ? 'ث' : 's' }];
    }
    if (params.ms > 0 && params.ms < 1000) {
      return [
        { value: String(Math.round(params.ms)), unit: isAr ? 'مللي ث' : 'ms' },
      ];
    }
    const secFloat = params.ms / 1000;
    if (params.decimalUnderMinute && secFloat < 60) {
      return [{ value: secFloat.toFixed(1), unit: isAr ? 'ث' : 's' }];
    }
    const totalSec = params.ms === 0 ? 0 : Math.max(1, Math.round(secFloat));
    return getDurationSegments({ seconds: totalSec, lang: params.lang });
  }

  const seconds = params.seconds;
  if (seconds === undefined || seconds === null || !Number.isFinite(seconds) || seconds < 0) {
    return null;
  }
  if (seconds > 0 && seconds < 1) {
    return [{ value: '<1', unit: isAr ? 'ث' : 's' }];
  }
  const rounded = Math.round(seconds);
  if (rounded <= 0) {
    return [{ value: '0', unit: isAr ? 'ث' : 's' }];
  }
  if (rounded < 60) {
    return [{ value: String(rounded), unit: isAr ? 'ث' : 's' }];
  }
  const mins = Math.floor(rounded / 60);
  const secs = rounded % 60;
  if (mins < 60) {
    const segs: DurationSegment[] = [{ value: String(mins), unit: isAr ? 'د' : 'm' }];
    if (secs > 0) segs.push({ value: String(secs), unit: isAr ? 'ث' : 's' });
    return segs;
  }
  const hours = Math.floor(mins / 60);
  const remMins = mins % 60;
  const segs: DurationSegment[] = [{ value: String(hours), unit: isAr ? 'س' : 'h' }];
  if (remMins > 0) segs.push({ value: String(remMins), unit: isAr ? 'د' : 'm' });
  return segs;
}

export interface BidiValueProps {
  children: React.ReactNode;
  className?: string;
}

export const BidiValue: React.FC<BidiValueProps> = ({ children, className }) => (
  <bdi
    dir="ltr"
    style={{ direction: 'ltr', unicodeBidi: 'isolate' }}
    className={cn('inline-block [unicode-bidi:isolate] tabular-nums', className)}
  >
    {children}
  </bdi>
);

export interface BidiBytesProps {
  bytes: number | undefined | null;
  lang?: SupportedLanguage | boolean;
  prefix?: string;
  className?: string;
}

export const BidiBytes: React.FC<BidiBytesProps> = ({ bytes, lang, prefix, className }) => {
  const resolved = resolveFormatLang(lang);
  const { value, unit } = formatBytesParts(bytes, resolved);
  if (resolved === 'ar') {
    return (
      <span
        dir="rtl"
        style={{ direction: 'rtl', unicodeBidi: 'isolate' }}
        className={cn(
          'inline-flex items-center gap-1 [unicode-bidi:isolate] tabular-nums whitespace-nowrap',
          className
        )}
      >
        {prefix && <span>{prefix}</span>}
        <bdi
          dir="ltr"
          style={{ direction: 'ltr', unicodeBidi: 'isolate' }}
          className="[unicode-bidi:isolate] tabular-nums"
        >
          {value}
        </bdi>
        <span>{unit}</span>
      </span>
    );
  }
  return (
    <bdi
      dir="ltr"
      style={{ direction: 'ltr', unicodeBidi: 'isolate' }}
      className={cn(
        'inline-flex items-center gap-1 [unicode-bidi:isolate] tabular-nums whitespace-nowrap',
        className
      )}
    >
      <span>{prefix ? `${prefix}${value}` : value}</span>
      <span>{unit}</span>
    </bdi>
  );
};

export interface BidiRatioProps {
  processed: number | undefined | null;
  total: number | undefined | null;
  lang?: SupportedLanguage | boolean;
  className?: string;
}

export const BidiRatio: React.FC<BidiRatioProps> = ({ processed, total, lang, className }) => {
  const resolved = resolveFormatLang(lang);
  const dir = resolved === 'ar' ? 'rtl' : 'ltr';
  return (
    <span
      dir={dir}
      style={{ direction: dir, unicodeBidi: 'isolate' }}
      className={cn(
        'inline-flex items-center gap-1 [unicode-bidi:isolate] tabular-nums whitespace-nowrap',
        className
      )}
    >
      <BidiBytes bytes={processed} lang={resolved} />
      <span>/</span>
      <BidiBytes bytes={total} lang={resolved} />
    </span>
  );
};

export interface BidiSpeedProps {
  mbps: number | undefined | null;
  lang?: SupportedLanguage | boolean;
  className?: string;
}

export const BidiSpeed: React.FC<BidiSpeedProps> = ({ mbps, lang, className }) => {
  const resolved = resolveFormatLang(lang);
  const { value, unit } = formatSpeedParts(mbps, resolved);
  if (resolved === 'ar') {
    return (
      <span
        dir="rtl"
        style={{ direction: 'rtl', unicodeBidi: 'isolate' }}
        className={cn(
          'inline-flex items-center gap-1 [unicode-bidi:isolate] tabular-nums whitespace-nowrap',
          className
        )}
      >
        <bdi
          dir="ltr"
          style={{ direction: 'ltr', unicodeBidi: 'isolate' }}
          className="[unicode-bidi:isolate] tabular-nums"
        >
          {value}
        </bdi>
        <span>{unit}</span>
      </span>
    );
  }
  return (
    <bdi
      dir="ltr"
      style={{ direction: 'ltr', unicodeBidi: 'isolate' }}
      className={cn(
        'inline-flex items-center gap-1 [unicode-bidi:isolate] tabular-nums whitespace-nowrap',
        className
      )}
    >
      <span>{value}</span>
      <span>{unit}</span>
    </bdi>
  );
};

export interface BidiDurationProps {
  seconds?: number | null;
  ms?: number | null;
  prefix?: string;
  lang?: SupportedLanguage | boolean;
  decimalUnderMinute?: boolean;
  className?: string;
}

export const BidiDuration: React.FC<BidiDurationProps> = ({
  seconds,
  ms,
  prefix,
  lang,
  decimalUnderMinute,
  className,
}) => {
  const resolved = resolveFormatLang(lang);
  const segments = getDurationSegments({ seconds, ms, lang: resolved, decimalUnderMinute });
  if (!segments) {
    return <span className={className}>—</span>;
  }
  if (resolved === 'ar') {
    return (
      <span
        dir="rtl"
        style={{ direction: 'rtl', unicodeBidi: 'isolate' }}
        className={cn(
          'inline-flex items-center gap-1 [unicode-bidi:isolate] tabular-nums whitespace-nowrap',
          className
        )}
      >
        {prefix && <span>{prefix}</span>}
        {segments.map((seg, idx) => (
          <span key={idx} className="inline-flex items-center gap-0.5">
            <bdi
              dir="ltr"
              style={{ direction: 'ltr', unicodeBidi: 'isolate' }}
              className="[unicode-bidi:isolate] tabular-nums"
            >
              {seg.value}
            </bdi>
            <span>{seg.unit}</span>
          </span>
        ))}
      </span>
    );
  }
  return (
    <bdi
      dir="ltr"
      style={{ direction: 'ltr', unicodeBidi: 'isolate' }}
      className={cn(
        'inline-flex items-center gap-1 [unicode-bidi:isolate] tabular-nums whitespace-nowrap',
        className
      )}
    >
      {segments.map((seg, idx) => (
        <span key={idx}>
          {idx === 0 && prefix ? `${prefix}${seg.value}${seg.unit}` : `${seg.value}${seg.unit}`}
        </span>
      ))}
    </bdi>
  );
};
