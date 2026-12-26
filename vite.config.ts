import { defineConfig } from "vite";

export default defineConfig({
  // Tauri muestra sus propios mensajes en la misma terminal.
  clearScreen: false,
  server: {
    port: 1420,
    strictPort: true,
    watch: { ignored: ["**/src-tauri/**", "**/target/**", "**/fase0/**", "**/recursos/**"] },
  },
  build: { target: ["es2023", "safari17", "chrome120"] },
});
