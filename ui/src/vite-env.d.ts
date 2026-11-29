/// <reference types="vite/client" />

interface ImportMetaEnv {
  /** 'mock' | 'tauri'. Unset: mock in dev and tests, tauri in production builds. */
  readonly VITE_SWITCHYARD_CORE?: string;
}

interface ImportMeta {
  readonly env: ImportMetaEnv;
}
