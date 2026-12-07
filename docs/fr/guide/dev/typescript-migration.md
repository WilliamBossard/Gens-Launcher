# Architecture de Typage Statique (Rust + TypeScript Strict)

<div style="display: flex; gap: 8px; margin: 1rem 0; flex-wrap: wrap;">
  <img src="https://img.shields.io/badge/Backend-Rust%202024%20(0%20Warning)-orange.svg" alt="Rust" />
  <img src="https://img.shields.io/badge/Frontend-TypeScript%20Strict-blue.svg" alt="TypeScript Strict" />
  <img src="https://img.shields.io/badge/Bundler-Vite%20%2B%20Biome-green.svg" alt="Vite + Biome" />
</div>

Gens-Launcher combine un **backend Rust compilé statiquement à zéro warning** (`src-tauri/`) avec un **frontend bundlé par Vite, linté par Biome et vérifié par TypeScript strict** (`frontend/tsconfig.json` avec `allowJs: true`, `checkJs: true`, `strict: true`, `noEmit: true`).

---

## 1. Philosophie Architecturale

1. **Sûreté mémoire et typage fort côté Backend :** Toute la logique système (fichiers, réseau, crypto, archives, lancement Java) est compilée par `rustc` et validée par `cargo clippy --all-targets -- -D warnings`.
2. **Bundling Vite & Frontend 100 % `.ts` :** Vite regroupe et minifie tous les modules TypeScript dans `frontend/dist/` avec HMR instantané en développement. Tous les fichiers applicatifs du frontend ont été migrés de `.js` vers `.ts` (seul `src/gens-core/components/skinview3d.bundle.min.js` subsiste comme bundle vendor tiers minifié).
3. **Couverture stricte à 100 % :** `frontend/tsconfig.json` impose `"strict": true` sur `renderer.ts`, `src/tauri/client.ts`, `src/ui/*`, `src/launch/*`, `src/archives/*` et `src/local/*` (le shim legacy `window.api` ayant été entièrement supprimé).

---

## 2. Contrats de Types Frontend (`frontend/src/types/`)

| Fichier | Rôle |
| --- | --- |
| `frontend/src/types/ipc.ts` | Définit `SEND_CHANNELS`, `INVOKE_CHANNELS`, `RECEIVE_CHANNELS`, `WindowApi` et le protocole JSON `HorizonEvent`. |
| `frontend/src/types/models.ts` | Interfaces métier : `MinecraftInstance`, `MinecraftAccount` (`OfflineAccount` \| `MicrosoftAccount`), `GlobalSettings`, `ThemeSettings`. |
| `frontend/src/types/global.d.ts` | Déclare les globaux typés sur `Window` (`window.api`, `window.store`, gestionnaires UI et helpers). |

---

## 3. Vérification et Workflow Contributeur

Chaque commit et Pull Request est validé automatiquement par GitHub Actions (`.github/workflows/ci.yml`).

Avant de soumettre vos modifications, exécutez localement :

```bash
# 1. Lint strict Rust (0 warning toléré)
cd src-tauri
cargo clippy --all-targets -- -D warnings

# 2. Suite de tests unitaires et de sécurité Rust
cargo test

# 3. Frontend Biome lint, TypeScript strict & build Vite
cd ../frontend
npm ci
npm run lint
npm run typecheck
npm run build
```
