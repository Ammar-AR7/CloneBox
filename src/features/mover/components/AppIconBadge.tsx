import React, { useState } from 'react';
import { AppWindow } from 'lucide-react';
import { normalizeIconSrc } from '@/features/explorer/utils';

export interface AppIconBadgeProps {
  iconBase64?: string;
  name: string;
  sizeClass?: string;
}

export const AppIconBadge: React.FC<AppIconBadgeProps> = ({
  iconBase64,
  name,
  sizeClass = 'w-8 h-8',
}) => {
  const [failed, setFailed] = useState(false);
  const src = normalizeIconSrc(iconBase64);

  if (!src || failed) {
    return (
      <div
        className={`${sizeClass} rounded-lg border border-[var(--surface-border,#DDE7F3)] bg-[#00A0FF]/10 text-[var(--color-primary,#00A0FF)] flex items-center justify-center shrink-0`}
      >
        <AppWindow className="w-4 h-4" />
      </div>
    );
  }

  return (
    <div
      className={`${sizeClass} rounded-lg border border-[var(--surface-border,#DDE7F3)] bg-[var(--surface-card,#FFFFFF)] flex items-center justify-center overflow-hidden p-0.5 shrink-0`}
    >
      <img
        src={src}
        alt={name}
        loading="lazy"
        decoding="async"
        className="w-full h-full object-contain"
        onError={() => setFailed(true)}
      />
    </div>
  );
};
