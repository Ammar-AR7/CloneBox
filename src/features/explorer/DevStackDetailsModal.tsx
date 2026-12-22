import React, { useMemo, useState } from 'react';
import {
  AlertTriangle,
  Check,
  CheckCircle2,
  ChevronDown,
  ChevronUp,
  Code2,
  Copy,
  FolderOpen,
  HardDrive,
  Link2,
  PackagePlus,
  ScanSearch,
  Sparkles,
  Terminal,
  Wrench,
} from 'lucide-react';
import { Badge, Button, Modal } from '@/shared/ui';
import { useUIStore } from '@/core/store/useUIStore';
import {
  buildManualGuideAndAiPrompt,
  getLocalizedStackDescription,
  getPortabilityCopyBundle,
  getStackSingleStatusPill,
  localizePortabilityWarnings,
  localizeVerdictItem,
} from '@/core/i18n/portabilityMessages';
import type { DevStack } from '@/types/clonebox';
import { BidiBytes } from '@/shared/utils/format';
import { getSafetyMeta } from './utils';
import { DevStackIcon } from './devStackIcons';

interface DevStackDetailsModalProps {
  stack: DevStack | null;
  onClose: () => void;
  onPackStack: (stack: DevStack) => void;
  onMoveStack: (stack: DevStack) => void;
  onInspectFootprint: (stack: DevStack) => void;
}

const FLUTTER_AUTOMATION_CHECKLIST = [
  'FLUTTER_ROOT',
  'ANDROID_HOME',
  'JAVA_HOME / JBR',
  'Pub Cache',
  'Gradle',
  'Git safe.directory',
  'flutter doctor -v',
];

