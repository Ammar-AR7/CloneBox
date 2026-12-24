import React from 'react';
import { renderToStaticMarkup } from 'react-dom/server';
import { Terminal } from 'lucide-react';

export interface DevStackIconProps {
  iconKey: string;
  className?: string;
}

export function normalizeDevStackIconKey(raw: string): string {
  const key = raw.trim().toLowerCase();
  if (key.includes('flutter')) return 'flutter';
  if (key.includes('android_studio') || key.includes('androidstudio')) return 'android_studio';
  if (key.includes('android_sdk') || key.includes('android')) return 'android_sdk';
  if (key.includes('node') || key.includes('npm') || key.includes('nodered')) return 'node_nodered';
  if (key.includes('python') || key.includes('pip') || key.includes('venv')) return 'python';
  if (key.includes('rust') || key.includes('cargo')) return 'rust_cargo';
  if (key.includes('vscode') || key.includes('vs_code') || key.includes('visual studio code')) return 'vscode';
  if (key.includes('visual_studio') || key.includes('visualstudio')) return 'visual_studio';
  if (key.includes('dotfile') || key.includes('terminal')) return 'dev_dotfiles';
  if (key.includes('dotnet') || key.includes('nuget') || key === '.net') return 'dotnet';
  if (key.includes('java') || key.includes('jdk') || key.includes('maven')) return 'java_jdk';
  if (key.includes('golang') || key === 'go') return 'golang';
  if (key.includes('php') || key.includes('composer') || key.includes('laragon') || key.includes('xampp')) return 'php_web';
  if (key.includes('docker')) return 'docker';
  if (key.includes('cpp') || key.includes('c++') || key.includes('cmake') || key.includes('mingw') || key.includes('msys')) return 'cpp_toolchain';
  if (key.includes('jetbrains') || key.includes('intellij') || key.includes('pycharm')) return 'jetbrains';
  if (key.includes('git')) return 'git_cli';
  if (key.includes('cursor')) return 'cursor_ide';
  if (key.includes('ruby') || key.includes('gem')) return 'ruby';
  if (key.includes('database') || key.includes('postgres') || key.includes('mysql') || key.includes('mongo')) return 'databases';
  if (key.includes('gamedev') || key.includes('unity') || key.includes('godot') || key.includes('unreal')) return 'gamedev';
  return 'custom';
}

export const SUPPORTED_DEVSTACK_ICON_KEYS = [
  'flutter',
  'android_studio',
  'android_sdk',
  'node_nodered',
  'python',
  'rust_cargo',
  'vscode',
  'dev_dotfiles',
  'dotnet',
  'java_jdk',
  'golang',
  'php_web',
  'docker',
  'cpp_toolchain',
  'visual_studio',
  'jetbrains',
  'git_cli',
  'cursor_ide',
  'ruby',
  'databases',
  'gamedev',
] as const;

export function hasDevStackBrandIcon(iconKey: string): boolean {
  return normalizeDevStackIconKey(iconKey) !== 'custom';
}

