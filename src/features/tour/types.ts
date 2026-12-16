export type TourMode = 'quick' | 'full';

export interface TourStep {
  id: string;
  route: '/' | '/pack' | '/restore' | '/vault' | '/mover' | '/settings';
  targetSelector: string;
  placement?: 'top' | 'bottom' | 'auto';
  highlightPadding?: number;
  titleAr: string;
  titleEn: string;
  descriptionAr: string;
  descriptionEn: string;
  tipAr?: string;
  tipEn?: string;
  chapterTitleAr: string;
  chapterTitleEn: string;
}

export interface TourDefinition {
  id: string;
  mode: TourMode;
  steps: TourStep[];
}
