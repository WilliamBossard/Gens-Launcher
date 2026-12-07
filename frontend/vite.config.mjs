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

      const skinBundleSrc = path.join(root, "src/gens-core/components/skinview3d.bundle.min.js");
      const skinBundleDst = path.join(dist, "src/gens-core/components/skinview3d.bundle.min.js");
      if (fs.existsSync(skinBundleSrc)) {
        fs.mkdirSync(path.dirname(skinBundleDst), { recursive: true });
        fs.copyFileSync(skinBundleSrc, skinBundleDst);
      }

      const icoSrc = path.join(root, "assets/icon.ico");
      if (fs.existsSync(icoSrc)) {
        fs.copyFileSync(icoSrc, path.join(dist, "favicon.ico"));
      }
    }
  };
}

export default defineConfig({
  plugins: [copyStaticRuntimeAssets()],
  server: {
    port: 5173,
    strictPort: true
  },
  build: {
    outDir: "dist",
    emptyOutDir: true
  }
});
