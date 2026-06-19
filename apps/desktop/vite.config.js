import { defineConfig } from "vite";
import { svelte } from "@sveltejs/vite-plugin-svelte";

export default defineConfig({
  plugins: [svelte()],
  clearScreen: false,
  server: {
    port: 5173,
    strictPort: true,
    // `src-tauri/runtime/settings.json` (und Zertifikate) liegt unter dem Vite-Root — sonst löst jedes Speichern einen Full-Reload aus und die UI wirkt wie „Neustart mit verlorenen Änderungen“.
    watch: {
      ignored: ["**/src-tauri/runtime/**", "**/src-tauri/target/**"],
    },
  },
  envPrefix: ["VITE_", "TAURI_"],
  build: {
    target: "es2021",
    outDir: "dist",
    emptyOutDir: true,
  },
});
