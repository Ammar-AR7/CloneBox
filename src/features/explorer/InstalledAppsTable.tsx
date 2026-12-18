import React, { useMemo, useRef, useState } from 'react';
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
  getCategoryLabel,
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
          className={`w-11 h-11 rounded-xl border flex items-center justify-center shadow-xs ${fallbackMeta.bg} ${fallbackMeta.color}`}
        >
          <FallbackIcon className="w-5 h-5" />
        </div>
      ) : (
        <div className="w-11 h-11 rounded-xl border border-[var(--surface-border,#DDE7F3)] bg-[var(--surface-card,#FFFFFF)] flex items-center justify-center overflow-hidden p-1 shadow-xs">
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
          className="absolute -top-1 -end-1 flex h-3 w-3"
          title={name}
        >
          <span className="animate-ping absolute inline-flex h-full w-full rounded-full bg-emerald-400 opacity-75" />
          <span className="relative inline-flex rounded-full h-3 w-3 bg-emerald-500 border-2 border-[var(--surface-card,#FFFFFF)]" />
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
  const scrollContainerRef = useRef<HTMLDivElement>(null);
  const [sorting, setSorting] = useState<SortingState>([]);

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
            <div className="flex items-start gap-3 min-w-0">
              <AppIconThumb
                iconBase64={app.iconBase64}
                name={app.name}
                group={group}
                isRunning={app.isRunning}
              />
              <div className="min-w-0 flex-1 space-y-1">
                <div className="flex flex-wrap items-center gap-1.5 min-w-0">
                  <span
                    className="text-xs sm:text-sm font-bold text-[var(--color-title,#0E284D)] truncate max-w-full"
                    title={app.name}
                  >
                    {app.name}
                  </span>
                  {app.isRunning && (
                    <Badge variant="success" className="text-[10px] px-2 py-0 gap-1">
                      <span className="w-1.5 h-1.5 rounded-full bg-emerald-500 animate-pulse" />
                      <span>{copy.tableRunningBadge}</span>
                    </Badge>
                  )}
                  {app.isCustom && (
                    <Badge variant="warning" className="text-[10px] px-2 py-0">
                      {copy.tableCustomBadge}
                    </Badge>
                  )}
                  {app.version && (
                    <Badge variant="neutral" className="text-[10px] px-2 py-0">
                      v{app.version}
                    </Badge>
                  )}
                  <Badge variant="primary" className="text-[10px] px-2 py-0">
                    {getSmartGroupLabel(group, language)}
                  </Badge>
                  <Badge variant="neutral" className="text-[10px] px-2 py-0">
                    {getCategoryLabel(app.category, language)}
                  </Badge>
                </div>
                <div className="flex flex-wrap items-center gap-x-2 gap-y-0.5 text-[11px] text-[var(--color-muted,#475E7A)]">
                  <span className="truncate max-w-[200px]">
                    {app.publisher || copy.table.unknownPublisher}
                  </span>
                  {app.installLocation && (
                    <span
                      dir="ltr"
                      className="hidden sm:inline font-mono text-[10px] opacity-80 truncate max-w-[240px]"
                      title={app.installLocation}
                    >
                      • {app.installLocation}
                    </span>
                  )}
                </div>

                {/* Compact deps & size shown on narrow viewports (< lg) */}
                <div className="flex flex-wrap items-center gap-1.5 lg:hidden pt-0.5">
                  <Badge variant="neutral" className="text-[10px] tabular-nums">
                    <BidiBytes bytes={app.estimatedSizeBytes} lang={language} />
                  </Badge>
                  {app.linkedAppIds.slice(0, 2).map((depId) => (
                    <Badge key={depId} variant="primary" className="text-[10px]">
                      <Link2 className="w-2.5 h-2.5" />
                      <span>{appNameById.get(depId) || depId}</span>
                    </Badge>
                  ))}
                  {app.linkedAppIds.length > 2 && (
                    <Badge variant="neutral" className="text-[10px]">
                      +{app.linkedAppIds.length - 2}
                    </Badge>
                  )}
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
            <div className="flex flex-wrap items-center justify-end gap-1">
              <Button
                variant="primary"
                size="sm"
                className="px-2 py-1 text-[11px]"
                title={copy.actions.packFull}
                onClick={() => onPackFull(app)}
              >
                <PackagePlus className="w-3.5 h-3.5" />
                <span className="hidden xl:inline">{copy.actions.packFull}</span>
              </Button>
              <Button
                variant="secondary"
                size="sm"
                className="px-2 py-1 text-[11px]"
                title={copy.actions.packMemory}
                onClick={() => onPackMemory(app)}
              >
                <Database className="w-3.5 h-3.5" />
                <span className="hidden xl:inline">{copy.actions.packMemory}</span>
              </Button>
              <Button
                variant="outline"
                size="sm"
                className="px-2 py-1 text-[11px]"
                title={copy.actions.moveDrive}
                disabled={!app.installLocation}
                onClick={() => onMoveDrive(app)}
              >
                <HardDrive className="w-3.5 h-3.5" />
                <span className="hidden 2xl:inline">{copy.actions.moveDrive}</span>
              </Button>
              <Button
                variant="ghost"
                size="sm"
                className="px-2 py-1 text-[11px]"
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
                <span className="hidden 2xl:inline">{copy.actions.inspectFootprint}</span>
              </Button>
              {app.isCustom && onRemoveCustomApp && (
                <Button
                  variant="ghost"
                  size="sm"
                  className="px-2 py-1 text-[11px] text-rose-500 hover:text-rose-600 hover:bg-rose-500/10"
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
    getScrollElement: () => scrollContainerRef.current,
    getItemKey: (index) => rows[index]?.id ?? index,
    estimateSize: () => 96,
    overscan: 8,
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

  return (
    <Card className="p-0 overflow-hidden">
      {/* Header Row */}
      <div className="border-b border-[var(--surface-border,#DDE7F3)] bg-[var(--background,#F3F7FC)]/70 dark:bg-slate-900/50 px-3 sm:px-4 py-2.5">
        {table.getHeaderGroups().map((headerGroup) => (
          <div
            key={headerGroup.id}
            className="grid grid-cols-[28px_minmax(0,1fr)_auto] lg:grid-cols-[28px_minmax(0,1.8fr)_95px_minmax(0,1fr)_auto] items-center gap-2 sm:gap-3 text-[11px] font-bold text-[var(--color-muted,#475E7A)]"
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

      {/* Virtualized Rows Container */}
      <div
        ref={scrollContainerRef}
        className="h-[calc(100vh-350px)] min-h-[320px] max-h-[640px] overflow-y-auto overflow-x-hidden"
      >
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
                  transform: `translateY(${virtualRow.start}px)`,
                }}
                className={`px-3 sm:px-4 py-3 border-b border-[var(--surface-border,#DDE7F3)] transition-colors ${
                  isSelected
                    ? 'bg-[#00A0FF]/[0.07]'
                    : 'hover:bg-slate-500/[0.04]'
                }`}
              >
                <div className="grid grid-cols-[28px_minmax(0,1fr)_auto] lg:grid-cols-[28px_minmax(0,1.8fr)_95px_minmax(0,1fr)_auto] items-center gap-2 sm:gap-3">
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
      </div>
    </Card>
  );
};
