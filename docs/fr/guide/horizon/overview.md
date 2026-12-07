# Gens-Horizon : Architecture du Moteur Cloud

<div style="display: flex; gap: 8px; margin: 1rem 0; flex-wrap: wrap;">
  <img src="https://img.shields.io/badge/Moteur-CLI%20Headless-blue.svg" alt="Moteur" />
  <img src="https://img.shields.io/badge/Protocole-IPC%20JSON%20Stream-green.svg" alt="Protocole" />
  <img src="https://img.shields.io/badge/Stockage-Agnostique-orange.svg" alt="Stockage" />
</div>

**Gens-Horizon** est le moteur de synchronisation cloud déporté et autonome (« headless ») de l'écosystème Gens, écrit en **Go (Golang)**. Conçu pour s'exécuter en tâche de fond en tant que sous-processus de Gens-Launcher, il gère la synchronisation bidirectionnelle, le versionnement et la restauration des instances Minecraft avec les fournisseurs cloud majeurs (Google Drive, Dropbox, OneDrive).

---

## 1. Rôle et Philosophie de Conception

Dans la plupart des lanceurs traditionnels, la sauvegarde cloud se limite à compresser l'intégralité du dossier du jeu dans une archive de plusieurs centaines de mégaoctets et à l'envoyer sur un serveur. Cette méthode entraîne une consommation excessive de bande passante, des temps d'attente prolongés et des risques de saturation d'espace.

Gens-Horizon résout ce problème grâce à :
- Une synchronisation différentielle fine (**Delta Sync**) : seuls les blocs et fichiers altérés sont empaquetés et téléversés.
- Une indépendance totale vis-à-vis de l'interface graphique : le moteur compile en un binaire natif Go autonome (`Horizon.exe` / `Horizon`) sans aucune dépendance d'exécution.
- Une conception agnostique du fournisseur cloud via le pattern Factory.
- Une résilience accrue face aux pannes réseau et aux arrêts inopinés grâce à des verrous atomiques et un protocole de battement de cœur.

---

## 2. Topologie des Composants

L'architecture interne de Gens-Horizon s'articule autour des modules suivants :

```text
                                  [ CLI / Launcher IPC ]
                                             |
                                             v
                                          main.go
                                             |
         +-----------------+-----------------+-----------------+
         |                 |                 |                 |
         v                 v                 v                 v
operations/check  operations/sync   operations/upload  operations/rollback
         |                 |                 |                 |
         +-----------------+--------+--------+-----------------+
                                    |
                                    v
                            scanner/ (SHA-256)
                                    |
                                    v
                           providers/ (Factory)
                     /              |              \
                    v               v               v
           providers/google  providers/dropbox  providers/onedrive
                                    |
        +---------------------------+---------------------------+
        |                           |                           |
        v                           v                           v
      lock/                       auth/              operations/cloud_ops
(Verrous atomiques)        (PBKDF2 / AES-GCM)        (Index & Nettoyage)
```

- **`main.go`** : Routeur CLI principal. Dispatche les sous-commandes (`--sync`, `--login`, `--rollback`, `--check`, `--upload`, `--quota`) et écoute `os.Stdin` pour les commandes `SHUTDOWN`. Les logs de diagnostic sont dirigés vers `os.Stderr`, préservant la pureté du flux JSON sur `os.Stdout`.
- **`scanner/`** : Moteur de balayage local haute performance. Calcule les empreintes SHA-256 via un pool de 16 goroutines et des vérifications rapides (`mtime`/taille).
- **`operations/upload.go`** : Détecte les modifications locales par rapport au dernier état connu, crée une archive delta ciblée et l'envoie sur le cloud.
- **`operations/sync.go`** : Interroge l'index distant, télécharge chronologiquement les deltas manquants et les applique localement.
- **`operations/cloud_ops.go`** : Centralise la manipulation de l'index distant et assure la purge des sauvegardes en double ou obsolètes.
- **`operations/rollback.go`** : Reconstruit l'historique de manière déterministe pour restaurer une instance à n'importe quel point de sauvegarde antérieur.
- **`ziputils/`** : Compression et décompression ZIP en streaming en Go avec protection stricte anti-Path Traversal (Zip-Slip) et validation de l'en-tête binaire (`0x504B0304`).

---

## 3. Protocole de Communication IPC JSON

Gens-Horizon communique avec Gens-Launcher via ses flux standard `stdout` et `stdin`. Tous les messages émis sur `stdout` sont strictement formatés en JSON unitaire :

```json
{
  "type": "PROGRESS",
  "step": "COMPRESSING",
  "value": 65,
  "instance": "Survie_Folia"
}
```

### Types d'événements supportés :
- `PROGRESS` : Progression d'étape (`SCANNING`, `COMPRESSING`, `UPLOADING`, `APPLYING_DELTA`).
- `INFO` : Messages d'information textuels.
- `SUCCESS` : Notification de fin d'opération avec métadonnées de synchronisation.
- `ERROR` : Signalement d'anomalie avec code d'erreur typé.
- `ROLLBACK_LIST` : Énumération chronologique des deltas disponibles pour restauration.
- `CHECK_RESULT` : Bilan comparatif entre l'état local et l'état distant.
- `CLOUD_LIST` : Inventaire complet des instances synchronisées sur le cloud.
