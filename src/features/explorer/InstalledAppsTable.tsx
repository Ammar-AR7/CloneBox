import React, { useEffect, useMemo, useRef, useState } from 'react';
import {
  createColumnHelper,
  flexRender,
  getCoreRowModel,
  getSortedRowModel,
  useReactTable,
  type SortingState,
} from '@tanstack/react-table';
import { useVirtualizer } from '@tanstack/react-virtual';
import {
  AlertTriangle,
  AppWindow,
  ArrowDown,
  ArrowUp,
  ArrowUpDown,
  Code2,
  Cpu,
  Database,
  Gamepad2,
  Globe,
  HardDrive,
  Link2,
  Package,
  PackagePlus,
  RefreshCw,
  ScanSearch,
  Trash2,
} from 'lucide-react';
import { Badge, Button, Card, EmptyState } from '@/shared/ui';
import { useUIStore } from '@/core/store/useUIStore';
import type { InstalledApp, SmartAppGroup } from '@/types/clonebox';
import type { InspectTarget } from './FootprintInspectorModal';
import { BidiBytes } from '@/shared/utils/format';
import {
  getExplorerCopy,
  getSmartGroupLabel,
  normalizeIconSrc,
  resolveSmartAppGroup,
} from './utils';

interface InstalledAppsTableProps {
  apps: InstalledApp[];
  selectedIds: Set<string>;
  appNameById: Map<string, string>;
  isLoading: boolean;
  isError: boolean;
  error: unknown;
  isDesktopRuntime: boolean;
  onRetry: () => void;
  onToggleSelect: (appId: string) => void;
  onToggleSelectAllFiltered: () => void;
  onPackFull: (app: InstalledApp) => void;
  onPackMemory: (app: InstalledApp) => void;
  onMoveDrive: (app: InstalledApp) => void;
  onInspect: (target: InspectTarget) => void;
  onRemoveCustomApp?: (id: string) => void;
}

const columnHelper = createColumnHelper<InstalledApp>();

const GROUP_FALLBACK_META: Record<
  SmartAppGroup,
  { icon: React.ComponentType<{ className?: string }>; bg: string; color: string }
> = {
  games: { icon: Gamepad2, bg: 'bg-purple-500/12 border-purple-500/25', color: 'text-purple-500' },
  system: { icon: Cpu, bg: 'bg-amber-500/12 border-amber-500/25', color: 'text-amber-500' },
  dev: { icon: Code2, bg: 'bg-[#00A0FF]/12 border-[#00A0FF]/25', color: 'text-[#00A0FF]' },
  media_browsers: {
    icon: Globe,
    bg: 'bg-emerald-500/12 border-emerald-500/25',
    color: 'text-emerald-500',
  },
  apps: { icon: AppWindow, bg: 'bg-[#00A0FF]/10 border-[#00A0FF]/20', color: 'text-[#00A0FF]' },
};

const AppIconThumb: React.FC<{
  iconBase64?: string;
  name: string;
  group: SmartAppGroup;
  isRunning?: boolean;
}> = ({ iconBase64, name, group, isRunning }) => {
  const [failed, setFailed] = useState(false);
  const src = normalizeIconSrc(iconBase64);
  const fallbackMeta = GROUP_FALLBACK_META[group] ?? GROUP_FALLBACK_META.apps;
  const FallbackIcon = fallbackMeta.icon;

  return (
    <div className="relative shrink-0">
      {!src || failed ? (
        <div
          className={`w-8 h-8 rounded-lg border flex items-center justify-center shadow-2xs ${fallbackMeta.bg} ${fallbackMeta.color}`}
        >
          <FallbackIcon className="w-4 h-4" />
        </div>
      ) : (
        <div className="w-8 h-8 rounded-lg border border-[var(--surface-border,#DDE7F3)] bg-[var(--surface-card,#FFFFFF)] flex items-center justify-center overflow-hidden p-0.5 shadow-2xs">
          <img
            src={src}
            alt={name}
            decoding="async"
            className="w-full h-full object-contain drop-shadow-[0_1px_1px_rgba(0,0,0,0.08)]"
            style={{ imageRendering: 'auto' }}
            onError={() => setFailed(true)}
          />
        </div>
      )}

      {isRunning && (
        <span
          className="absolute -top-0.5 -end-0.5 flex h-2.5 w-2.5"
          title={name}
        >
          <span className="animate-ping absolute inline-flex h-full w-full rounded-full bg-emerald-400 opacity-75" />
          <span className="relative inline-flex rounded-full h-2.5 w-2.5 bg-emerald-500 border-[1.5px] border-[var(--surface-card,#FFFFFF)]" />
        </span>
      )}
    </div>
  );
};

