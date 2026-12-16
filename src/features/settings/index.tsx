import React, { useState } from 'react';
import { Palette, SlidersHorizontal } from 'lucide-react';
import { useUIStore } from '@/core/store/useUIStore';
import { getTranslations } from '@/core/i18n/translations';
import { VisualIdentityStudio } from './components/VisualIdentityStudio';
import { EngineIntegrationPanel } from './components/EngineIntegrationPanel';

type SettingsSectionTab = 'appearance' | 'engine';

export const SettingsPage: React.FC = () => {
  const language = useUIStore((s) => s.language);
  const t = getTranslations(language);
  const isRtl = language === 'ar';

  const [activeTab, setActiveTab] = useState<SettingsSectionTab>('appearance');

  const tabs: Array<{
    id: SettingsSectionTab;
    ar: string;
    en: string;
    icon: React.ComponentType<{ className?: string }>;
  }> = [
    {
      id: 'appearance',
      ar: 'الهوية البصرية والألوان',
      en: 'Visual Identity & Studio',
      icon: Palette,
    },
    {
      id: 'engine',
      ar: 'المحرك، الخزنة وويندوز',
      en: 'Engine, Vault & Windows',
      icon: SlidersHorizontal,
    },
  ];

  return (
    <div className="space-y-4 min-w-0">
      {/* Header */}
      <div className="min-w-0">
        <h1 className="text-lg sm:text-xl font-extrabold text-[var(--color-title,#0E284D)] truncate">
          {t.pages.settings.title}
        </h1>
        <p className="text-xs sm:text-sm text-[var(--color-muted,#475E7A)] mt-1">
          {t.pages.settings.subtitle}
        </p>
      </div>

      {/* Section Tabs */}
      <div className="flex flex-wrap items-center gap-1.5 p-1.5 rounded-2xl border border-[var(--surface-border,#DDE7F3)] bg-[var(--surface-card,#FFFFFF)]">
        {tabs.map((tab) => {
          const Icon = tab.icon;
          const active = activeTab === tab.id;
          return (
            <button
              key={tab.id}
              type="button"
              onClick={() => setActiveTab(tab.id)}
              className={`flex-1 min-w-[160px] flex items-center justify-center gap-2 px-3 py-2 rounded-xl text-xs sm:text-sm font-bold transition-all ${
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

      {/* Active Section */}
      {activeTab === 'appearance' ? (
        <VisualIdentityStudio />
      ) : (
        <EngineIntegrationPanel />
      )}
    </div>
  );
};

export default SettingsPage;
