import { defineConfig } from "vite";

export default defineConfig({
  clearScreen: false,
  server: { port: 1420, strictPort: true },
  envPrefix: ["VITE_", "TAURI_"],
  build: { target: ["es2022", "chrome105", "safari13"], minify: "esbuild", sourcemap: false }
});