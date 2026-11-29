import '@testing-library/jest-dom/vitest';
import { configure } from '@testing-library/react';

// Role queries on the whole app are slow when the suite runs files in parallel; a longer wait
// keeps asynchronous UI tests from flaking without hiding a real hang.
configure({ asyncUtilTimeout: 4000 });

// jsdom has no ResizeObserver; the terminal view and drawer observe their container.
class ResizeObserverStub {
  observe(): void {}
  unobserve(): void {}
  disconnect(): void {}
}
globalThis.ResizeObserver ??= ResizeObserverStub;