export const DevStackIcon: React.FC<DevStackIconProps> = ({ iconKey, className = 'w-6 h-6' }) => {
  const key = normalizeDevStackIconKey(iconKey);

  switch (key) {
    case 'flutter':
      return (
        <svg viewBox="0 0 24 24" className={className} data-devstack-icon="flutter" aria-hidden="true">
          <path d="M14.3 2L4 12.3l3.1 3.1L20.5 2h-6.2z" fill="#54C5F8" />
          <path d="M14.3 11.4L8.8 16.9l3.1 3.1 2.4-2.4 6.2-6.2h-6.2z" fill="#54C5F8" />
          <path d="M11.9 20l2.4 2h6.2l-5.5-5.1L11.9 20z" fill="#01579B" />
          <path d="M8.8 16.9l3.1-3.1 3.1 3.1-3.1 3.1-3.1-3.1z" fill="#29B6F6" />
        </svg>
      );

    case 'android_studio':
      return (
        <svg viewBox="0 0 24 24" className={className} data-devstack-icon="android_studio" aria-hidden="true">
          <rect x="2" y="2" width="20" height="20" rx="5" fill="#1F2937" />
          <path d="M12 4.5a2 2 0 1 1 0 4 2 2 0 0 1 0-4z" fill="#3DDC84" />
          <path d="M10.4 8.4L6.2 19.2h2.3l3.5-9.2 3.5 9.2h2.3L13.6 8.4h-3.2z" fill="#3DDC84" />
          <rect x="8.2" y="13.8" width="7.6" height="1.7" rx="0.85" fill="#60A5FA" />
        </svg>
      );

    case 'android_sdk':
      return (
        <svg viewBox="0 0 24 24" className={className} data-devstack-icon="android_sdk" aria-hidden="true">
          <path d="M7.6 5.2L6 2.6M16.4 5.2L18 2.6" stroke="#3DDC84" strokeWidth="1.8" strokeLinecap="round" />
          <path d="M4.5 13.5a7.5 7.5 0 0 1 15 0v5a2 2 0 0 1-2 2h-11a2 2 0 0 1-2-2v-5z" fill="#3DDC84" />
          <circle cx="9.2" cy="11.2" r="1.15" fill="#FFFFFF" />
          <circle cx="14.8" cy="11.2" r="1.15" fill="#FFFFFF" />
          <rect x="6.5" y="14.8" width="11" height="1.4" rx="0.7" fill="#0F766E" opacity="0.35" />
        </svg>
      );

    case 'node_nodered':
      return (
        <svg viewBox="0 0 24 24" className={className} data-devstack-icon="node_nodered" aria-hidden="true">
          <path d="M12 2L20.6 7v10L12 22l-8.6-5V7L12 2z" fill="#339933" />
          <path d="M12 4.6L18.4 8.3v7.4L12 19.4l-6.4-3.7V8.3L12 4.6z" fill="#2B7A2B" opacity="0.35" />
          <text x="12" y="15" textAnchor="middle" fill="#FFFFFF" fontSize="8.2" fontWeight="800" fontFamily="system-ui, sans-serif">
            JS
          </text>
        </svg>
      );

    case 'python':
      return (
        <svg viewBox="0 0 24 24" className={className} data-devstack-icon="python" aria-hidden="true">
          <path
            d="M11.9 2.5C7.6 2.5 8 4.4 8 4.4v2.2h4v.7H6.2S3 6.9 3 11.4s2.8 4.3 2.8 4.3h1.7v-2.1s-.1-2.8 2.7-2.8h4.2s2.4 0 2.4-2.3V4.8s.4-2.3-4.9-2.3z"
            fill="#3776AB"
          />
          <circle cx="9.6" cy="5.1" r="0.9" fill="#FFFFFF" />
          <path
            d="M12.1 21.5c4.3 0 3.9-1.9 3.9-1.9v-2.2h-4v-.7h5.8s3.2.4 3.2-4.1-2.8-4.3-2.8-4.3h-1.7v2.1s.1 2.8-2.7 2.8H9.6s-2.4 0-2.4 2.3v3.7s-.4 2.3 4.9 2.3z"
            fill="#FFD43B"
          />
          <circle cx="14.4" cy="18.9" r="0.9" fill="#FFFFFF" />
        </svg>
      );

    case 'rust_cargo':
      return (
        <svg viewBox="0 0 24 24" className={className} data-devstack-icon="rust_cargo" aria-hidden="true">
          <circle cx="12" cy="12" r="8.2" fill="#2B2B2B" />
          <circle cx="12" cy="12" r="9.2" fill="none" stroke="#DEA584" strokeWidth="1.8" strokeDasharray="2.2 1.8" />
          <text x="12" y="15.4" textAnchor="middle" fill="#FFFFFF" fontSize="10.2" fontWeight="900" fontFamily="Georgia, serif">
            R
          </text>
        </svg>
      );

    case 'vscode':
      return (
        <svg viewBox="0 0 24 24" className={className} data-devstack-icon="vscode" aria-hidden="true">
          <path d="M17.2 2.4L21 4.2v15.6l-3.8 1.8L8.4 13.7 4.4 16.8 2.8 15.6v-7.2L4.4 7.2l4 3.1 8.8-7.9z" fill="#007ACC" />
          <path d="M17.2 2.4L8.4 10.3l-4-3.1-1.6 1.2L7 12l-4.2 3.6 1.6 1.2 4-3.1 8.8 7.9V2.4z" fill="#1F9CF0" opacity="0.9" />
          <path d="M17.2 7.2L11.7 12l5.5 4.8V7.2z" fill="#0B5CAD" />
        </svg>
      );

    case 'dev_dotfiles':
      return (
        <svg viewBox="0 0 24 24" className={className} data-devstack-icon="dev_dotfiles" aria-hidden="true">
          <rect x="2" y="3" width="20" height="18" rx="4" fill="#1E293B" />
          <path d="M6.5 9l4 3-4 3" fill="none" stroke="#38BDF8" strokeWidth="2.1" strokeLinecap="round" strokeLinejoin="round" />
          <path d="M12.5 15h5" stroke="#34D399" strokeWidth="2.1" strokeLinecap="round" />
        </svg>
      );

    case 'dotnet':
      return (
        <svg viewBox="0 0 24 24" className={className} data-devstack-icon="dotnet" aria-hidden="true">
          <rect x="2" y="2" width="20" height="20" rx="5" fill="#512BD4" />
          <text x="12" y="15" textAnchor="middle" fill="#FFFFFF" fontSize="8" fontWeight="800" fontFamily="system-ui, sans-serif">
            .NET
          </text>
        </svg>
      );

    case 'java_jdk':
      return (
        <svg viewBox="0 0 24 24" className={className} data-devstack-icon="java_jdk" aria-hidden="true">
          <path d="M10.5 3.5c1.5 1.8-.9 2.6.3 4.4M14 2.8c1.7 2-1.1 3 .4 5.1" fill="none" stroke="#EA580C" strokeWidth="1.7" strokeLinecap="round" />
          <path d="M5.5 10.5h10v4.8a5 5 0 0 1-10 0v-4.8z" fill="#2563EB" />
          <path d="M15.5 11.4h1.6a2.3 2.3 0 1 1 0 4.6h-1.6" fill="none" stroke="#2563EB" strokeWidth="1.7" />
          <path d="M4.5 20.2c3.2 1.2 9.8 1.2 13 0" fill="none" stroke="#EA580C" strokeWidth="1.9" strokeLinecap="round" />
        </svg>
      );

    case 'golang':
      return (
        <svg viewBox="0 0 24 24" className={className} data-devstack-icon="golang" aria-hidden="true">
          <rect x="1.5" y="5.5" width="21" height="13" rx="6.5" fill="#00ADD8" />
          <text x="12" y="15.2" textAnchor="middle" fill="#FFFFFF" fontSize="9.2" fontWeight="900" fontStyle="italic" fontFamily="system-ui, sans-serif">
            GO
          </text>
        </svg>
      );

    case 'php_web':
      return (
        <svg viewBox="0 0 24 24" className={className} data-devstack-icon="php_web" aria-hidden="true">
          <ellipse cx="12" cy="12" rx="10.5" ry="6.8" fill="#777BB4" />
          <text x="12" y="14.9" textAnchor="middle" fill="#FFFFFF" fontSize="7.8" fontWeight="900" fontStyle="italic" fontFamily="system-ui, sans-serif">
            php
          </text>
        </svg>
      );

    case 'docker':
      return (
        <svg viewBox="0 0 24 24" className={className} data-devstack-icon="docker" aria-hidden="true">
          <rect x="5" y="8" width="2.6" height="2.4" rx="0.4" fill="#2496ED" />
          <rect x="8.2" y="8" width="2.6" height="2.4" rx="0.4" fill="#2496ED" />
          <rect x="11.4" y="8" width="2.6" height="2.4" rx="0.4" fill="#2496ED" />
          <rect x="8.2" y="5" width="2.6" height="2.4" rx="0.4" fill="#2496ED" />
          <rect x="11.4" y="5" width="2.6" height="2.4" rx="0.4" fill="#2496ED" />
          <path
            d="M2.5 12h15.2c.6-1.4 2.1-2.2 3.3-1.8-.3 1.4-1.2 2.4-2.1 2.9-.7 3.8-3.8 6.4-8.4 6.4-4.7 0-8-2.6-8-7.5z"
            fill="#2496ED"
          />
          <circle cx="15.3" cy="14.3" r="0.7" fill="#FFFFFF" />
        </svg>
      );

    case 'cpp_toolchain':
      return (
        <svg viewBox="0 0 24 24" className={className} data-devstack-icon="cpp_toolchain" aria-hidden="true">
          <path d="M12 2L20.6 7v10L12 22l-8.6-5V7L12 2z" fill="#00599C" />
          <text x="12" y="15.2" textAnchor="middle" fill="#FFFFFF" fontSize="8.2" fontWeight="900" fontFamily="system-ui, sans-serif">
            C++
          </text>
        </svg>
      );

    case 'visual_studio':
      return (
        <svg viewBox="0 0 24 24" className={className} data-devstack-icon="visual_studio" aria-hidden="true">
          <path d="M16.5 2.5L21 4.6v14.8l-4.5 2.1L7.8 13.7 4 16.6 2.5 15.5v-7L4 7.4l3.8 2.9 8.7-7.8z" fill="#68217A" />
          <path d="M16.5 2.5L7.8 10.3 4 7.4 2.5 8.5 6.3 12l-3.8 3.5 1.5 1.1 3.8-2.9 8.7 7.8V2.5z" fill="#9B4F96" />
          <path d="M16.5 7.4L11.2 12l5.3 4.6V7.4z" fill="#4B155A" />
        </svg>
      );

    case 'jetbrains':
      return (
        <svg viewBox="0 0 24 24" className={className} data-devstack-icon="jetbrains" aria-hidden="true">
          <defs>
            <linearGradient id="cbx-jb-grad" x1="0" y1="0" x2="1" y2="1">
              <stop offset="0%" stopColor="#FE315D" />
              <stop offset="50%" stopColor="#FF9E00" />
              <stop offset="100%" stopColor="#6B57FF" />
            </linearGradient>
          </defs>
          <rect x="2" y="2" width="20" height="20" rx="4" fill="url(#cbx-jb-grad)" />
          <rect x="5" y="5" width="14" height="14" rx="2" fill="#0F172A" />
          <text x="12" y="13.2" textAnchor="middle" fill="#FFFFFF" fontSize="6.6" fontWeight="800" fontFamily="system-ui, sans-serif">
            JB
          </text>
          <rect x="6.8" y="15.2" width="6.2" height="1.5" rx="0.75" fill="#FFFFFF" />
        </svg>
      );

    case 'git_cli':
      return (
        <svg viewBox="0 0 24 24" className={className} data-devstack-icon="git_cli" aria-hidden="true">
          <rect x="4.5" y="4.5" width="15" height="15" rx="2.6" transform="rotate(45 12 12)" fill="#F05032" />
          <path d="M9.6 6.8l4.8 4.8v4.2M12 9.2v4.8" stroke="#FFFFFF" strokeWidth="1.6" strokeLinecap="round" />
          <circle cx="12" cy="9.2" r="1.45" fill="#FFFFFF" />
          <circle cx="14.4" cy="11.6" r="1.45" fill="#FFFFFF" />
          <circle cx="12" cy="15.4" r="1.45" fill="#FFFFFF" />
        </svg>
      );

    case 'cursor_ide':
      return (
        <svg viewBox="0 0 24 24" className={className} data-devstack-icon="cursor_ide" aria-hidden="true">
          <path d="M12 2L20.5 6.8v10.4L12 22l-8.5-4.8V6.8L12 2z" fill="#18181B" />
          <path d="M12 2L20.5 6.8 12 11.6 3.5 6.8 12 2z" fill="#52525B" />
          <path d="M12 11.6l8.5-4.8v10.4L12 22V11.6z" fill="#27272A" />
          <path d="M12 7l4.2 2.4-4.2 6.8-4.2-6.8L12 7z" fill="#FFFFFF" opacity="0.92" />
        </svg>
      );

    case 'ruby':
      return (
        <svg viewBox="0 0 24 24" className={className} data-devstack-icon="ruby" aria-hidden="true">
          <path d="M6.5 4h11l4 5.2L12 21 2.5 9.2 6.5 4z" fill="#CC342D" />
          <path d="M6.5 4l3 5.2h5L17.5 4h-11z" fill="#E55B54" />
          <path d="M9.5 9.2L12 21l2.5-11.8h-5z" fill="#9E1F1A" opacity="0.45" />
          <path d="M2.5 9.2h19" stroke="#FFFFFF" strokeWidth="1" opacity="0.45" />
        </svg>
      );

    case 'databases':
      return (
        <svg viewBox="0 0 24 24" className={className} data-devstack-icon="databases" aria-hidden="true">
          <ellipse cx="12" cy="6" rx="7.5" ry="2.8" fill="#38BDF8" />
          <path d="M4.5 6v5.2c0 1.55 3.36 2.8 7.5 2.8s7.5-1.25 7.5-2.8V6c0 1.55-3.36 2.8-7.5 2.8S4.5 7.55 4.5 6z" fill="#0284C7" />
          <path d="M4.5 11.2v5.4c0 1.55 3.36 2.8 7.5 2.8s7.5-1.25 7.5-2.8v-5.4c0 1.55-3.36 2.8-7.5 2.8s-7.5-1.25-7.5-2.8z" fill="#336791" />
        </svg>
      );

    case 'gamedev':
      return (
        <svg viewBox="0 0 24 24" className={className} data-devstack-icon="gamedev" aria-hidden="true">
          <path d="M12 2.5L20 7.2v9.6L12 21.5 4 16.8V7.2L12 2.5z" fill="#478CBF" />
          <path d="M12 2.5L20 7.2 12 11.8 4 7.2 12 2.5z" fill="#7DD3FC" opacity="0.7" />
          <path d="M12 11.8v9.7L4 16.8V7.2l8 4.6z" fill="#1E293B" opacity="0.45" />
          <circle cx="12" cy="11.8" r="2.2" fill="#FFFFFF" />
        </svg>
      );

    default:
      return <Terminal className={className} data-devstack-icon="custom" />;
  }
};

