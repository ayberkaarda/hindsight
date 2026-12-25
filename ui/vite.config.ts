import tailwindcss from "@tailwindcss/vite";
import react from "@vitejs/plugin-react";
import { defineConfig } from "vitest/config";

export default defineConfig({
  // An inlined file would become a data: address, which the content security policy forbids.
  build: { assetsInlineLimit: 0, target: "es2023" },
  plugins: [react(), tailwindcss()],
  test: { environment: "jsdom", include: ["src/**/*.test.{ts,tsx}"] },
});
