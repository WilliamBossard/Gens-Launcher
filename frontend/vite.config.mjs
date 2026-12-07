import fs from "node:fs";
import path from "node:path";
import { defineConfig } from "vite";

function copyStaticRuntimeAssets() {
  return {
    name: "copy-static-runtime-assets",
    closeBundle() {
      const root = process.cwd();
      const dist = path.join(root, "dist");

      const copyDir = (src, dst) => {
        if (!fs.existsSync(src)) return;
        fs.mkdirSync(dst, { recursive: true });
        for (const entry of fs.readdirSync(src, { withFileTypes: true })) {
          const s = path.join(src, entry.name);
          const d = path.join(dst, entry.name);
          if (entry.isDirectory()) copyDir(s, d);
          else fs.copyFileSync(s, d);
        }
      };

      copyDir(path.join(root, "src/locales"), path.join(dist, "src/locales"));
      copyDir(path.join(root, "assets"), path.join(dist, "assets"));

      const icoSrc = path.join(root, "assets/icon.ico");
      if (fs.existsSync(icoSrc)) {
        fs.copyFileSync(icoSrc, path.join(dist, "favicon.ico"));
      }
    }
  };
}

function htmlPartialsPlugin() {
  const root = process.cwd();
  const resolveIncludes = (html) =>
    html.replace(/<!--\s*@include\s+([^\s]+)\s*-->/g, (_m, relPath) => {
      const fullPath = path.resolve(root, relPath);
      if (!fullPath.startsWith(root + path.sep) || !fs.existsSync(fullPath)) {
        throw new Error(`Missing HTML partial: ${relPath}`);
      }
      return resolveIncludes(fs.readFileSync(fullPath, "utf8"));
    });

  return {
    name: "html-partials",
    transformIndexHtml(html) {
      return resolveIncludes(html);
    },
    handleHotUpdate({ file, server }) {
      if (file.endsWith(".html") && file.includes(`${path.sep}partials${path.sep}`)) {
        server.ws.send({ type: "full-reload" });
      }
    }
  };
}

export default defineConfig({
  plugins: [htmlPartialsPlugin(), copyStaticRuntimeAssets()],
  server: {
    port: 5173,
    strictPort: true
  },
  build: {
    outDir: "dist",
    emptyOutDir: true,
    // skinview3d (~517 kB) is already code-split into a lazy chunk via dynamic import()
    chunkSizeWarningLimit: 600
  }
});
