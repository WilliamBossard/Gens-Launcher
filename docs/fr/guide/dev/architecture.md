# Architecture Système Globale

<div style="display: flex; gap: 8px; margin: 1rem 0; flex-wrap: wrap;">
  <img src="https://img.shields.io/badge/Runtime-Rust%20%2B%20Tauri%20v2-orange.svg" alt="Rust + Tauri v2" />
  <img src="https://img.shields.io/badge/Async-Tokio-blue.svg" alt="Tokio" />
  <img src="https://img.shields.io/badge/Mod%C3%A8le-WebView%20Isol%C3%A9e-green.svg" alt="WebView Isolée" />
</div>

Gens-Launcher est l'interface graphique officielle (GUI) de l'écosystème Gens. Construit sur **Rust + Tauri v2**, son rôle principal est d'orchestrer :

1. L'authentification sécurisée des joueurs via les APIs Microsoft et Xbox Live.
2. La vérification des assets, le téléchargement des dépendances et le lancement de Minecraft nativement en Rust (`src-tauri/src/game/`).
3. L'exécution asynchrone et la communication avec **Gens-Horizon**, le moteur de synchronisation cloud différentielle.

---

## Modèle de Séparation Stricte

L'architecture sépare strictement les opérations système privilégiées de l'interface utilisateur en trois couches isolées :

```text
+-------------------------------------------------------------------+
|                   BACKEND RUST (src-tauri/src/)                   |
|  - main.rs & commands.rs : Cycle de vie Tauri v2, commandes typées  |
|  - game/ (launch, download, forge, java, rules) & game_validation |
|  - sandbox.rs & fs_ops.rs : FS confiné (lexical + anti-symlink)   |
|  - network/ (apis, download, ms_auth, upload) : OAuth2, proxy Mojang/CF|
|  - crypto.rs : DPAPI Win, Keychain/Secret Service, PBKDF2/AES-GCM |
|  - archive.rs, horizon/, updater.rs, system/, discord.rs,          |
|    ping.rs, nbt.rs                                                |
+---------------------------------+---------------------------------+
                                  |
               IPC Asynchrone     | (__TAURI__.core.invoke / events)
               Liste blanche      |
                                  v
+-------------------------------------------------------------------+
|          PONT DE SÉCURITÉ (frontend/src/tauri/client.ts)           |
|  - Listes blanches statiques (SEND / INVOKE / RECEIVE)            |
|  - Protocole asset:// confiné à $APPDATA/GensLauncher/**          |
|  - Surface IPC typée (aucun bridge global window.api)             |
+---------------------------------+---------------------------------+
                                  |
                                  v
+-------------------------------------------------------------------+
|               FRONTEND WEBVIEW (TypeScript Strict)                |
|  - frontend/renderer.js (checkJs + strict), HTML5, CSS natif      |
|  - Zéro accès direct à l'OS ou Node.js                            |
|  - Gestionnaires UI : AccountUI, InstancesUI, ModsUI, CloudUI     |
+-------------------------------------------------------------------+
```

---

## Découpage des Composants

### 1. Backend Natif Rust (`src-tauri/src/`)

Compilé nativement (Rust édition 2024, LTO + strip, binaire ~11 Mo) avec le runtime asynchrone Tokio :

- **`main.rs` & `commands/`** : Point d'entrée Tauri v2. Initialise la barre d'état système, le verrou single-instance, le parsing `--auto-launch=`, `AppState` et les commandes `#[tauri::command]` typées.
- **`game/` (`mod.rs`, `launch.rs`, `download.rs`, `forge.rs`, `java.rs`, `rules.rs`) & `game_validation.rs`** : Moteur de lancement Minecraft natif modulaire (Vanilla / Fabric / Quilt / Forge / NeoForge), ForgeWrapper, règles OS/arch Mojang, téléchargements parallèles vérifiés par SHA-1, scanner Java, installeur Adoptium asynchrone vérifié par SHA-256 et validateurs JVM/URL/overrides.
- **`sandbox.rs` & `fs_ops.rs`** : Service de fichiers confiné appliquant les bornes lexicales et la résolution canonique `realpath` (anti-symlink/junction), le blocage UNC, la denylist renderer et les écritures atomiques.
- **`network/` (`mod.rs`, `apis.rs`, `download.rs`, `ms_auth.rs`, `upload.rs`)** : Téléchargements streamés HTTPS (`reqwest` + `rustls` + `tokio::fs`), OAuth2 Device Code Microsoft, proxy Mojang skins/profils, APIs Modrinth/CurseForge et validation Magic Bytes des fichiers importés.
- **`horizon/` (`mod.rs`, `install.rs`, `runner.rs`, `settings.rs`)** : Pont exclusif vers `Horizon.exe` / `Horizon` avec vérification SHA-256 contre GitHub Releases et liste blanche stricte des arguments CLI.
- **`crypto.rs`** : DPAPI Windows (FFI direct `crypt32.dll`), trousseau natif macOS Keychain / Linux Secret Service (avec fallback transparent), déchiffrement de l'ancien format Electron `safeStorage:` (`Local State`), **PBKDF2 (600 000 itérations) + AES-256-GCM** et hachage de fichiers en streaming (64 Kio).
- **`updater.rs`** : Auto-updater natif compatible avec les manifestes `electron-updater` (`latest.yml`, `latest-linux.yml`, `latest-mac.yml`) avec vérification SHA-512 obligatoire et support APT `.deb` sur Linux.

### 2. Couche API Tauri Modulaire (`frontend/src/tauri/`)

- Expose des APIs typées par domaine (`api.ts` : `horizonApi`, `gameApi`, `instanceApi`, `authApi`, `javaApi`, `modApi`, `archiveApi`, `updaterApi`, `appApi`) et des modules spécialisés (`core.ts`, `fs.ts`, `path.ts`, `system.ts`, `security.ts`) au-dessus de Tauri v2 (`@tauri-apps/api`), ré-exportés par `client.ts` sans aucun shim legacy `window.api` ni routage Electron.
- Applique la liste blanche statique des événements entrants (`VALID_RECEIVE_CHANNELS` via `ipcOn`).
- Restreint les écritures chiffrées (`writeSecureJson`) exclusivement à `accounts.json` et `cf_api_key.enc`.
- Convertit les chemins locaux via `convertFileSrc` (`asset://`) dans le périmètre `$APPDATA/GensLauncher/**`.

### 3. Frontend WebView (`frontend/`)

- **`frontend/renderer.js` / HTML / CSS** : Interface modulaire légère bundlée et minifiée par **Vite** (`frontend/dist`), lintée par **Biome** et vérifiée statiquement par **TypeScript** (`checkJs: true`, `strict: true`).
- S'exécute dans la WebView native du système (WebView2 sous Windows, WebKitGTK sous Linux, WKWebView sous macOS) sans aucun runtime Node.js exposé.

---

## Cycle de Vie et Performance Asynchrone

- **Runtime Tokio non bloquant :** Les opérations lourdes (disque, archives, chiffrement) tournent dans `tokio::task::spawn_blocking`, gardant l'interface fluide même lors d'extractions de gros modpacks.
- **Injection initiale (`window.__GENS_BOOT__`) :** Les métadonnées système (`appData`, `platform`, `arch`, `version`, mémoire, `isAutoLaunch`, `isAppImage`) sont injectées dès la création de la fenêtre, éliminant tout appel IPC synchrone au démarrage.
