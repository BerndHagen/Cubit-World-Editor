import type { CubitApi } from './shared/api';

declare global {
  interface Window {
    cubit: CubitApi;
  }
}

/** The bridge to the main process, provided by the preload script. */
export const api: CubitApi = window.cubit;
