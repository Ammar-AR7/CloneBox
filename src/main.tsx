import React from 'react';
import ReactDOM from 'react-dom/client';
import App from './App';
import './styles/globals.css';

interface RootErrorBoundaryState {
  hasError: boolean;
}

class RootErrorBoundary extends React.Component<
  { children: React.ReactNode },
  RootErrorBoundaryState
> {
  constructor(props: { children: React.ReactNode }) {
    super(props);
    this.state = { hasError: false };
  }

  static getDerivedStateFromError(): RootErrorBoundaryState {
    return { hasError: true };
  }

  componentDidCatch(error: Error, info: React.ErrorInfo): void {
    console.error('[RootErrorBoundary] Uncaught application error:', error, info);
  }

  render(): React.ReactNode {
    if (!this.state.hasError) {
      return this.props.children;
    }

    const isDark =
      typeof document !== 'undefined' && document.documentElement.classList.contains('dark');

    return (
      <div
        dir="rtl"
        className="min-h-screen flex items-center justify-center p-6"
        style={{
          backgroundColor: isDark ? '#07111F' : '#F3F7FC',
          color: isDark ? '#F0F7FF' : '#0E284D',
        }}
      >
        <div
          className="max-w-sm w-full rounded-2xl border p-6 text-center space-y-4 shadow-xl"
          style={{
            backgroundColor: isDark ? '#0E1C30' : '#FFFFFF',
            borderColor: isDark ? '#1C3252' : '#DDE7F3',
          }}
        >
          <h1 className="text-base font-bold">حدث خطأ غير متوقع أثناء التشغيل</h1>
          <p className="text-xs opacity-75 leading-relaxed">
            يمكنك إعادة تحميل الواجهة بأمان للعودة إلى الشاشة الرئيسية.
          </p>
          <button
            type="button"
            onClick={() => window.location.reload()}
            className="px-4 py-2 rounded-xl text-xs font-bold text-white transition-opacity hover:opacity-90"
            style={{ backgroundColor: '#00A0FF' }}
          >
            إعادة التحميل
          </button>
        </div>
      </div>
    );
  }
}

const rootElement = document.getElementById('root');
if (rootElement) {
  ReactDOM.createRoot(rootElement).render(
    <React.StrictMode>
      <RootErrorBoundary>
        <App />
      </RootErrorBoundary>
    </React.StrictMode>
  );
}