export const DevStackDetailsModal: React.FC<DevStackDetailsModalProps> = ({
  stack,
  onClose,
  onPackStack,
  onMoveStack,
  onInspectFootprint,
}) => {
  const language = useUIStore((s) => s.language);
  const isRtl = language === 'ar';
  const portCopy = getPortabilityCopyBundle(language);

  const [showEmptyDirs, setShowEmptyDirs] = useState(false);
  const [showTechDetails, setShowTechDetails] = useState(false);
  const [copiedKey, setCopiedKey] = useState<string | null>(null);

  const guide = useMemo(() => {
    if (!stack) return null;
    return buildManualGuideAndAiPrompt({ kind: 'stack', stack }, language);
  }, [stack, language]);

  const copyText = (text: string, key: string) => {
    try {
      void navigator.clipboard?.writeText(text);
    } catch {
      // Clipboard may be restricted in non-secure test env
    }
    setCopiedKey(key);
    window.setTimeout(() => {
      setCopiedKey((prev) => (prev === key ? null : prev));
    }, 2000);
  };

  if (!stack || !guide) return null;

  const statusPill = getStackSingleStatusPill(stack, language);
  const desc = getLocalizedStackDescription(stack.recipeId, stack.description, language);
  const nonEmptyDirs = stack.heavyDirs.filter((d) => (d.sizeBytes || 0) > 0);
  const emptyDirs = stack.heavyDirs.filter((d) => (d.sizeBytes || 0) <= 0);
  const localizedWarnings = localizePortabilityWarnings(stack.portability?.warnings, language);
  const verdict = stack.portability?.verdict;
  const isFlutter = stack.recipeId.toLowerCase() === 'flutter';
  const totalBytes = stack.heavyDirs.reduce((acc, d) => acc + (d.sizeBytes || 0), 0);

  return (
    <Modal
      open={Boolean(stack)}
      onClose={onClose}
      size="xl"
      title={stack.name}
      description={desc}
      footer={
        <div className="flex flex-wrap items-center justify-between gap-2 w-full">
          <Button
            variant="ghost"
            size="sm"
            onClick={() => {
              onClose();
              onInspectFootprint(stack);
            }}
          >
            <ScanSearch className="w-3.5 h-3.5" />
            <span>{isRtl ? 'فحص البصمة الكاملة' : 'Inspect Full Footprint'}</span>
          </Button>
          <div className="flex flex-wrap items-center gap-2">
            {stack.rootPath && (
              <Button
                variant="outline"
                size="sm"
                onClick={() => {
                  onClose();
                  onMoveStack(stack);
                }}
              >
                <HardDrive className="w-3.5 h-3.5" />
                <span>{isRtl ? 'نقل لقرص آخر' : 'Move Drive'}</span>
              </Button>
            )}
            <Button
              variant="primary"
              size="sm"
              disabled={!stack.detected}
              onClick={() => {
                onClose();
                onPackStack(stack);
              }}
            >
              <PackagePlus className="w-3.5 h-3.5" />
              <span>{isRtl ? 'تغليف البيئة' : 'Pack Stack'}</span>
            </Button>
          </div>
        </div>
      }
    >
      <div className="space-y-4 text-xs" data-testid="dev-stack-details-modal">
        {/* Status Summary Strip */}
        <div className="flex flex-wrap items-center gap-2">
          <div className="w-8 h-8 rounded-lg border border-[var(--surface-border,#DDE7F3)] bg-[var(--surface-card,#FFFFFF)] flex items-center justify-center p-1 shrink-0">
            <DevStackIcon iconKey={stack.iconKey || stack.recipeId} className="w-6 h-6" />
          </div>
          <Badge variant={statusPill.variant}>{statusPill.label}</Badge>
          {stack.version && <Badge variant="primary">v{stack.version}</Badge>}
          {totalBytes > 0 && (
            <Badge variant="neutral" className="tabular-nums">
              <BidiBytes bytes={totalBytes} lang={language} />
            </Badge>
          )}
          {verdict?.successRangeLabel && (
            <Badge variant="neutral">{verdict.successRangeLabel}</Badge>
          )}
        </div>

        {/* Partial Detection Note */}
        {stack.detectionNote && (
          <div className="rounded-xl border border-amber-500/35 bg-amber-500/10 p-3 flex items-start gap-2 text-amber-900 dark:text-amber-100">
            <AlertTriangle className="w-4 h-4 text-amber-500 shrink-0 mt-0.5" />
            <span>{localizeVerdictItem(stack.detectionNote, language)}</span>
          </div>
        )}

        {/* Flutter Full Automation Checklist Strip */}
        {isFlutter && (
          <div
            data-testid="flutter-automation-strip"
            className="rounded-xl border border-[#00A0FF]/30 bg-[#00A0FF]/[0.05] p-3 space-y-2"
          >
            <div className="flex items-center gap-2 font-bold text-[var(--color-title,#0E284D)]">
              <Wrench className="w-4 h-4 text-[var(--color-primary,#00A0FF)]" />
              <span>
                {isRtl
                  ? 'قائمة الأتمتة الكاملة لبيئة Flutter'
                  : 'Flutter Full Automation Checklist'}
              </span>
            </div>
            <div className="flex flex-wrap gap-1.5">
              {FLUTTER_AUTOMATION_CHECKLIST.map((item) => (
                <Badge key={item} variant="primary" className="font-mono text-[10px]">
                  <CheckCircle2 className="w-3 h-3" />
                  <span>{item}</span>
                </Badge>
              ))}
            </div>
          </div>
        )}

        {/* Root Path */}
        {stack.rootPath && (
          <div className="rounded-xl border border-[var(--surface-border,#DDE7F3)] bg-[var(--background,#F3F7FC)]/60 dark:bg-slate-900/50 px-3 py-2 flex items-center gap-2">
            <FolderOpen className="w-4 h-4 text-[var(--color-primary,#00A0FF)] shrink-0" />
            <code dir="ltr" className="font-mono text-[11px] break-all selectable-text">
              {stack.rootPath}
            </code>
          </div>
        )}

        {/* Overview & Guarantee: Auto-fixed vs Manual steps */}
        {(verdict?.willWorkItems?.length || verdict?.limitationsItems?.length || localizedWarnings.length > 0) && (
          <div className="rounded-xl border border-[var(--surface-border,#DDE7F3)] p-3.5 space-y-3">
            <h4 className="font-extrabold text-[var(--color-title,#0E284D)]">
              {isRtl ? 'نظرة عامة وضمان النقل' : 'Overview & Portability Guarantee'}
            </h4>

            <div className="grid grid-cols-1 md:grid-cols-2 gap-3">
              {(verdict?.willWorkItems?.length ?? 0) > 0 && (
                <div className="rounded-lg bg-emerald-500/[0.06] border border-emerald-500/25 p-3 space-y-1.5">
                  <p className="font-bold text-emerald-700 dark:text-emerald-300">
                    {isRtl ? 'يُصلَح ويعمل تلقائياً' : 'Fixed & works automatically'}
                  </p>
                  <ul className="space-y-1 text-[11px] text-[var(--color-title,#0E284D)]">
                    {verdict!.willWorkItems.map((item, idx) => (
                      <li key={`mw-${idx}`} className="flex items-start gap-1.5">
                        <span className="text-emerald-500 shrink-0">✓</span>
                        <span>{localizeVerdictItem(item, language)}</span>
                      </li>
                    ))}
                  </ul>
                </div>
              )}

              {(verdict?.limitationsItems?.length ?? 0) > 0 && (
                <div className="rounded-lg bg-amber-500/[0.06] border border-amber-500/25 p-3 space-y-1.5">
                  <p className="font-bold text-amber-700 dark:text-amber-300">
                    {isRtl ? 'قد يحتاج خطوة إضافية' : 'May need an extra step'}
                  </p>
                  <ul className="space-y-1 text-[11px] text-[var(--color-title,#0E284D)]">
                    {verdict!.limitationsItems.map((item, idx) => (
                      <li key={`ml-${idx}`} className="flex items-start gap-1.5">
                        <span className="text-amber-500 shrink-0">•</span>
                        <span>{localizeVerdictItem(item, language)}</span>
                      </li>
                    ))}
                  </ul>
                </div>
              )}
            </div>

            {localizedWarnings.length > 0 && (
              <div className="space-y-1.5 pt-1 border-t border-[var(--surface-border,#DDE7F3)]">
                <ul className="space-y-1 text-[11px] text-[var(--color-muted,#475E7A)]">
                  {localizedWarnings.map((w, idx) => (
                    <li key={`${w.code}-${idx}`} className="flex items-start gap-1.5">
                      <span className="mt-1.5 w-1.5 h-1.5 rounded-full bg-amber-500/70 shrink-0" />
                      <span>{w.plainSummary}</span>
                    </li>
                  ))}
                </ul>
                <button
                  type="button"
                  onClick={() => setShowTechDetails((prev) => !prev)}
                  className="inline-flex items-center gap-1 text-[11px] font-bold text-[var(--color-primary,#00A0FF)] hover:underline"
                >
                  <Code2 className="w-3.5 h-3.5" />
                  <span>{showTechDetails ? portCopy.hideTechLabel : portCopy.showTechLabel}</span>
                  {showTechDetails ? <ChevronUp className="w-3 h-3" /> : <ChevronDown className="w-3 h-3" />}
                </button>
                {showTechDetails && (
                  <div
                    dir="ltr"
                    className="rounded-lg border border-[var(--surface-border,#DDE7F3)] bg-[var(--background,#F3F7FC)]/80 dark:bg-slate-900/70 px-2.5 py-2 space-y-1 text-[10px] font-mono text-[var(--color-muted,#475E7A)] selectable-text"
                  >
                    {localizedWarnings.map((w, idx) => (
                      <p key={`raw-${idx}`} className="break-words">
                        <span className="font-bold">[{w.code}]</span> {w.rawMessage}
                      </p>
                    ))}
                  </div>
                )}
              </div>
            )}
          </div>
        )}

        {/* Heavy Dirs & ENV Vars (0-byte collapsed by default) */}
        <div className="rounded-xl border border-[var(--surface-border,#DDE7F3)] p-3.5 space-y-3">
          <div className="flex flex-wrap items-center justify-between gap-2">
            <h4 className="font-extrabold text-[var(--color-title,#0E284D)]">
              {isRtl ? 'المجلدات الثقيلة ومتغيرات البيئة' : 'Heavy Directories & Environment Variables'}
            </h4>
            {emptyDirs.length > 0 && (
              <button
                type="button"
                data-testid="toggle-empty-dirs-btn"
                onClick={() => setShowEmptyDirs((prev) => !prev)}
                className="text-[11px] font-bold text-[var(--color-primary,#00A0FF)] hover:underline inline-flex items-center gap-1"
              >
                <span>
                  {showEmptyDirs
                    ? isRtl
                      ? `إخفاء المسارات الفارغة (${emptyDirs.length})`
                      : `Hide empty paths (${emptyDirs.length})`
                    : isRtl
                      ? `عرض المسارات الفارغة (${emptyDirs.length})`
                      : `Show empty paths (${emptyDirs.length})`}
                </span>
                {showEmptyDirs ? <ChevronUp className="w-3 h-3" /> : <ChevronDown className="w-3 h-3" />}
              </button>
            )}
          </div>

          {nonEmptyDirs.length === 0 && !showEmptyDirs ? (
            <p className="text-[11px] text-[var(--color-muted,#475E7A)]">
              {emptyDirs.length > 0
                ? isRtl
                  ? 'لا توجد مجلدات تحتوي بيانات حالياً.'
                  : 'No populated directories detected.'
                : isRtl
                  ? 'لا توجد مجلدات ثقيلة مسجلة.'
                  : 'No heavy directories recorded.'}
            </p>
          ) : (
            <div className="space-y-1.5">
              {(showEmptyDirs ? [...nonEmptyDirs, ...emptyDirs] : nonEmptyDirs).map((dir) => {
                const safety = getSafetyMeta(dir.safety, language);
                return (
                  <div
                    key={`${dir.id}-${dir.path}`}
                    className="rounded-lg border border-[var(--surface-border,#DDE7F3)] px-2.5 py-2 flex flex-col sm:flex-row sm:items-center justify-between gap-1.5"
                  >
                    <div className="min-w-0 flex-1">
                      <div className="flex flex-wrap items-center gap-1.5">
                        <span className="font-semibold text-[var(--color-title,#0E284D)] truncate">
                          {dir.label}
                        </span>
                        <Badge variant={safety.variant} className="text-[10px]">
                          {safety.label}
                        </Badge>
                        {dir.envVarName && (
                          <Badge variant="neutral" className="font-mono text-[10px]">
                            {dir.envVarName}
                          </Badge>
                        )}
                      </div>
                      <p dir="ltr" className="text-[10px] font-mono text-[var(--color-muted,#475E7A)] truncate selectable-text">
                        {dir.path}
                      </p>
                    </div>
                    <span className="text-[11px] font-bold tabular-nums text-[var(--color-muted,#475E7A)] shrink-0">
                      <BidiBytes bytes={dir.sizeBytes} lang={language} />
                    </span>
                  </div>
                );
              })}
            </div>
          )}

          {(stack.envVars.length > 0 || stack.linkedStackIds.length > 0) && (
            <div className="grid grid-cols-1 sm:grid-cols-2 gap-2.5 pt-2 border-t border-[var(--surface-border,#DDE7F3)]">
              <div className="space-y-1">
                <p className="text-[11px] font-bold flex items-center gap-1.5">
                  <Terminal className="w-3.5 h-3.5 text-[var(--color-primary,#00A0FF)]" />
                  <span>{isRtl ? 'متغيرات البيئة' : 'ENV Variables'} ({stack.envVars.length})</span>
                </p>
                <div className="flex flex-wrap gap-1">
                  {stack.envVars.map((env, idx) => (
                    <Badge key={`${env.scope}-${env.name}-${idx}`} variant="neutral" className="font-mono text-[10px]">
                      {env.name}
                    </Badge>
                  ))}
                </div>
              </div>
              <div className="space-y-1">
                <p className="text-[11px] font-bold flex items-center gap-1.5">
                  <Link2 className="w-3.5 h-3.5 text-[var(--color-primary,#00A0FF)]" />
                  <span>{isRtl ? 'البيئات المرتبطة' : 'Linked Stacks'} ({stack.linkedStackIds.length})</span>
                </p>
                <div className="flex flex-wrap gap-1">
                  {stack.linkedStackIds.length === 0 ? (
                    <span className="text-[11px] text-[var(--color-muted,#475E7A)]">—</span>
                  ) : (
                    stack.linkedStackIds.map((id) => (
                      <Badge key={id} variant="primary" className="text-[10px]">
                        {id}
                      </Badge>
                    ))
                  )}
                </div>
              </div>
            </div>
          )}
        </div>

        {/* Manual Steps + Copyable AI Prompt */}
        <div className="rounded-xl border border-[var(--color-primary,#00A0FF)]/35 bg-[#00A0FF]/[0.04] p-3.5 space-y-3">
          <div className="flex flex-wrap items-center justify-between gap-2">
            <div className="flex items-center gap-2 font-extrabold text-[var(--color-title,#0E284D)]">
              <Sparkles className="w-4 h-4 text-[var(--color-primary,#00A0FF)]" />
              <span>
                {isRtl
                  ? 'دليل الخطوات + برومبت الذكاء الاصطناعي'
                  : 'Manual Steps & AI Assistant Prompt'}
              </span>
            </div>
            <Button
              size="sm"
              variant="primary"
              data-testid="copy-ai-prompt-btn"
              onClick={() => copyText(guide.aiPrompt, 'ai_prompt')}
            >
              {copiedKey === 'ai_prompt' ? (
                <>
                  <Check className="w-3.5 h-3.5" />
                  <span>{isRtl ? 'تم النسخ ✓' : 'Copied ✓'}</span>
                </>
              ) : (
                <>
                  <Copy className="w-3.5 h-3.5" />
                  <span>
                    {isRtl
                      ? 'نسخ برومبت للذكاء الاصطناعي'
                      : 'Copy AI Prompt'}
                  </span>
                </>
              )}
            </Button>
          </div>

          <div className="space-y-2">
            {guide.manualSteps.map((step, idx) => {
              const stepKey = `step-${idx}`;
              return (
                <div
                  key={stepKey}
                  className="rounded-lg border border-[var(--surface-border,#DDE7F3)] bg-[var(--surface-card,#FFFFFF)] p-2.5 space-y-1.5"
                >
                  <div className="flex items-center justify-between gap-2">
                    <span className="font-bold text-[var(--color-title,#0E284D)]">
                      {idx + 1}. {step.title}
                    </span>
                    {step.command && (
                      <Button
                        size="sm"
                        variant="ghost"
                        onClick={() => copyText(step.command!, stepKey)}
                        className="h-6 px-2 text-[10px]"
                      >
                        {copiedKey === stepKey ? (
                          <Check className="w-3 h-3 text-emerald-500" />
                        ) : (
                          <Copy className="w-3 h-3" />
                        )}
                        <span>
                          {copiedKey === stepKey
                            ? isRtl
                              ? 'تم النسخ'
                              : 'Copied'
                            : isRtl
                              ? 'نسخ'
                              : 'Copy'}
                        </span>
                      </Button>
                    )}
                  </div>
                  {step.command && (
                    <pre
                      dir="ltr"
                      className="font-mono text-[11px] bg-slate-950/90 text-slate-100 rounded-md px-2.5 py-1.5 overflow-x-auto whitespace-pre-wrap break-all selectable-text"
                    >
                      {step.command}
                    </pre>
                  )}
                  {step.note && (
                    <p className="text-[11px] text-[var(--color-muted,#475E7A)]">{step.note}</p>
                  )}
                </div>
              );
            })}
          </div>
        </div>
      </div>
    </Modal>
  );
};
