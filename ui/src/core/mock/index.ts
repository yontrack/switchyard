import type { CoreApi } from '../api';
import { MockCore, type MockCoreOptions } from './core';
import { seedDemo } from './seed';

export { MockCore, type MockCoreOptions } from './core';
export { seedDemo } from './seed';

/** The mock for `npm run dev`: demo boards, real-time scripted sessions. */
export function createMockCore(options: MockCoreOptions = {}): CoreApi {
  return new MockCore({ seed: seedDemo, ...options });
}
