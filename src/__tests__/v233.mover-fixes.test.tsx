import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { useJobStore } from '@/core/store/useJobStore';
import { useUIStore } from '@/core/store/useUIStore';
import { normalizeTargetSuggestion } from '@/features/mover/utils/format';
import { LocalMoverTab } from '@/features/mover/components/LocalMoverTab';

const mockMoveLocalApp = vi.fn();
const mockCheckLockingProcesses = vi.fn(async (_args: unknown) => []);

vi.mock('@/core/ipc/cloneboxApi', () => ({
  isTauriRuntime: () => false,
  cloneboxApi: {
    scanInstalledApps: vi.fn(async () => [
      {
        id: 'chrome-1',
        name: 'Google Chrome',
        publisher: 'Google LLC',
        version: '130.0',
        installLocation: 'C:\\Program Files\\Google\\Chrome\\Application',
        estimatedSizeBytes: 500_000_000,
        category: 'browser',
        isRunning: false,
      },
    ]),
    scanDevStacks: vi.fn(async () => []),
    inspectAppFootprint: vi.fn(async () => []),
    checkLockingProcesses: (args: unknown) => mockCheckLockingProcesses(args),
    terminateProcesses: vi.fn(async () => []),
    moveLocalApp: (args: unknown) => mockMoveLocalApp(args),
    cancelJob: vi.fn(async () => true),
    restartAsAdmin: vi.fn(async () => {}),
  },
}));

vi.mock('@tauri-apps/plugin-dialog', () => ({
  open: vi.fn(async () => null),
}));

(globalThis as unknown as { IS_REACT_ACT_ENVIRONMENT: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

describe('v2.3.3 local drive mover fixes', () => {
  let container: HTMLDivElement;
  let root: Root;
  let queryClient: QueryClient;

  beforeEach(() => {
    container = document.createElement('div');
    document.body.appendChild(container);
    root = createRoot(container);
    queryClient = new QueryClient({ defaultOptions: { queries: { retry: false } } });
    useUIStore.setState({ language: 'ar' });
    useJobStore.setState({
      activeJob: null,
      activeJobs: {},
      recentJobs: [],
      toasts: [],
      isAdmin: false,
      packSession: null,
      packSessions: {},
      restoreSession: null,
    });
    mockMoveLocalApp.mockClear();
    mockCheckLockingProcesses.mockClear();
  });

  afterEach(() => {
    act(() => {
      root.unmount();
    });
    container.remove();
    queryClient.clear();
  });

  it('generates collision-free target folder names using preferredLabel or parent_leaf fallback', () => {
    expect(
      normalizeTargetSuggestion(
        'C:\\Program Files\\Google\\Chrome\\Application',
        'D:\\',
        'Google Chrome'
      )
    ).toBe('D:\\CloneBoxMoved\\Google Chrome');

    expect(
      normalizeTargetSuggestion('C:\\Program Files\\Google\\Chrome\\Application', 'D:\\')
    ).toBe('D:\\CloneBoxMoved\\Chrome_Application');
  });

  it('enables bottom execute & lock-check buttons for queued apps, shows UAC banner, and blocks non-admin move upfront', async () => {
    const drives = [
      { letter: 'C:\\', label: 'OS', fileSystem: 'NTFS', totalBytes: 250e9, freeBytes: 80e9 },
      { letter: 'D:\\', label: 'Data', fileSystem: 'NTFS', totalBytes: 500e9, freeBytes: 120e9 },
    ];

    await act(async () => {
      root.render(
        <QueryClientProvider client={queryClient}>
          <LocalMoverTab drives={drives} />
        </QueryClientProvider>
      );
    });
    await act(async () => {
      await new Promise((r) => setTimeout(r, 20));
    });

    // Queue Google Chrome via its role="checkbox" toggle
    const checkbox = container.querySelector('[role="checkbox"]') as HTMLElement | null;
    expect(checkbox).not.toBeNull();
    await act(async () => {
      checkbox!.click();
    });

    // Suggested target must use "Google Chrome" instead of generic "Application"
    const targetInput = Array.from(container.querySelectorAll('input')).find((inp) =>
      inp.value.includes('CloneBoxMoved')
    );
    expect(targetInput?.value).toBe('D:\\CloneBoxMoved\\Google Chrome');

    // Bottom execute button must now be enabled with count (1)
    const bottomExecBtn = container.querySelector(
      '[data-testid="mover-bottom-execute-btn"]'
    ) as HTMLButtonElement | null;
    expect(bottomExecBtn).not.toBeNull();
    expect(bottomExecBtn!.disabled).toBe(false);
    expect(bottomExecBtn!.textContent).toContain('(1)');

    // UAC pre-check banner must appear because source is in C:\Program Files and isAdmin is false
    expect(container.textContent).toContain('يتطلب النقل صلاحيات المسؤول (UAC)');

    // Clicking Execute while !isAdmin must abort upfront without calling moveLocalApp
    await act(async () => {
      bottomExecBtn!.click();
    });
    expect(mockMoveLocalApp).not.toHaveBeenCalled();
    expect(useJobStore.getState().toasts.some((t) => t.title.includes('UAC'))).toBe(true);
  });
});