export const InstalledAppsTable: React.FC<InstalledAppsTableProps> = ({
  apps,
  selectedIds,
  appNameById,
  isLoading,
  isError,
  error,
  isDesktopRuntime,
  onRetry,
  onToggleSelect,
  onToggleSelectAllFiltered,
  onPackFull,
  onPackMemory,
  onMoveDrive,
  onInspect,
  onRemoveCustomApp,
}) => {
  const language = useUIStore((s) => s.language);
  const copy = getExplorerCopy(language);
  const listContainerRef = useRef<HTMLDivElement>(null);
  const [sorting, setSorting] = useState<SortingState>([]);
  const [mainScrollEl, setMainScrollEl] = useState<HTMLElement | null>(null);
  const [scrollMargin, setScrollMargin] = useState(0);

  useEffect(() => {
    const el = document.getElementById('clonebox-main-scroll');
    setMainScrollEl(el);
    if (!el || !listContainerRef.current) return;
    const updateMargin = () => {
      if (!listContainerRef.current) return;
      const listRect = listContainerRef.current.getBoundingClientRect();
      const scrollRect = el.getBoundingClientRect();
      const next = Math.max(0, Math.round(listRect.top - scrollRect.top + el.scrollTop));
      setScrollMargin(next);
    };
    updateMargin();
    window.addEventListener('resize', updateMargin);
    return () => window.removeEventListener('resize', updateMargin);
  }, [apps.length]);

  const allFilteredSelected =
    apps.length > 0 && apps.every((app) => selectedIds.has(app.id));
  const someFilteredSelected =
    !allFilteredSelected && apps.some((app) => selectedIds.has(app.id));

  const columns = useMemo(
    () => [
      columnHelper.display({
        id: 'select',
        header: () => (
          <input
            type="checkbox"
            checked={allFilteredSelected}
            ref={(el) => {
              if (el) el.indeterminate = someFilteredSelected;
            }}
            onChange={onToggleSelectAllFiltered}
            aria-label={copy.toolbar.selectAllFiltered}
            className="w-4 h-4 rounded border-[var(--surface-border,#DDE7F3)] accent-[#00A0FF] cursor-pointer"
          />
        ),
        cell: ({ row }) => {
          const app = row.original;
          const checked = selectedIds.has(app.id);
          return (
            <input
              type="checkbox"
              checked={checked}
              onChange={() => onToggleSelect(app.id)}
              aria-label={app.name}
              className="w-4 h-4 rounded border-[var(--surface-border,#DDE7F3)] accent-[#00A0FF] cursor-pointer"
            />
          );
        },
      }),
      columnHelper.accessor('name', {
        header: () => <span>{copy.table.app}</span>,
        cell: ({ row }) => {
          const app = row.original;
          const group = resolveSmartAppGroup(app);
          return (
            <div className="flex items-center gap-2.5 min-w-0">
              <AppIconThumb
                iconBase64={app.iconBase64}
                name={app.name}
                group={group}
                isRunning={app.isRunning}
              />
              <div className="min-w-0 flex-1 space-y-0.5">
                <div className="flex flex-nowrap items-center gap-1.5 min-w-0 overflow-hidden">
                  <span
                    className="text-xs font-bold text-[var(--color-title,#0E284D)] truncate"
                    title={app.name}
                  >
                    {app.name}
                  </span>
                  {app.isRunning && (
                    <Badge variant="success" className="text-[9px] px-1.5 py-0 gap-1 shrink-0">
                      <span className="w-1.5 h-1.5 rounded-full bg-emerald-500 animate-pulse" />
                      <span>{copy.tableRunningBadge}</span>
                    </Badge>
                  )}
                  {app.isCustom && (
                    <Badge variant="warning" className="text-[9px] px-1.5 py-0 shrink-0">
                      {copy.tableCustomBadge}
                    </Badge>
                  )}
                  {app.version && (
                    <Badge variant="neutral" className="text-[9px] px-1.5 py-0 font-mono shrink-0">
                      v{app.version}
                    </Badge>
                  )}
                  <Badge variant="primary" className="text-[9px] px-1.5 py-0 shrink-0">
                    {getSmartGroupLabel(group, language)}
                  </Badge>
                </div>
                <div className="flex flex-nowrap items-center gap-x-1.5 text-[10px] text-[var(--color-muted,#475E7A)] overflow-hidden">
                  <span className="truncate max-w-[180px]">
                    {app.publisher || copy.table.unknownPublisher}
                  </span>
                  {app.installLocation && (
                    <span
                      dir="ltr"
                      className="hidden sm:inline font-mono text-[10px] opacity-75 truncate"
                      title={app.installLocation}
                    >
                      • {app.installLocation}
                    </span>
                  )}
                </div>

                {/* Compact size on narrow viewports (< lg) */}
                <div className="flex items-center gap-1 lg:hidden">
                  <span className="text-[10px] font-bold tabular-nums text-[var(--color-muted,#475E7A)]">
                    <BidiBytes bytes={app.estimatedSizeBytes} lang={language} />
                  </span>
                </div>
              </div>
            </div>
          );
        },
      }),
      columnHelper.accessor('estimatedSizeBytes', {
        header: () => <span>{copy.table.size}</span>,
        cell: ({ row }) => (
          <span className="text-xs font-bold tabular-nums text-[var(--color-title,#0E284D)]">
            <BidiBytes bytes={row.original.estimatedSizeBytes} lang={language} />
          </span>
        ),
      }),
      columnHelper.display({
        id: 'linkedAppIds',
        header: () => <span>{copy.table.deps}</span>,
        cell: ({ row }) => {
          const deps = row.original.linkedAppIds;
          if (!deps || deps.length === 0) {
            return (
              <span className="text-[11px] text-[var(--color-muted,#475E7A)]">
                {copy.table.noDeps}
              </span>
            );
          }
          return (
            <div className="flex flex-wrap gap-1 min-w-0">
              {deps.slice(0, 2).map((depId) => (
                <Badge
                  key={depId}
                  variant="primary"
                  className="text-[10px] max-w-[130px] truncate"
                  title={appNameById.get(depId) || depId}
                >
                  <Link2 className="w-2.5 h-2.5 shrink-0" />
                  <span className="truncate">{appNameById.get(depId) || depId}</span>
                </Badge>
              ))}
              {deps.length > 2 && (
                <Badge variant="neutral" className="text-[10px]">
                  +{deps.length - 2}
                </Badge>
              )}
            </div>
          );
        },
      }),
      columnHelper.display({
        id: 'actions',
        header: () => <span>{copy.table.actions}</span>,
        cell: ({ row }) => {
          const app = row.original;
          return (
            <div className="flex items-center justify-end gap-1">
              <Button
                variant="primary"
                size="sm"
                className="h-7 px-2 py-0 text-[11px]"
                title={copy.actions.packFull}
                onClick={() => onPackFull(app)}
              >
                <PackagePlus className="w-3.5 h-3.5" />
                <span className="hidden xl:inline">{copy.actions.packFull}</span>
              </Button>
              <Button
                variant="secondary"
                size="sm"
                className="h-7 px-2 py-0 text-[11px]"
                title={copy.actions.packMemory}
                onClick={() => onPackMemory(app)}
              >
                <Database className="w-3.5 h-3.5" />
                <span className="hidden xl:inline">{copy.actions.packMemory}</span>
              </Button>
              <Button
                variant="outline"
                size="sm"
                className="h-7 w-7 p-0 text-[11px]"
                title={copy.actions.moveDrive}
                disabled={!app.installLocation}
                onClick={() => onMoveDrive(app)}
              >
                <HardDrive className="w-3.5 h-3.5" />
                <span className="sr-only">{copy.actions.moveDrive}</span>
              </Button>
              <Button
                variant="ghost"
                size="sm"
                className="h-7 w-7 p-0 text-[11px]"
                title={copy.actions.inspectFootprint}
                onClick={() =>
                  onInspect({
                    id: app.id,
                    name: app.name,
                    version: app.version,
                    iconBase64: app.iconBase64,
                    installLocation: app.installLocation,
                    registryKey: app.registryKey,
                  })
                }
              >
                <ScanSearch className="w-3.5 h-3.5" />
                <span className="sr-only">{copy.actions.inspectFootprint}</span>
              </Button>
              {app.isCustom && onRemoveCustomApp && (
                <Button
                  variant="ghost"
                  size="sm"
                  className="h-7 w-7 p-0 text-[11px] text-rose-500 hover:text-rose-600 hover:bg-rose-500/10"
                  title={copy.removeCustomAppTitle}
                  onClick={() => onRemoveCustomApp(app.id)}
                >
                  <Trash2 className="w-3.5 h-3.5" />
                </Button>
              )}
            </div>
          );
        },
      }),
    ],
    [
      allFilteredSelected,
      someFilteredSelected,
      selectedIds,
      appNameById,
      language,
      copy,
      onToggleSelect,
      onToggleSelectAllFiltered,
      onPackFull,
      onPackMemory,
      onMoveDrive,
      onInspect,
      onRemoveCustomApp,
    ]
  );

  const table = useReactTable({
    data: apps,
    columns,
    state: { sorting },
    onSortingChange: setSorting,
    getCoreRowModel: getCoreRowModel(),
    getSortedRowModel: getSortedRowModel(),
    getRowId: (row) => row.id,
  });

  const rows = table.getRowModel().rows;

  const rowVirtualizer = useVirtualizer({
    count: rows.length,
    getScrollElement: () => mainScrollEl,
    getItemKey: (index) => rows[index]?.id ?? index,
    estimateSize: () => 62,
    overscan: 10,
    scrollMargin,
  });

  if (isLoading) {
    return (
      <Card className="p-10 flex flex-col items-center justify-center gap-3 text-center">
        <div className="w-8 h-8 rounded-full border-2 border-[#00A0FF] border-t-transparent animate-spin" />
        <p className="text-xs font-semibold text-[var(--color-muted,#475E7A)]">
          {copy.states.scanningApps}
        </p>
      </Card>
    );
  }

  if (isError) {
    return (
      <Card className="p-6 flex flex-col items-center justify-center gap-3 text-center border-rose-500/30">
        <AlertTriangle className="w-8 h-8 text-rose-500" />
        <div className="space-y-1 max-w-md">
          <h3 className="text-sm font-bold text-[var(--color-title,#0E284D)]">
            {copy.states.scanFailed}
          </h3>
          <p className="text-xs text-[var(--color-muted,#475E7A)] break-all">
            {error instanceof Error ? error.message : String(error)}
          </p>
          {!isDesktopRuntime && (
            <p className="text-[11px] text-amber-600 dark:text-amber-400 pt-1">
              {copy.states.desktopNotice}
            </p>
          )}
        </div>
        <Button variant="outline" size="sm" onClick={onRetry}>
          <RefreshCw className="w-3.5 h-3.5" />
          <span>{copy.states.retry}</span>
        </Button>
      </Card>
    );
  }

  if (apps.length === 0) {
    return (
      <EmptyState
        icon={Package}
        title={copy.states.emptyAppsTitle}
        description={copy.states.emptyAppsDesc}
        action={
          <Button variant="outline" size="sm" onClick={onRetry}>
            <RefreshCw className="w-3.5 h-3.5" />
            <span>{copy.toolbar.refresh}</span>
          </Button>
        }
      />
    );
  }

  const virtualItems = rowVirtualizer.getVirtualItems();
  const useStandardRows = !mainScrollEl;

  return (
    <Card className="p-0 overflow-visible" data-testid="installed-apps-table-card">
      {/* Sticky Header Row attached to unified page scroll */}
      <div className="sticky top-0 z-10 border-b border-[var(--surface-border,#DDE7F3)] bg-[var(--surface-card,#FFFFFF)]/95 backdrop-blur-md px-3 sm:px-4 py-2 rounded-t-2xl">
        {table.getHeaderGroups().map((headerGroup) => (
          <div
            key={headerGroup.id}
            className="grid grid-cols-[24px_minmax(0,1fr)_auto] lg:grid-cols-[24px_minmax(0,1.9fr)_90px_minmax(0,0.9fr)_auto] items-center gap-2 sm:gap-3 text-[11px] font-bold text-[var(--color-muted,#475E7A)]"
          >
            {headerGroup.headers.map((header) => {
              const id = header.column.id;
              const canSort = header.column.getCanSort();
              const sorted = header.column.getIsSorted();
              const hiddenClass =
                id === 'estimatedSizeBytes' || id === 'linkedAppIds'
                  ? 'hidden lg:flex'
                  : 'flex';

              return (
                <div
                  key={header.id}
                  className={`${hiddenClass} items-center ${
                    id === 'actions' ? 'justify-end' : ''
                  }`}
                >
                  {canSort ? (
                    <button
                      type="button"
                      onClick={header.column.getToggleSortingHandler()}
                      className="inline-flex items-center gap-1 hover:text-[var(--color-title,#0E284D)] transition-colors"
                    >
                      {flexRender(header.column.columnDef.header, header.getContext())}
                      {sorted === 'asc' ? (
                        <ArrowUp className="w-3 h-3 text-[var(--color-primary,#00A0FF)]" />
                      ) : sorted === 'desc' ? (
                        <ArrowDown className="w-3 h-3 text-[var(--color-primary,#00A0FF)]" />
                      ) : (
                        <ArrowUpDown className="w-3 h-3 opacity-50" />
                      )}
                    </button>
                  ) : (
                    flexRender(header.column.columnDef.header, header.getContext())
                  )}
                </div>
              );
            })}
          </div>
        ))}
      </div>

      {/* Unified Page-Scrolled Rows Container (NO inner fixed-height scrollbar) */}
      <div ref={listContainerRef} data-testid="installed-apps-rows">
        {useStandardRows ? (
          <div>
            {rows.map((row) => {
              const isSelected = selectedIds.has(row.original.id);
              return (
                <div
                  key={row.id}
                  className={`px-3 sm:px-4 py-1.5 sm:py-2 border-b border-[var(--surface-border,#DDE7F3)] last:border-b-0 transition-colors ${
                    isSelected ? 'bg-[#00A0FF]/[0.07]' : 'hover:bg-slate-500/[0.04]'
                  }`}
                >
                  <div className="grid grid-cols-[24px_minmax(0,1fr)_auto] lg:grid-cols-[24px_minmax(0,1.9fr)_90px_minmax(0,0.9fr)_auto] items-center gap-2 sm:gap-3">
                    {row.getVisibleCells().map((cell) => {
                      const colId = cell.column.id;
                      const hiddenClass =
                        colId === 'estimatedSizeBytes' || colId === 'linkedAppIds'
                          ? 'hidden lg:flex'
                          : 'flex';
                      return (
                        <div
                          key={cell.id}
                          className={`${hiddenClass} items-center min-w-0 ${
                            colId === 'actions' ? 'justify-end' : ''
                          }`}
                        >
                          {flexRender(cell.column.columnDef.cell, cell.getContext())}
                        </div>
                      );
                    })}
                  </div>
                </div>
              );
            })}
          </div>
        ) : (
          <div
            style={{
              height: `${rowVirtualizer.getTotalSize()}px`,
              width: '100%',
              position: 'relative',
            }}
          >
            {virtualItems.map((virtualRow) => {
              const row = rows[virtualRow.index];
              const isSelected = selectedIds.has(row.original.id);

              return (
                <div
                  key={row.id}
                  data-index={virtualRow.index}
                  ref={rowVirtualizer.measureElement}
                  style={{
                    position: 'absolute',
                    top: 0,
                    left: 0,
                    width: '100%',
                    transform: `translateY(${virtualRow.start - scrollMargin}px)`,
                  }}
                  className={`px-3 sm:px-4 py-1.5 sm:py-2 border-b border-[var(--surface-border,#DDE7F3)] transition-colors ${
                    isSelected ? 'bg-[#00A0FF]/[0.07]' : 'hover:bg-slate-500/[0.04]'
                  }`}
                >
                  <div className="grid grid-cols-[24px_minmax(0,1fr)_auto] lg:grid-cols-[24px_minmax(0,1.9fr)_90px_minmax(0,0.9fr)_auto] items-center gap-2 sm:gap-3">
                    {row.getVisibleCells().map((cell) => {
                      const colId = cell.column.id;
                      const hiddenClass =
                        colId === 'estimatedSizeBytes' || colId === 'linkedAppIds'
                          ? 'hidden lg:flex'
                          : 'flex';
                      return (
                        <div
                          key={cell.id}
                          className={`${hiddenClass} items-center min-w-0 ${
                            colId === 'actions' ? 'justify-end' : ''
                          }`}
                        >
                          {flexRender(cell.column.columnDef.cell, cell.getContext())}
                        </div>
                      );
                    })}
                  </div>
                </div>
              );
            })}
          </div>
        )}
      </div>
    </Card>
  );
};
