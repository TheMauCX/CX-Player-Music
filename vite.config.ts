/// <reference types="vitest" />
import { defineConfig } from 'vite';
import { svelte } from '@sveltejs/vite-plugin-svelte';

// https://vitejs.dev/config/
export default defineConfig({
  plugins: [
    svelte(),
    {
      name: 'vite-plugin-svelte:config',
      api: { options: {} },
    },
  ],
  clearScreen: false,
  server: {
    port: 1420,
    strictPort: true,
    watch: {
      ignored: ['**/src-tauri/**'],
    },
  },
  test: {
    environment: 'node',
    // Los worktrees de subagentes (`.claude/worktrees`) contienen copias de los tests.
    exclude: ['**/node_modules/**', '**/dist/**', '.claude/**', 'src-tauri/**'],
  },
});
