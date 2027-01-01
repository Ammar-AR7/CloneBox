import React, { useEffect, useMemo, useState } from 'react';
import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import { useNavigate } from '@tanstack/react-router';
import {
  Activity,
  AppWindow,
  Boxes,
  CheckSquare,
  Code2,
  Cpu,
  Database,
  Gamepad2,
  Globe,
  HardDrive,
  Layers,
  PackagePlus,
  Plus,
  RefreshCw,
  Search,
  X,
} from 'lucide-react';
import { Badge, Button, Card, Input } from '@/shared/ui';
import { cloneboxApi, isTauriRuntime } from '@/core/ipc/cloneboxApi';
import { useUIStore } from '@/core/store/useUIStore';
import { useJobStore } from '@/core/store/useJobStore';
import { getTranslations } from '@/core/i18n/translations';
import type {
  AppCategory,
  CatalogScanMeta,
  CustomAppEntry,
  CustomDevStack,
  DevStack,
  InstalledApp,
} from '@/types/clonebox';
import { InstalledAppsTable } from './InstalledAppsTable';
import { DevStacksGrid } from './DevStacksGrid';
import { FootprintInspectorModal, type InspectTarget } from './FootprintInspectorModal';
import { CustomDevStackModal } from './CustomDevStackModal';
import { CustomAppModal } from './CustomAppModal';
import {
  CATALOG_META_QUERY_KEY,
  CATALOG_STALE_TIME_MS,
  DEV_STACKS_QUERY_KEY,
  fetchInstalledAppsCatalog,
  getExplorerCopy,
  INSTALLED_APPS_QUERY_KEY,
  refreshInstalledAppsCatalog,
  resolveSmartAppGroup,
  writeMoverHandoff,
  writePackHandoff,
  type SmartFilterKey,
} from './utils';

type ExplorerTab = 'apps' | 'stacks';
type SortOption = 'name_asc' | 'name_desc' | 'size_desc' | 'size_asc';
type CategoryFilter = 'all' | AppCategory;
type StackFilter = 'all' | 'detected' | 'partial' | 'not_detected';

