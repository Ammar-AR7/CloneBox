import type { Config } from 'tailwindcss';

export default {
  content: ['./index.html', './src/**/*.{js,ts,jsx,tsx}'],
  darkMode: 'class',
  theme: {
    extend: {
      colors: {
        background: 'var(--background)',
        foreground: 'var(--foreground)',
        card: {
          DEFAULT: 'var(--surface-card, #ffffff)',
          foreground: 'var(--foreground, #0e284d)',
        },
        border: 'var(--surface-border, #dde7f3)',
        muted: {
          DEFAULT: 'var(--surface-card, #f3f7fc)',
          foreground: 'var(--muted-text, #475e7a)',
        },
        primary: {
          50: '#eff8ff',
          100: '#dbeefe',
          500: 'var(--primary-color, #00A0FF)',
          600: 'var(--primary-hover, #0086D9)',
          700: 'var(--primary-active, #006EB8)',
        },
      },
      screens: {
        xs: '480px',
      },
    },
  },
  plugins: [],
} satisfies Config;
