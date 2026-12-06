/**
 * Exposes the `CubitApi` contract to the sandboxed page. Nothing else from
 * Electron or Node reaches the renderer.
 */
import { contextBridge, ipcRenderer, type IpcRendererEvent } from 'electron';

import type { CubitApi, VerifyProgress } from '../src/shared/api';

const versionArg = process.argv.find((a) => a.startsWith('--cubit-version='));

const api: CubitApi = {
  version: versionArg ? versionArg.slice('--cubit-version='.length) : '0.0.0',
  platform: process.platform,
  library: {
    load: () => ipcRenderer.invoke('library:load'),
    addSource: () => ipcRenderer.invoke('library:add-source'),
    removeSource: (path) => ipcRenderer.invoke('library:remove-source', path),
  },
  copyText: (text) => ipcRenderer.invoke('clipboard:write-text', text),
  world: {
    icon: (folder) => ipcRenderer.invoke('world:icon', folder),
    showInFolder: (folder) => ipcRenderer.invoke('world:show-in-folder', folder),
    verify: (folder) => ipcRenderer.invoke('world:verify', folder),
    cancelVerify: () => ipcRenderer.invoke('world:cancel-verify'),
    onVerifyProgress: (listener) => {
      const wrapped = (_event: IpcRendererEvent, progress: VerifyProgress) => listener(progress);
      ipcRenderer.on('world:verify-progress', wrapped);
      return () => ipcRenderer.off('world:verify-progress', wrapped);
    },
  },
};

contextBridge.exposeInMainWorld('cubit', api);