export const ExplorerPage: React.FC = () => {
  const language = useUIStore((s) => s.language);
  const t = getTranslations(language);
  const copy = getExplorerCopy(language);
  const navigate = useNavigate();
  const queryClient = useQueryClient();
  const addToast = useJobStore((s) => s.addToast);
  const isDesktopRuntime = isTauriRuntime();

  const pendingUacResume = useJobStore((s) => s.pendingUacResume);
  const setPendingUacResume = useJobStore((s) => s.setPendingUacResume);
  const pendingExplorerHighlightId = useJobStore((s) => s.pendingExplorerHighlightId);
  const setPendingExplorerHighlightId = useJobStore((s) => s.setPendingExplorerHighlightId);
  const [activeTab, setActiveTab] = useState<ExplorerTab>('apps');
  const [searchQuery, setSearchQuery] = useState('');
  const [categoryFilter, setCategoryFilter] = useState<CategoryFilter>('all');
  const [smartFilter, setSmartFilter] = useState<SmartFilterKey>('all');
  const [stackFilter, setStackFilter] = useState<StackFilter>('detected');
  const [sortOption, setSortOption] = useState<SortOption>('size_desc');
  const [selectedIds, setSelectedIds] = useState<Set<string>>(() => new Set());
  const [inspectTarget, setInspectTarget] = useState<InspectTarget | null>(null);
  const [customModalOpen, setCustomModalOpen] = useState(false);
  const [customAppModalOpen, setCustomAppModalOpen] = useState(false);

  // Restore Explorer state after UAC elevation restart
  useEffect(() => {
    const resume = pendingUacResume?.explorerState;
    if (!resume) return;
    setPendingUacResume(null);
    setActiveTab(resume.activeTab);
    setSearchQuery(resume.searchQuery ?? '');
    setCategoryFilter(resume.categoryFilter ?? 'all');
    setSmartFilter((resume.smartFilter as SmartFilterKey) ?? 'all');
    setStackFilter(resume.stackFilter ?? 'detected');
    setSortOption(resume.sortOption ?? 'size_desc');
    setSelectedIds(new Set(resume.selectedIds ?? []));
  }, [pendingUacResume, setPendingUacResume]);

  // Select/highlight newly dropped app in Explorer
  useEffect(() => {
    if (!pendingExplorerHighlightId) return;
    const id = pendingExplorerHighlightId;
    setPendingExplorerHighlightId?.(null);
    setActiveTab('apps');
    setSelectedIds((prev) => {
      const next = new Set(prev);
      next.add(id);
      return next;
    });
  }, [pendingExplorerHighlightId, setPendingExplorerHighlightId]);

  // Register live Explorer state so top-bar Admin elevation preserves tabs, filters & selection
  useEffect(() => {
    const register = useJobStore.getState().registerUacResumeProvider;
    if (typeof register !== 'function') return;
    return register(() => ({
      route: '/',
      explorerState: {
        activeTab,
        searchQuery,
        categoryFilter,
        smartFilter,
        stackFilter,
        sortOption,
        selectedIds: Array.from(selectedIds),
      },
    }));
  }, [activeTab, searchQuery, categoryFilter, smartFilter, stackFilter, sortOption, selectedIds]);

  const addCustomAppMutation = useMutation({
    mutationFn: (app: CustomAppEntry) => cloneboxApi.addCustomApp({ app }),
    onSuccess: (updated) => {
      queryClient.setQueryData(['explorer', 'installed-apps'], updated);
      addToast({
        title: language === 'ar' ? 'تمت إضافة البرنامج/اللعبة بنجاح' : 'App/Game added to catalog',
        variant: 'success',
      });
    },
    onError: (err) => {
      addToast({
        title: t.common.error,
        description: err instanceof Error ? err.message : String(err),
        variant: 'danger',
      });
    },
  });

  const removeCustomAppMutation = useMutation({
    mutationFn: (id: string) => cloneboxApi.removeCustomApp({ id }),
    onSuccess: (updated) => {
      queryClient.setQueryData(['explorer', 'installed-apps'], updated);
      addToast({
        title: language === 'ar' ? 'تمت إزالة البرنامج المضاف' : 'Custom app removed',
        variant: 'info',
      });
    },
  });

  const addCustomStackMutation = useMutation({
    mutationFn: (stack: CustomDevStack) => cloneboxApi.addCustomDevStack({ stack }),
    onSuccess: (updated) => {
      queryClient.setQueryData(['explorer', 'dev-stacks'], updated);
      addToast({
        title: language === 'ar' ? 'تمت إضافة البيئة المخصصة' : 'Custom stack added',
        variant: 'success',
      });
    },
    onError: (err) => {
      addToast({
        title: t.common.error,
        description: err instanceof Error ? err.message : String(err),
        variant: 'danger',
      });
    },
  });

  const removeCustomStackMutation = useMutation({
    mutationFn: (id: string) => cloneboxApi.removeCustomDevStack({ id }),
    onSuccess: (updated) => {
      queryClient.setQueryData(['explorer', 'dev-stacks'], updated);
      addToast({
        title: language === 'ar' ? 'تم حذف البيئة المخصصة' : 'Custom stack removed',
        variant: 'info',
      });
    },
  });

  const appsQuery = useQuery({
    queryKey: INSTALLED_APPS_QUERY_KEY,
    queryFn: () => fetchInstalledAppsCatalog(queryClient, false),
    staleTime: CATALOG_STALE_TIME_MS,
  });

  const catalogMetaQuery = useQuery<CatalogScanMeta | null>({
    queryKey: CATALOG_META_QUERY_KEY,
    queryFn: () =>
      queryClient.getQueryData<CatalogScanMeta>(CATALOG_META_QUERY_KEY) ?? null,
    enabled: false,
  });

  const stacksQuery = useQuery({
    queryKey: DEV_STACKS_QUERY_KEY,
    queryFn: () => cloneboxApi.scanDevStacks(),
    staleTime: CATALOG_STALE_TIME_MS,
  });

  const [forceRefreshing, setForceRefreshing] = useState(false);

  const apps = appsQuery.data ?? [];
  const stacks = stacksQuery.data ?? [];
  const catalogMeta = catalogMetaQuery.data;

  const appNameById = useMemo(() => {
    const map = new Map<string, string>();
    for (const app of apps) {
      map.set(app.id, app.name);
    }
    for (const stack of stacks) {
      if (!map.has(stack.id)) {
        map.set(stack.id, stack.name);
      }
    }
    return map;
  }, [apps, stacks]);

  const smartFilterCounts = useMemo(() => {
    const counts: Record<SmartFilterKey, number> = {
      all: apps.length,
      running: 0,
      games: 0,
      system: 0,
      dev: 0,
      media_browsers: 0,
      apps: 0,
      large: 0,
    };
    const largeBytes = 500 * 1024 * 1024;
    for (const app of apps) {
      if (app.isRunning) counts.running += 1;
      if ((app.estimatedSizeBytes || 0) >= largeBytes) counts.large += 1;
      const g = resolveSmartAppGroup(app);
      counts[g] += 1;
    }
    return counts;
  }, [apps]);

  const filteredApps = useMemo(() => {
    const q = searchQuery.trim().toLowerCase();
    const largeBytes = 500 * 1024 * 1024;
    const filtered = apps.filter((app) => {
      if (categoryFilter !== 'all' && app.category !== categoryFilter) {
        return false;
      }
      if (smartFilter === 'running' && !app.isRunning) return false;
      if (smartFilter === 'large' && (app.estimatedSizeBytes || 0) < largeBytes) return false;
      if (
        smartFilter !== 'all' &&
        smartFilter !== 'running' &&
        smartFilter !== 'large' &&
        resolveSmartAppGroup(app) !== smartFilter
      ) {
        return false;
      }
      if (!q) return true;
      return (
        app.name.toLowerCase().includes(q) ||
        app.publisher.toLowerCase().includes(q) ||
        app.installLocation.toLowerCase().includes(q) ||
        app.id.toLowerCase().includes(q)
      );
    });

    return [...filtered].sort((a, b) => {
      switch (sortOption) {
        case 'name_asc':
          return a.name.localeCompare(b.name);
        case 'name_desc':
          return b.name.localeCompare(a.name);
        case 'size_asc':
          return (a.estimatedSizeBytes || 0) - (b.estimatedSizeBytes || 0);
        case 'size_desc':
        default:
          return (b.estimatedSizeBytes || 0) - (a.estimatedSizeBytes || 0);
      }
    });
  }, [apps, searchQuery, categoryFilter, smartFilter, sortOption]);

  const stackFilterCounts = useMemo(() => {
    const counts = { detected: 0, partial: 0, all: stacks.length, not_detected: 0 };
    for (const s of stacks) {
      const status = s.detectionStatus ?? (s.detected ? 'detected' : 'not_detected');
      if (status === 'partial') {
        counts.partial += 1;
      } else if (s.detected || s.isCustom) {
        counts.detected += 1;
      } else {
        counts.not_detected += 1;
      }
    }
    return counts;
  }, [stacks]);

  const filteredStacks = useMemo(() => {
    const q = searchQuery.trim().toLowerCase();
    return stacks.filter((stack) => {
      const status = stack.detectionStatus ?? (stack.detected ? 'detected' : 'not_detected');
      if (stackFilter === 'detected' && (status === 'partial' || (!stack.detected && !stack.isCustom))) {
        return false;
      }
      if (stackFilter === 'partial' && status !== 'partial') return false;
      if (stackFilter === 'not_detected' && (status === 'partial' || stack.detected || stack.isCustom)) {
        return false;
      }
      if (!q) return true;
      return (
        stack.name.toLowerCase().includes(q) ||
        stack.description.toLowerCase().includes(q) ||
        (stack.rootPath ?? '').toLowerCase().includes(q) ||
        stack.recipeId.toLowerCase().includes(q)
      );
    });
  }, [stacks, searchQuery, stackFilter]);

  const handleToggleSelect = (appId: string) => {
    setSelectedIds((prev) => {
      const next = new Set(prev);
      if (next.has(appId)) {
        next.delete(appId);
      } else {
        next.add(appId);
      }
      return next;
    });
  };

  const handleToggleSelectAllFiltered = () => {
    setSelectedIds((prev) => {
      const next = new Set(prev);
      const allSelected =
        filteredApps.length > 0 && filteredApps.every((a) => next.has(a.id));
      if (allSelected) {
        for (const a of filteredApps) {
          next.delete(a.id);
        }
      } else {
        for (const a of filteredApps) {
          next.add(a.id);
        }
      }
      return next;
    });
  };

  const handlePackApps = (appIds: string[], mode: 'full' | 'memory_only') => {
    if (appIds.length === 0) return;
    writePackHandoff({ appIds, mode });
    void navigate({ to: '/pack' });
  };

  const handleMoveDrive = (app: InstalledApp) => {
    writeMoverHandoff({
      appId: app.id,
      sourcePath: app.installLocation || '',
      registryKeys: app.registryKey ? [app.registryKey] : [],
      envVarNames: [],
    });
    void navigate({ to: '/mover' });
  };

  const handlePackStack = (stack: DevStack) => {
    writePackHandoff({ appIds: [stack.id], mode: 'full' });
    void navigate({ to: '/pack' });
  };

  const handleMoveStack = (stack: DevStack) => {
    writeMoverHandoff({
      appId: stack.id,
      sourcePath: stack.rootPath || stack.heavyDirs[0]?.path || '',
      registryKeys: [],
      envVarNames: stack.envVars.map((e) => e.name),
    });
    void navigate({ to: '/mover' });
  };

  const handleRefresh = async () => {
    if (activeTab === 'apps') {
      setForceRefreshing(true);
      try {
        await refreshInstalledAppsCatalog(queryClient);
      } catch {
        void appsQuery.refetch();
      } finally {
        setForceRefreshing(false);
      }
    } else {
      void stacksQuery.refetch();
    }
  };

  const isRefreshing =
    activeTab === 'apps'
      ? appsQuery.isFetching || forceRefreshing
      : stacksQuery.isFetching;

  const selectedArray = useMemo(() => Array.from(selectedIds), [selectedIds]);
  const detectedStacksCount = useMemo(
    () =>
      stacks.filter(
        (s) => s.detected && s.detectionStatus !== 'partial'
      ).length,
    [stacks]
  );

  return (
    <div className="space-y-4 pb-20 min-w-0">
      {/* Page Header + Tabs */}
      <div className="flex flex-col sm:flex-row sm:items-center justify-between gap-3">
        <div className="min-w-0">
          <h1 className="text-lg sm:text-xl font-extrabold text-[var(--color-title,#0E284D)] truncate">
            {t.pages.explorer.title}
          </h1>
          <p className="text-xs sm:text-sm text-[var(--color-muted,#475E7A)] mt-1">
            {t.pages.explorer.subtitle}
          </p>
        </div>

        {/* Tab Switcher */}
        <div
          data-tour="explorer-tabs"
          className="inline-flex items-center p-1 rounded-2xl border border-[var(--surface-border,#DDE7F3)] bg-[var(--surface-card,#FFFFFF)] self-start sm:self-auto shrink-0"
        >
          <button
            type="button"
            onClick={() => setActiveTab('apps')}
            className={`inline-flex items-center gap-1.5 px-3 py-1.5 rounded-xl text-xs font-bold transition-all ${
              activeTab === 'apps'
                ? 'bg-[var(--color-primary,#00A0FF)] text-[var(--color-primary-foreground,#FFFFFF)] shadow-sm'
                : 'text-[var(--color-muted,#475E7A)] hover:text-[var(--color-title,#0E284D)]'
            }`}
          >
            <Layers className="w-3.5 h-3.5 shrink-0" />
            <span>{copy.tabs.installedApps}</span>
            <span className="px-1.5 py-0.2 rounded-full text-[10px] bg-black/10 dark:bg-white/10 tabular-nums">
              {apps.length}
            </span>
          </button>

          <button
            type="button"
            onClick={() => setActiveTab('stacks')}
            className={`inline-flex items-center gap-1.5 px-3 py-1.5 rounded-xl text-xs font-bold transition-all ${
              activeTab === 'stacks'
                ? 'bg-[var(--color-primary,#00A0FF)] text-[var(--color-primary-foreground,#FFFFFF)] shadow-sm'
                : 'text-[var(--color-muted,#475E7A)] hover:text-[var(--color-title,#0E284D)]'
            }`}
          >
            <Boxes className="w-3.5 h-3.5 shrink-0" />
            <span>{copy.tabs.devStacks}</span>
            <span className="px-1.5 py-0.2 rounded-full text-[10px] bg-black/10 dark:bg-white/10 tabular-nums">
              {detectedStacksCount}/{stacks.length}
            </span>
          </button>
        </div>
      </div>

      {/* Filter & Search Toolbar */}
      <Card className="p-3 sm:p-4">
        <div className="flex flex-wrap items-center gap-2.5">
          <div className="relative flex-1 min-w-[240px]">
            <Search className="w-4 h-4 text-[var(--color-muted,#475E7A)] absolute top-1/2 -translate-y-1/2 start-3 pointer-events-none" />
            <Input
              value={searchQuery}
              onChange={(e) => setSearchQuery(e.target.value)}
              placeholder={
                activeTab === 'apps'
                  ? copy.toolbar.searchApps
                  : copy.toolbar.searchStacks
              }
              className="ps-9 pe-8 h-9 text-xs sm:text-sm"
            />
            {searchQuery && (
              <button
                type="button"
                onClick={() => setSearchQuery('')}
                aria-label="Clear search"
                className="absolute top-1/2 -translate-y-1/2 end-2.5 p-1 rounded text-[var(--color-muted,#475E7A)] hover:text-[var(--color-title,#0E284D)]"
              >
                <X className="w-3.5 h-3.5" />
              </button>
            )}
          </div>

          <div className="flex flex-wrap items-center gap-2 min-w-0 max-w-full">
            {activeTab === 'apps' ? (
              <>
                <select
                  value={categoryFilter}
                  onChange={(e) => setCategoryFilter(e.target.value as CategoryFilter)}
                  className="h-9 rounded-xl border border-[var(--surface-border,#DDE7F3)] bg-[var(--background,#F3F7FC)]/70 dark:bg-slate-900/70 px-3 text-xs font-semibold text-[var(--color-title,#0E284D)] focus:border-[var(--color-primary,#00A0FF)] focus:outline-none"
                >
                  <option value="all">{copy.toolbar.allCategories}</option>
                  <option value="app">{copy.toolbar.catApp}</option>
                  <option value="dev_stack">{copy.toolbar.catDevStack}</option>
                  <option value="portable">{copy.toolbar.catPortable}</option>
                </select>

                <select
                  value={sortOption}
                  onChange={(e) => setSortOption(e.target.value as SortOption)}
                  className="h-9 rounded-xl border border-[var(--surface-border,#DDE7F3)] bg-[var(--background,#F3F7FC)]/70 dark:bg-slate-900/70 px-3 text-xs font-semibold text-[var(--color-title,#0E284D)] focus:border-[var(--color-primary,#00A0FF)] focus:outline-none"
                >
                  <option value="size_desc">{copy.toolbar.sortSizeDesc}</option>
                  <option value="size_asc">{copy.toolbar.sortSizeAsc}</option>
                  <option value="name_asc">{copy.toolbar.sortNameAsc}</option>
                  <option value="name_desc">{copy.toolbar.sortNameDesc}</option>
                </select>

                <Button
                  variant="outline"
                  size="sm"
                  onClick={handleToggleSelectAllFiltered}
                  disabled={filteredApps.length === 0}
                >
                  <CheckSquare className="w-3.5 h-3.5" />
                  <span>{copy.toolbar.selectAllFiltered}</span>
                </Button>

                <Button
                  variant="primary"
                  size="sm"
                  onClick={() => setCustomAppModalOpen(true)}
                >
                  <Plus className="w-3.5 h-3.5" />
                  <span>{copy.addCustomAppBtn}</span>
                </Button>
              </>
            ) : (
              <div
                data-testid="stack-filter-pills"
                className="flex flex-wrap items-center gap-1.5"
              >
                {(
                  [
                    {
                      key: 'detected' as const,
                      label: language === 'ar' ? 'مكتشفة' : 'Detected',
                      count: stackFilterCounts.detected,
                    },
                    {
                      key: 'partial' as const,
                      label:
                        language === 'ar'
                          ? 'ملفات متبقية (ناقصة)'
                          : 'Leftover files (partial)',
                      count: stackFilterCounts.partial,
                    },
                    {
                      key: 'all' as const,
                      label: language === 'ar' ? 'الكل' : 'All',
                      count: stackFilterCounts.all,
                    },
                    {
                      key: 'not_detected' as const,
                      label: language === 'ar' ? 'غير مثبتة' : 'Not detected',
                      count: stackFilterCounts.not_detected,
                    },
                  ] as const
                ).map((pill) => {
                  const active = stackFilter === pill.key;
                  return (
                    <button
                      key={pill.key}
                      type="button"
                      data-testid={`stack-filter-${pill.key}`}
                      onClick={() => setStackFilter(pill.key)}
                      className={`inline-flex items-center gap-1.5 px-2.5 py-1 rounded-full text-xs font-bold border transition-all ${
                        active
                          ? 'bg-[var(--color-primary,#00A0FF)] text-[var(--color-primary-foreground,#FFFFFF)] border-[var(--color-primary,#00A0FF)] shadow-xs'
                          : 'border-[var(--surface-border,#DDE7F3)] text-[var(--color-muted,#475E7A)] hover:text-[var(--color-title,#0E284D)] hover:border-[var(--color-primary,#00A0FF)]/50'
                      }`}
                    >
                      <span>{pill.label}</span>
                      <span
                        className={`px-1.5 py-0 rounded-full text-[10px] tabular-nums ${
                          active ? 'bg-white/20 text-white' : 'bg-slate-500/10'
                        }`}
                      >
                        {pill.count}
                      </span>
                    </button>
                  );
                })}
              </div>
            )}

            <Button
              variant="secondary"
              size="sm"
              onClick={() => void handleRefresh()}
              loading={isRefreshing}
            >
              {!isRefreshing && <RefreshCw className="w-3.5 h-3.5" />}
              <span>{copy.toolbar.refresh}</span>
            </Button>

            {activeTab === 'apps' && catalogMeta && (
              <Badge
                variant={catalogMeta.fromCache ? 'neutral' : 'success'}
                className="py-1 text-[10px] tabular-nums"
                title={catalogMeta.scanTimestamp}
              >
                {catalogMeta.fromCache
                  ? language === 'ar'
                    ? `مخزن مؤقت • ${catalogMeta.lastScanMs}ms`
                    : `Cached • ${catalogMeta.lastScanMs}ms`
                  : language === 'ar'
                    ? `محدّث • ${catalogMeta.lastScanMs}ms`
                    : `Fresh • ${catalogMeta.lastScanMs}ms`}
              </Badge>
            )}

            <Badge variant="neutral" className="py-1">
              {activeTab === 'apps'
                ? copy.toolbar.showingCount(filteredApps.length, apps.length)
                : copy.toolbar.showingCount(filteredStacks.length, stacks.length)}
            </Badge>
          </div>
        </div>

        {activeTab === 'apps' && (
          <div
            data-tour="explorer-filters"
            className="flex flex-wrap items-center gap-1.5 pt-2.5 mt-2.5 border-t border-[var(--surface-border,#DDE7F3)]"
          >
            {(
              [
                { key: 'all', label: copy.smartFilters.all, icon: Layers },
                { key: 'running', label: copy.smartFilters.running, icon: Activity },
                { key: 'games', label: copy.smartFilters.games, icon: Gamepad2 },
                { key: 'system', label: copy.smartFilters.system, icon: Cpu },
                { key: 'dev', label: copy.smartFilters.dev, icon: Code2 },
                { key: 'media_browsers', label: copy.smartFilters.media_browsers, icon: Globe },
                { key: 'apps', label: copy.smartFilters.apps, icon: AppWindow },
                { key: 'large', label: copy.smartFilters.large, icon: HardDrive },
              ] as const
            ).map((pill) => {
              const Icon = pill.icon;
              const active = smartFilter === pill.key;
              const count = smartFilterCounts[pill.key];
              return (
                <button
                  key={pill.key}
                  type="button"
                  onClick={() => setSmartFilter(pill.key)}
                  className={`inline-flex items-center gap-1.5 px-2.5 py-1 rounded-full text-xs font-bold border transition-all ${
                    active
                      ? 'bg-[var(--color-primary,#00A0FF)] text-[var(--color-primary-foreground,#FFFFFF)] border-[var(--color-primary,#00A0FF)] shadow-xs'
                      : 'border-[var(--surface-border,#DDE7F3)] text-[var(--color-muted,#475E7A)] hover:text-[var(--color-title,#0E284D)] hover:border-[var(--color-primary,#00A0FF)]/50'
                  }`}
                >
                  {pill.key === 'running' ? (
                    <span
                      className={`w-2 h-2 rounded-full ${
                        active ? 'bg-white animate-pulse' : 'bg-emerald-500 animate-pulse'
                      }`}
                    />
                  ) : (
                    <Icon className="w-3.5 h-3.5 shrink-0" />
                  )}
                  <span>{pill.label}</span>
                  <span
                    className={`px-1.5 py-0 rounded-full text-[10px] tabular-nums ${
                      active ? 'bg-white/20 text-white' : 'bg-slate-500/10'
                    }`}
                  >
                    {count}
                  </span>
                </button>
              );
            })}
          </div>
        )}
      </Card>

      {/* Main Content Tab */}
      {activeTab === 'apps' ? (
        <InstalledAppsTable
          apps={filteredApps}
          selectedIds={selectedIds}
          appNameById={appNameById}
          isLoading={appsQuery.isPending}
          isError={appsQuery.isError}
          error={appsQuery.error}
          isDesktopRuntime={isDesktopRuntime}
          onRetry={() => void appsQuery.refetch()}
          onToggleSelect={handleToggleSelect}
          onToggleSelectAllFiltered={handleToggleSelectAllFiltered}
          onPackFull={(app) => handlePackApps([app.id], 'full')}
          onPackMemory={(app) => handlePackApps([app.id], 'memory_only')}
          onMoveDrive={handleMoveDrive}
          onInspect={(target) => setInspectTarget(target)}
          onRemoveCustomApp={(id) => removeCustomAppMutation.mutate(id)}
        />
      ) : (
        <DevStacksGrid
          stacks={filteredStacks}
          isLoading={stacksQuery.isPending}
          isError={stacksQuery.isError}
          error={stacksQuery.error}
          isDesktopRuntime={isDesktopRuntime}
          onRetry={() => void stacksQuery.refetch()}
          onPackStack={handlePackStack}
          onInspectStack={(target) => setInspectTarget(target)}
          onMoveStack={handleMoveStack}
          onOpenAddCustom={() => setCustomModalOpen(true)}
          onRemoveCustomStack={(id) => removeCustomStackMutation.mutate(id)}
        />
      )}

      {/* Floating Bottom Action Bar for Multi-select */}
      {selectedArray.length > 0 && (
        <div className="fixed bottom-16 md:bottom-5 left-1/2 -translate-x-1/2 z-40 w-[calc(100%-1.5rem)] max-w-2xl">
          <div className="rounded-2xl border border-[var(--color-primary,#00A0FF)]/40 bg-[var(--surface-card,#FFFFFF)]/95 backdrop-blur-xl shadow-2xl px-3.5 py-2.5 flex flex-wrap items-center justify-between gap-2">
            <div className="flex items-center gap-2 min-w-0">
              <Badge variant="primary" className="tabular-nums">
                {selectedArray.length}
              </Badge>
              <button
                type="button"
                onClick={() => setSelectedIds(new Set())}
                className="text-xs font-semibold text-[var(--color-muted,#475E7A)] hover:text-[var(--color-title,#0E284D)] transition-colors"
              >
                {copy.actions.clearSelection}
              </button>
            </div>

            <div className="flex flex-wrap items-center gap-2">
              <Button
                variant="secondary"
                size="sm"
                onClick={() => handlePackApps(selectedArray, 'memory_only')}
              >
                <Database className="w-3.5 h-3.5" />
                <span>{copy.actions.memorySelected(selectedArray.length)}</span>
              </Button>
              <Button
                variant="primary"
                size="sm"
                onClick={() => handlePackApps(selectedArray, 'full')}
              >
                <PackagePlus className="w-3.5 h-3.5" />
                <span>{copy.actions.bundleSelected(selectedArray.length)}</span>
              </Button>
            </div>
          </div>
        </div>
      )}

      {/* Deep Footprint Inspector Modal */}
      <FootprintInspectorModal
        target={inspectTarget}
        onClose={() => setInspectTarget(null)}
        appNameById={appNameById}
      />

      {/* Custom Dev Stack Modal */}
      <CustomDevStackModal
        openModal={customModalOpen}
        onClose={() => setCustomModalOpen(false)}
        onSave={async (stack) => {
          await addCustomStackMutation.mutateAsync(stack);
        }}
        isSaving={addCustomStackMutation.isPending}
      />

      {/* Custom App / Game Dual EXE/Folder Modal */}
      <CustomAppModal
        openModal={customAppModalOpen}
        onClose={() => setCustomAppModalOpen(false)}
        onSave={async (app) => {
          await addCustomAppMutation.mutateAsync(app);
        }}
        isSaving={addCustomAppMutation.isPending}
      />
    </div>
  );
};

export default ExplorerPage;
