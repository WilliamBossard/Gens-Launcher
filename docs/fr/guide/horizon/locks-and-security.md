# Verrous Atomiques et Sécurité d'Intégrité

<div style="display: flex; gap: 8px; margin: 1rem 0; flex-wrap: wrap;">
  <img src="https://img.shields.io/badge/Verrouillage-Atomique%20%2B%20Heartbeat-blue.svg" alt="Verrouillage" />
  <img src="https://img.shields.io/badge/S%C3%A9curit%C3%A9-Anti--Zip%20Slip-green.svg" alt="Anti-Zip Slip" />
  <img src="https://img.shields.io/badge/Restauration-Rollback%20D%C3%A9terministe-orange.svg" alt="Restauration" />
</div>

Dans un écosystème où plusieurs machines peuvent tenter d'accéder au même profil Minecraft sur le cloud, la prévention de la corruption de données et l'intégrité des archives décompressées constituent une priorité absolue.

---

## 1. Protocole de Verrouillage Atomique (`lock/lock.go`)

Pour empêcher que deux instances de synchronisation ne s'exécutent simultanément sur le même dossier de jeu, Gens-Horizon applique un mécanisme de verrouillage physique strict combiné aux verrous système (`flock_windows.go` / `flock_other.go`) :

```text
[ Début de Synchronisation ]
              |
              v
    Tentative de création :
    os.OpenFile('horizon.lock', O_CREATE|O_EXCL|O_WRONLY)
              |
       +------+------+
       |             |
   [ SUCCÈS ]    [ ÉCHEC (EEXIST) ]
       |             |
       |             v
       |    Inspection du Verrou Existant :
       |    - Le PID maître est-il encore en vie ?
       |    - Le verrou date-t-il de plus de 30s ? (Seuil d'expiration)
       |             |
       |      +------+------+
       |      |             |
       |  [ ACTIF ]   [ ORPHELIN / MORT ]
       |      |             |
       |   Conflit          v
       |   détecté    Purge du verrou
       |   (Arrêt)    & Recréation
       |                    |
       +--------------------+
              |
              v
[ Boucle Heartbeat toutes les 5 secondes ]
os.Chtimes('horizon.lock', now, now)
              |
              v
[ Fin de synchronisation : os.Remove('horizon.lock') ]
```

### Le Battement de Cœur (Heartbeat 5s)
Pendant toute la durée de la synchronisation (balayage, compression, téléversement), le processus maître met à jour la date de modification (`mtime`) du fichier `horizon.lock` toutes les 5 secondes.

### Détection des Verrous Orphelins (Stale Locks)
Si l'ordinateur s'éteint brutalement ou si le processus est tué (`SIGKILL`), le fichier `horizon.lock` persiste sur le disque. Au prochain lancement, Gens-Horizon inspecte le verrou :
1. **Test d'activité du PID :** Si le système d'exploitation confirme que le PID n'existe plus, le verrou est déclaré orphelin et purgé immédiatement.
2. **Seuil d'inactivité (30 secondes) :** Même si le PID a été réaffecté par l'OS, un verrou dont le heartbeat date de plus de 30 secondes est automatiquement invalidé.

### Couplage avec le Lanceur (`src-tauri/src/horizon/runner.rs`)
Le backend Rust de Gens-Launcher exécute les opérations Horizon de manière séquentielle via une file dédiée et se coordonne via `horizon.lock` et l'IPC `stdin`/`stdout` pour éviter toute opération cloud concurrente.

---

## 2. Décompression Sécurisée et Protection Anti-Zip Slip (`ziputils/`)

L'extraction d'archives ZIP distantes présente des risques majeurs si une archive malveillante contient des chemins relatifs piégés (ex: `../../../../Windows/System32`). Gens-Horizon neutralise cette menace :

1. **Validation du Chemin d'Extraction :**
   Chaque chemin d'entrée de l'archive est nettoyé et vérifié pour rester strictement confiné dans le répertoire cible ; toute tentative de traversée (`..`) ou chemin absolu est immédiatement rejetée.
2. **Contrôle de Signature Binaire :**
   Avant toute décompression, le moteur vérifie que le fichier commence bien par le marqueur magique ZIP `0x504B0304` (`PK\x03\x04`) et que le répertoire central (*Central Directory*) est lisible.
3. **Décompression en Streaming (`archive/zip`) :**
   L'extraction traite les entrées en continu avec bornes de taille sans charger l'intégralité du ZIP en mémoire vive, évitant les crashs sur des modpacks volumineux.

---

## 3. Restauration Déterministe d'Historique (`operations/rollback.go`)

En cas de problème en jeu, Gens-Horizon permet de remonter dans le temps :
- Chaque session de synchronisation crée un instantané identifié par son timestamp et son empreinte de manifeste.
- La commande `--rollback --instance "Nom" --target "<timestamp>"` reconstruit l'arborescence exacte de l'instance telle qu'elle existait à ce point précis, en rejouant ou en annulant chronologiquement les deltas nécessaires.
