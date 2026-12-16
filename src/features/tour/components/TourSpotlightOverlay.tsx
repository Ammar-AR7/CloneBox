import React from 'react';
import type { HighlightRect } from '../lib/targetFinder';
import type { CustomColorPalette } from '@/core/store/useUIStore';

interface TourSpotlightOverlayProps {
  highlightRect: HighlightRect | null;
  customColors?: CustomColorPalette;
  isDark: boolean;
  onBackdropClick?: () => void;
}

export const TourSpotlightOverlay: React.FC<TourSpotlightOverlayProps> = ({
  highlightRect,
  customColors,
  isDark,
  onBackdropClick,
}) => {
  const accentColor = customColors?.primaryAccent || '#00A0FF';
  const backdropColor = isDark
    ? 'rgba(7, 17, 31, 0.78)'
    : 'rgba(14, 40, 77, 0.58)';

  const handleOverlayClick = (e: React.MouseEvent<HTMLDivElement>) => {
    if (highlightRect) {
      const { clientX, clientY } = e;
      const isInside =
        clientX >= highlightRect.left &&
        clientX <= highlightRect.right &&
        clientY >= highlightRect.top &&
        clientY <= highlightRect.bottom;
      if (isInside) {
        e.stopPropagation();
        return;
      }
    }
    onBackdropClick?.();
  };

  return (
    <div
      aria-hidden="true"
      className="fixed inset-0 z-[9990] pointer-events-auto select-none transition-all duration-300"
      onClick={handleOverlayClick}
    >
      <svg className="w-full h-full fixed inset-0" style={{ width: '100vw', height: '100vh' }}>
        <defs>
          <mask id="clonebox-tour-spotlight-mask">
            <rect x="0" y="0" width="100%" height="100%" fill="white" />
            {highlightRect && (
              <rect
                x={highlightRect.left}
                y={highlightRect.top}
                width={highlightRect.width}
                height={highlightRect.height}
                rx="14"
                ry="14"
                fill="black"
                className="transition-all duration-300 ease-out"
              />
            )}
          </mask>
        </defs>

        <rect
          x="0"
          y="0"
          width="100%"
          height="100%"
          fill={backdropColor}
          mask="url(#clonebox-tour-spotlight-mask)"
        />

        {highlightRect && (
          <rect
            x={highlightRect.left}
            y={highlightRect.top}
            width={highlightRect.width}
            height={highlightRect.height}
            rx="14"
            ry="14"
            fill="none"
            stroke={accentColor}
            strokeWidth="2.5"
            strokeDasharray="6 4"
            className="transition-all duration-300 ease-out animate-pulse"
            style={{
              filter: `drop-shadow(0 0 10px ${accentColor}70)`,
            }}
          />
        )}
      </svg>
    </div>
  );
};
