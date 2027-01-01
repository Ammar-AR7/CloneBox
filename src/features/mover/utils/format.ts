export interface MoverHandoffPayload {
  appId?: string;
  appName?: string;
  sourcePath: string;
  targetPath?: string;
  registryKeys?: string[];
  envVarNames?: string[];
  label?: string;
}

export { formatBytes } from '@/shared/utils/format';

export function formatDuration(ms: number, isRtl = false): string {
  if (!Number.isFinite(ms) || ms < 0) return isRtl ? '0 ث' : '0s';
  if (ms < 1000) return isRtl ? `${Math.round(ms)} مللي ث` : `${Math.round(ms)}ms`;
  const seconds = ms / 1000;
  if (seconds < 60) return isRtl ? `${seconds.toFixed(1)} ث` : `${seconds.toFixed(1)}s`;
  const mins = Math.floor(seconds / 60);
  const remSec = Math.round(seconds % 60);
  return isRtl ? `${mins} د ${remSec} ث` : `${mins}m ${remSec}s`;
}

export function formatDateTime(iso: string, isRtl = false): string {
  try {
    const date = new Date(iso);
    if (Number.isNaN(date.getTime())) return iso;
    return date.toLocaleString(isRtl ? 'ar-SA' : 'en-US', {
      year: 'numeric',
      month: 'short',
      day: '2-digit',
      hour: '2-digit',
      minute: '2-digit',
    });
  } catch {
    return iso;
  }
}

export function extractDriveLetter(winPath: string): string {
  const match = winPath.trim().match(/^([A-Za-z]:)/);
  return match ? match[1].toUpperCase() : '';
}

const GENERIC_LEAF_NAMES = new Set([
  'application',
  'app',
  'bin',
  'current',
  'dist',
  'release',
  'program',
  'files',
  'x64',
  'win64',
]);

function sanitizeFolderSegment(raw: string): string {
  return raw
    .trim()
    .replace(/[<>:"/\\|?*\x00-\x1F]/g, '-')
    .replace(/\s+/g, ' ')
    .replace(/[. ]+$/g, '')
    .trim();
}

export function extractFolderName(winPath: string, preferredLabel?: string): string {
  if (preferredLabel) {
    const cleanPreferred = sanitizeFolderSegment(preferredLabel);
    if (cleanPreferred) return cleanPreferred;
  }
  const cleaned = winPath.trim().replace(/[\\/]+$/, '');
  if (!cleaned) return 'MovedApp';
  const parts = cleaned.split(/[\\/]/).filter(Boolean);
  const leaf = parts[parts.length - 1] || 'MovedApp';
  if (parts.length >= 2 && GENERIC_LEAF_NAMES.has(leaf.toLowerCase())) {
    const parent = sanitizeFolderSegment(parts[parts.length - 2]);
    if (parent && !parent.endsWith(':')) {
      return `${parent}_${leaf}`;
    }
  }
  return leaf;
}

export function normalizeTargetSuggestion(
  sourcePath: string,
  driveLetter: string,
  preferredLabel?: string
): string {
  const cleanDrive = driveLetter.replace(/[\\/]+$/, '').toUpperCase();
  const folder = extractFolderName(sourcePath, preferredLabel);
  return `${cleanDrive}\\CloneBoxMoved\\${folder}`;
}

export function normalizeWindowsPath(path: string): string {
  return path.trim().replace(/\//g, '\\').replace(/\\+$/, '').toLowerCase();
}

export function isSubOrEqualPath(a: string, b: string): boolean {
  const na = normalizeWindowsPath(a);
  const nb = normalizeWindowsPath(b);
  if (!na || !nb) return false;
  return na === nb || na.startsWith(`${nb}\\`) || nb.startsWith(`${na}\\`);
}

export function parseMoverHandoff(raw: string | null): MoverHandoffPayload | null {
  if (!raw) return null;
  try {
    const data = JSON.parse(raw) as Record<string, unknown>;
    if (!data || typeof data !== 'object') return null;

    const appObj =
      data.app && typeof data.app === 'object'
        ? (data.app as Record<string, unknown>)
        : undefined;
    const heavyDirObj =
      data.heavyDir && typeof data.heavyDir === 'object'
        ? (data.heavyDir as Record<string, unknown>)
        : undefined;

    const sourcePath = [
      data.sourcePath,
      data.path,
      heavyDirObj?.path,
      data.installLocation,
      appObj?.installLocation,
    ].find((v): v is string => typeof v === 'string' && v.trim().length > 0);

    if (!sourcePath) return null;

    const appId = [data.appId, appObj?.id].find(
      (v): v is string => typeof v === 'string' && v.trim().length > 0
    );
    const appName = [data.appName, data.name, heavyDirObj?.label, appObj?.name].find(
      (v): v is string => typeof v === 'string' && v.trim().length > 0
    );
    const label = [data.label, heavyDirObj?.label].find(
      (v): v is string => typeof v === 'string' && v.trim().length > 0
    );
    const targetPath = typeof data.targetPath === 'string' ? data.targetPath : undefined;

    const registryKeys = Array.isArray(data.registryKeys)
      ? data.registryKeys.filter((k): k is string => typeof k === 'string' && k.trim().length > 0)
      : typeof appObj?.registryKey === 'string' && appObj.registryKey
        ? [appObj.registryKey]
        : [];

    const envVarNames = Array.isArray(data.envVarNames)
      ? data.envVarNames.filter((e): e is string => typeof e === 'string' && e.trim().length > 0)
      : typeof heavyDirObj?.envVarName === 'string' && heavyDirObj.envVarName
        ? [heavyDirObj.envVarName]
        : [];

    return {
      appId,
      appName,
      sourcePath: sourcePath.trim(),
      targetPath,
      registryKeys,
      envVarNames,
      label,
    };
  } catch {
    return null;
  }
}
