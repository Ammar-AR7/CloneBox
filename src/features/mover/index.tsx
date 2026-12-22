import React, { useEffect, useState } from 'react';
import { useQuery } from '@tanstack/react-query';
import { Activity, ArrowRightLeft, Trash2 } from 'lucide-react';
import { cloneboxApi } from '@/core/ipc/cloneboxApi';
import { useJobStore } from '@/core/store/useJobStore';
import { useUIStore } from '@/core/store/useUIStore';
import { getTranslations } from '@/core/i18n/translations';
import { DiskOverviewBar } from './components/DiskOverviewBar';
import { LocalMoverTab } from './components/LocalMoverTab';
import { CleanPurgeTab } from './components/CleanPurgeTab';
import { ActivityLogsTab } from './components/ActivityLogsTab';

type MoverSubTab = 'mover' | 'purge' | 'logs';

export const MoverPage: React.FC = () => {
  const language = useUIStore((s) => s.language);
  const t = getTranslations(language);
  const isRtl = language === 'ar';

  const pendingUacResume = useJobStore((s) => s.pendingUacResume);
  const setPendingUacResume = useJobStore((s) => s.setPendingUacResume);

  const [activeTab, setActiveTab] = useState<MoverSubTab>(() =>
    pendingUacResume?.moverTab ?? 'mover'
  );
  const [selectedTargetDrive, setSelectedTargetDrive] = useState<string | undefined>(undefined);

  useEffect(() => {
    if (!pendingUacResume?.moverTab) return;
    setActiveTab(pendingUacResume.moverTab);
    setPendingUacResume(null);
  }, [pendingUacResume?.moverTab, setPendingUacResume]);

  useEffect(() => {
    const register = useJobStore.getState().registerUacResumeProvider;
    if (typeof register !== 'function') return;
    return register(() => ({
      route: '/mover',
      moverTab: activeTab,
    }));
  }, [activeTab]);

  const { data: drives = [] } = useQuery({
    queryKey: ['system-drives'],
    queryFn: () => cloneboxApi.getSystemDrives(),
    retry: 1,
  });

  const tabs: Array<{
    id: MoverSubTab;
    ar: string;
    en: string;
    icon: React.ComponentType<{ className?: string }>;
  }> = [
    { id: 'mover', ar: 'ناقل الأقراص المحلي', en: 'Local Drive Mover', icon: ArrowRightLeft },
    { id: 'purge', ar: 'الحذف النظيف', en: 'Clean Purge', icon: Trash2 },
    { id: 'logs', ar: 'سجل العمليات', en: 'Activity Logs', icon: Activity },
  ];

  return (
    <div className="space-y-4 min-w-0">
      {/* Header */}
      <div className="min-w-0" data-tour="mover-header">
        <h1 className="text-lg sm:text-xl font-extrabold text-[var(--color-title,#0E284D)] truncate">
          {t.pages.mover.title}
        </h1>
        <p className="text-xs sm:text-sm text-[var(--color-muted,#475E7A)] mt-1">
          {t.pages.mover.subtitle}
        </p>
      </div>

      {/* Top Disk Overview Bar */}
      <DiskOverviewBar
        selectedTargetDrive={activeTab === 'mover' ? selectedTargetDrive : undefined}
        onSelectDrive={
          activeTab === 'mover'
            ? (drive) => setSelectedTargetDrive(drive.letter)
            : undefined
        }
      />

      {/* 3 Sub-Tabs */}
      <div className="flex flex-wrap items-center gap-1.5 p-1.5 rounded-2xl border border-[var(--surface-border,#DDE7F3)] bg-[var(--surface-card,#FFFFFF)]">
        {tabs.map((tab) => {
          const Icon = tab.icon;
          const active = activeTab === tab.id;
          return (
            <button
              key={tab.id}
              type="button"
              onClick={() => setActiveTab(tab.id)}
              className={`flex-1 min-w-[140px] flex items-center justify-center gap-2 px-3 py-2 rounded-xl text-xs sm:text-sm font-bold transition-all ${
                active
                  ? 'bg-[var(--color-primary,#00A0FF)] text-[var(--color-primary-foreground,#FFFFFF)] shadow-sm'
                  : 'text-[var(--color-muted,#475E7A)] hover:text-[var(--color-title,#0E284D)] hover:bg-slate-500/5'
              }`}
            >
              <Icon className="w-4 h-4 shrink-0" />
              <span className="truncate">{isRtl ? tab.ar : tab.en}</span>
            </button>
          );
        })}
      </div>

      {/* Tab Content */}
      {activeTab === 'mover' && (
        <LocalMoverTab drives={drives} externalTargetDrive={selectedTargetDrive} />
      )}
      {activeTab === 'purge' && <CleanPurgeTab />}
      {activeTab === 'logs' && <ActivityLogsTab />}
    </div>
  );
};

export default MoverPage;
