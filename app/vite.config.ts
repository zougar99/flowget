import { defineConfig } from "vite";
import react from "@vitejs/plugin-react";

// The dev server is also the preview: it binds every interface and accepts the
// host the preview proxy sends (`*.e2b.app`), which a Vite allow-list would
// otherwise refuse. `base: "./"` keeps the built asset paths relative, so the
// Tauri shell can serve the same files from `tauri://localhost`.
export default defineConfig({
  plugins: [react()],
  base: "./",
  server: {
    host: "0.0.0.0",
    port: 5173,
    strictPort: true,
    allowedHosts: true,
  },
  build: {
    outDir: "dist",
    target: "es2022",
  },
  test: {
    environment: "jsdom",
    globals: true,
    setupFiles: ["./src/test/setup.ts"],
  },
});
