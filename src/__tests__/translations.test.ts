import { describe, expect, it } from 'vitest';
import { getTranslations, translations } from '@/core/i18n/translations';

function collectLeafPaths(obj: Record<string, unknown>, prefix = ''): Map<string, unknown> {
  const map = new Map<string, unknown>();
  for (const [key, value] of Object.entries(obj)) {
    const fullPath = prefix ? `${prefix}.${key}` : key;
    if (value !== null && typeof value === 'object' && !Array.isArray(value)) {
      const nested = collectLeafPaths(value as Record<string, unknown>, fullPath);
      for (const [k, v] of nested.entries()) {
        map.set(k, v);
      }
    } else {
      map.set(fullPath, value);
    }
  }
  return map;
}

describe('translations AR/EN parity', () => {
  it('has 100% structural key parity between translations.ar and translations.en', () => {
    const arLeaves = collectLeafPaths(translations.ar as unknown as Record<string, unknown>);
    const enLeaves = collectLeafPaths(translations.en as unknown as Record<string, unknown>);

    const arKeys = Array.from(arLeaves.keys()).sort();
    const enKeys = Array.from(enLeaves.keys()).sort();

    expect(arKeys).toEqual(enKeys);
    expect(arKeys.length).toBeGreaterThan(20);
  });

  it('ensures every translation leaf in ar and en is a non-empty string', () => {
    const arLeaves = collectLeafPaths(translations.ar as unknown as Record<string, unknown>);
    const enLeaves = collectLeafPaths(translations.en as unknown as Record<string, unknown>);

    for (const [key, value] of arLeaves.entries()) {
      expect(typeof value, `ar.${key} must be string`).toBe('string');
      expect((value as string).trim().length, `ar.${key} must be non-empty`).toBeGreaterThan(0);
    }

    for (const [key, value] of enLeaves.entries()) {
      expect(typeof value, `en.${key} must be string`).toBe('string');
      expect((value as string).trim().length, `en.${key} must be non-empty`).toBeGreaterThan(0);
    }
  });

  it('returns the requested language dictionary via getTranslations', () => {
    expect(getTranslations('ar')).toBe(translations.ar);
    expect(getTranslations('en')).toBe(translations.en);
  });
});
