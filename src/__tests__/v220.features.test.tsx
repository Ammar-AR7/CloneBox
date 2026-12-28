import React, { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { useUIStore } from '@/core/store/useUIStore';

vi.mock('@tauri-apps/plugin-dialog', () => ({
  open: vi.fn(),
  save: vi.fn(),
}));
vi.mock('@tauri-apps/plugin-fs', () => ({
  writeTextFile: vi.fn(),
}));

const apiMocks = vi.hoisted(() => ({
  detectVsInstallerStatus: vi.fn(),
  applyVsconfigWorkload: vi.fn(),
  listWslDistros: vi.fn(),
  exportWslDistro: vi.fn(),
  importWslDistro: vi.fn(),
  startLanShare: vi.fn(),
  stopLanShare: vi.fn(),
  getLanShareStatus: vi.fn(),
  fetchLanShareInfo: vi.fn(),
  downloadFromLanShare: vi.fn(),
  cancelLanTransfer: vi.fn(),
  onLanTransferProgress: vi.fn().mockResolvedValue(() => {}),
  onStoreInstallLog: vi.fn().mockResolvedValue(() => {}),
  runStoreInstallCommand: vi.fn(),
}));

vi.mock('@/core/ipc/cloneboxApi', () => ({
  cloneboxApi: apiMocks,
  isTauriRuntime: () => true,
}));

import { Step3Preflight } from '@/features/restore/components/Step3Preflight';
import { VsConfigApplyCard } from '@/features/restore/components/VsConfigApplyCard';
import { WslDistrosCard } from '@/features/pack/components/WslDistrosCard';
import { LanTransferModal } from '@/features/vault/components/LanTransferModal';
import type { PreflightReport, VaultPackageSummary } from '@/types/clonebox';

function mount(element: React.ReactElement): { container: HTMLElement; root: Root } {
  const container = document.createElement('div');
  document.body.appendChild(container);
  const root = createRoot(container);
  act(() => {
    root.render(element);
  });
  return { container, root };
}

async function flush(): Promise<void> {
  await act(async () => {
    await new Promise((r) => setTimeout(r, 20));
  });
}

function findButtonByText(root: ParentNode, text: string): HTMLButtonElement {
  const btns = Array.from(root.querySelectorAll('button'));
  const found = btns.find((b) => b.textContent?.includes(text));
  if (!found) throw new Error(`Button containing "${text}" not found`);
  return found;
}

describe('v2.2.0 Future Roadmap Features', () => {
  const mounted: Array<{ container: HTMLElement; root: Root }> = [];

  beforeEach(() => {
    vi.clearAllMocks();
    apiMocks.onLanTransferProgress.mockResolvedValue(() => {});
    apiMocks.onStoreInstallLog.mockResolvedValue(() => {});
    useUIStore.setState({ language: 'ar', theme: 'light' });
    apiMocks.getLanShareStatus.mockResolvedValue({
      active: false,
      sizeBytes: 0,
      localIps: ['192.168.1.5'],
      failedAttempts: 0,
      lockedOut: false,
    });
    apiMocks.detectVsInstallerStatus.mockResolvedValue({
      installed: true,
      installerPath:
        'C:\\Program Files (x86)\\Microsoft Visual Studio\\Installer\\vs_installer.exe',
      instances: [
        {
          installationPath: 'C:\\Program Files\\Microsoft Visual Studio\\2022\\Community',
          displayName: 'VS 2022 Community',
          installationVersion: '17.10.0',
        },
      ],
    });
    apiMocks.listWslDistros.mockResolvedValue({
      available: true,
      distros: [
        {
          name: 'Ubuntu-22.04',
          state: 'Stopped',
          version: 2,
          isDefault: true,
          isDockerInternal: false,
        },
      ],
    });
  });

  afterEach(() => {
    while (mounted.length > 0) {
      const item = mounted.pop()!;
      act(() => item.root.unmount());
      item.container.remove();
    }
  });

  it('Step3Preflight shows smart version badges and fires upgrade/skip callbacks per app', () => {
    const onUpgradeRuntimeOnly = vi.fn();
    const onSkipAppRuntime = vi.fn();
    const report: PreflightReport = {
      osArch: 'x86_64',
      targetArch: 'x86_64',
      archCompatible: true,
      isAdmin: true,
      requiresAdmin: false,
      driveChecks: [],
      runtimes: [],
      lockingProcesses: [],
      conflicts: [],
      warnings: [],
      canProceed: true,
      existingApps: [
        {
          appId: 'portable-tool',
          appName: 'Portable Tool',
          alreadyInstalled: true,
          installedVersion: '1.0.0',
          packageVersion: '2.0.0',
          versionComparison: 'newer',
          upgradeSafety: 'safe_portable',
          isRunning: false,
        },
        {
          appId: 'older-app',
          appName: 'Older App',
          alreadyInstalled: true,
          installedVersion: '5.0.0',
          packageVersion: '4.2.0',
          versionComparison: 'older',
          upgradeSafety: 'safe_portable',
          isRunning: false,
        },
        {
          appId: 'sys-app',
          appName: 'Adobe App',
          alreadyInstalled: true,
          installedVersion: '24.0',
          packageVersion: '25.0',
          versionComparison: 'newer',
          upgradeSafety: 'system_managed_warning',
          isRunning: false,
        },
      ],
    };

    const view = mount(
      <Step3Preflight
        language="ar"
        report={report}
        loading={false}
        error={null}
        elevating={false}
        terminating={false}
        conflictPolicy="overwrite_with_backup"
        onConflictPolicyChange={vi.fn()}
        onRerunPreflight={vi.fn()}
        onElevateAdmin={vi.fn()}
        onKillLockingProcesses={vi.fn()}
        onUpgradeRuntimeOnly={onUpgradeRuntimeOnly}
        onSkipAppRuntime={onSkipAppRuntime}
      />
    );
    mounted.push(view);

    expect(view.container.textContent).toContain('الحزمة أحدث (v2.0.0)');
    expect(view.container.textContent).toContain('نسختك أحدث');
    expect(view.container.textContent).toContain('مرتبط بنظام MSI/المتجر');

    act(() => {
      findButtonByText(view.container, 'تحديث البرنامج فقط وحفظ بياناتي').click();
    });
    expect(onUpgradeRuntimeOnly).toHaveBeenCalledWith('portable-tool');

    act(() => {
      findButtonByText(view.container, 'تخطّي البرنامج (الذاكرة فقط)').click();
    });
    expect(onSkipAppRuntime).toHaveBeenCalledWith('older-app');
  });

  it('VsConfigApplyCard detects VS installer and launches apply command', async () => {
    apiMocks.applyVsconfigWorkload.mockResolvedValue({
      launched: true,
      installerPath: 'vs_installer.exe',
      vsconfigPath: 'temp.vsconfig',
      commandPreview: 'vs_installer.exe modify',
    });

    const json = JSON.stringify({
      version: '1.0',
      components: [
        'Microsoft.VisualStudio.Workload.NativeDesktop',
        'Microsoft.VisualStudio.Component.VC.Tools.x86.x64',
      ],
    });
    const view = mount(<VsConfigApplyCard vsconfigJson={json} language="ar" />);
    mounted.push(view);
    await flush();

    expect(view.container.textContent).toContain('2 مكون');
    expect(view.container.textContent).toContain('VS Installer متوفر');

    act(() => {
      findButtonByText(view.container, 'تطبيق المكونات عبر VS Installer').click();
    });
    await flush();
    expect(apiMocks.applyVsconfigWorkload).toHaveBeenCalledTimes(1);
  });

  it('WslDistrosCard lists distros in export mode', async () => {
    const view = mount(<WslDistrosCard language="ar" mode="export" />);
    mounted.push(view);
    await flush();

    expect(view.container.textContent).toContain('Ubuntu-22.04');
    expect(view.container.textContent).toContain('WSL 2');
  });

  it('LanTransferModal starts PIN share and displays address & PIN', async () => {
    apiMocks.startLanShare.mockResolvedValue({
      active: true,
      fileName: 'Flutter.clonebox',
      packageName: 'Flutter',
      sizeBytes: 1024,
      sha256: 'abc123',
      port: 54321,
      pin: '654321',
      localIps: ['192.168.1.25'],
      failedAttempts: 0,
      lockedOut: false,
    });
    const samplePkg: VaultPackageSummary = {
      path: 'D:\\CloneBox\\Flutter.clonebox',
      fileName: 'Flutter.clonebox',
      packageName: 'Flutter',
      fileSizeBytes: 1024,
      createdAt: '2026-12-28T00:00:00Z',
      encrypted: false,
      appCount: 1,
      appNames: ['Flutter'],
      totalLayerCount: 1,
      hasSfxSibling: false,
    };

    const view = mount(
      <LanTransferModal
        open
        onClose={vi.fn()}
        language="ar"
        packages={[samplePkg]}
        initialSharePackage={samplePkg}
      />
    );
    mounted.push(view);
    await flush();

    act(() => {
      findButtonByText(document.body, 'بدء المشاركة المحلية').click();
    });
    await flush();
    expect(document.body.textContent).toContain('654321');
    expect(document.body.textContent).toContain('192.168.1.25:54321');
  });
});