/**
 * Renders a bundled Dev Stack brand SVG into a crisp PNG data URI (e.g., 128×128)
 * so Rust can embed it as the PE executable icon and window icon on generated SFX
 * setups and Installer Folder packages. Returns `undefined` in headless/test envs.
 */
export async function renderDevStackIconToPngDataUri(
  iconKey: string,
  size = 128
): Promise<string | undefined> {
  if (typeof document === 'undefined' || typeof Image === 'undefined') {
    return undefined;
  }
  try {
    let svgMarkup = renderToStaticMarkup(
      <DevStackIcon iconKey={iconKey} className="w-full h-full" />
    );
    if (!svgMarkup.includes('xmlns=')) {
      svgMarkup = svgMarkup.replace('<svg ', '<svg xmlns="http://www.w3.org/2000/svg" ');
    }
    const svgBlob = new Blob([svgMarkup], { type: 'image/svg+xml;charset=utf-8' });
    const url = URL.createObjectURL(svgBlob);
    try {
      const img = await new Promise<HTMLImageElement>((resolve, reject) => {
        const el = new Image();
        el.onload = () => resolve(el);
        el.onerror = () => reject(new Error('SVG rasterize failed'));
        el.src = url;
      });
      const canvas = document.createElement('canvas');
      canvas.width = size;
      canvas.height = size;
      const ctx = canvas.getContext('2d');
      if (!ctx) return undefined;

      // Soft rounded white badge background so dark/transparent brand SVGs stay crisp on Windows desktops
      const r = Math.round(size * 0.2);
      ctx.fillStyle = '#FFFFFF';
      ctx.beginPath();
      ctx.moveTo(r, 0);
      ctx.lineTo(size - r, 0);
      ctx.quadraticCurveTo(size, 0, size, r);
      ctx.lineTo(size, size - r);
      ctx.quadraticCurveTo(size, size, size - r, size);
      ctx.lineTo(r, size);
      ctx.quadraticCurveTo(0, size, 0, size - r);
      ctx.lineTo(0, r);
      ctx.quadraticCurveTo(0, 0, r, 0);
      ctx.closePath();
      ctx.fill();

      const pad = Math.round(size * 0.14);
      ctx.drawImage(img, pad, pad, size - pad * 2, size - pad * 2);
      return canvas.toDataURL('image/png');
    } finally {
      URL.revokeObjectURL(url);
    }
  } catch {
    return undefined;
  }
}
