import '@testing-library/jest-dom/vitest';

// jsdom has no ResizeObserver; the terminal view and drawer observe their container.
class ResizeObserverStub {
  observe(): void {}
  unobserve(): void {}
  disconnect(): void {}
}
globalThis.ResizeObserver ??= ResizeObserverStub;
