import { createHash } from "node:crypto";
import { readFileSync } from "node:fs";
import { defineConfig } from "vite";

const renderer = readFileSync(new URL("./node_modules/mermaid/dist/mermaid.min.js", import.meta.url));
export default defineConfig({
  define: { "process.env.NODE_ENV": '"production"', __MERMAID_HASH__: JSON.stringify(createHash("sha256").update(renderer).digest("hex")) },
  build: {
    minify: true,
    target: ["chrome105", "safari15.4"],
    cssTarget: "safari15.4",
    lib: {
      entry: "src/main.tsx",
      name: "SignoffBoard",
      formats: ["iife"],
      fileName: "board",
      cssFileName: "board",
    },
    rolldownOptions: {
      onwarn(warning, warn) {
        // Client-only bundle, so React Server Components directives are irrelevant.
        if (warning.code !== "MODULE_LEVEL_DIRECTIVE") warn(warning);
      },
    },
  },
  plugins: [{
    name: "signoff-board-resource",
    generateBundle: {
      order: "post",
      handler(_options, bundle) {
        const files = Object.values(bundle);
        const script = files.find((file) => file.type === "chunk");
        const style = bundle["board.css"];
        if (files.length !== 2 || !script || style?.type !== "asset" || typeof style.source !== "string") {
          this.error("Expected one script and one stylesheet for the shared board.");
        }
        // Keep the MCP resource self-contained and compatible with the existing Refresh loader.
        const html = [
          '<!doctype html><html lang="en"><meta charset="utf-8">',
          "<style>", style.source.replace(/<\/style/gi, "<\\/style"), "</style>",
          "<body><script>", script.code.replace(/<\/script/gi, "<\\/script"), "</script></body></html>",
        ].join("\n");
        this.emitFile({ type: "asset", fileName: "mermaid.min.js",
          source: renderer });
        delete bundle[script.fileName];
        delete bundle[style.fileName];
        this.emitFile({ type: "asset", fileName: "board.html", source: html });
      },
    },
  }],
});
