# Atomic Locks and Data Integrity Security

<div style="display: flex; gap: 8px; margin: 1rem 0; flex-wrap: wrap;">
  <img src="https://img.shields.io/badge/Concurrency-Atomic%20Lock%20%2B%20Heartbeat-blue.svg" alt="Concurrency" />
  <img src="https://img.shields.io/badge/Safety-Anti--Zip%20Slip-green.svg" alt="Anti-Zip Slip" />
  <img src="https://img.shields.io/badge/Recovery-Deterministic%20Rollback-orange.svg" alt="Recovery" />
</div>

In a multi-device setup where distinct computers can access the same cloud instance profile, preventing state corruption, race conditions, and unsafe archive decompression is paramount.

---

## 1. Atomic Lockfile Protocol (`lock/lock.go`)

To prevent two synchronization sessions from running concurrently on the same Minecraft directory, Gens-Horizon enforces an atomic physical lockfile protocol combined with OS-level file locking (`flock_windows.go` / `flock_other.go`):

```text
[ Synchronization Starts ]
            |
            v
    Attempt atomic creation:
    os.OpenFile('horizon.lock', O_CREATE|O_EXCL|O_WRONLY)
            |
     +------+------+
     |             |
 [ SUCCESS ]   [ FAILURE (EEXIST) ]
     |             |
     |             v
     |    Inspect Existing Lock:
     |    - Is the master PID still alive?
     |    - Has the lock been silent for > 30s? (Stale threshold)
     |             |
     |      +------+------+
     |      |             |
     |  [ ACTIVE ]   [ ORPHAN / DEAD ]
     |      |             |
     |   Concurrency      v
     |   Abort       Purge stale lock
     |   (Stop)      & recreate
     |                    |
     +--------------------+
            |
            v
[ Active Heartbeat Loop every 5 seconds ]
os.Chtimes('horizon.lock', now, now)
            |
            v
[ Synchronization Finishes: os.Remove('horizon.lock') ]
```

### The 5-Second Heartbeat
Throughout the lifecycle of a synchronization operation (scanning, compression, network transfer), the master process updates the modification time (`mtime`) of `horizon.lock` every 5 seconds.

### Stale Lock Detection
If an unexpected shutdown or hard kill (`SIGKILL`) leaves `horizon.lock` lingering on disk, Gens-Horizon evaluates lock status on its next launch:
1. **Process Liveness Test:** If the OS confirms the PID no longer exists, the lock is declared orphaned and purged immediately.
2. **Inactivity Threshold (30 Seconds):** Even if the PID was subsequently reassigned to another unrelated OS task, a lock whose heartbeat has not updated for over 30 seconds is automatically discarded.

### Process Coupling with Gens-Launcher (`src-tauri/src/horizon/runner.rs`)
The Rust backend of Gens-Launcher runs Horizon operations sequentially via a dedicated queue and coordinates via `horizon.lock` and `stdin`/`stdout` IPC to prevent concurrent cloud operations.

---

## 2. Secure Archive Extraction and Zip Slip Defenses (`ziputils/`)

Decompressing remote zip archives carries inherent risks if an archive contains malicious relative paths (such as `../../../../Windows/System32`). Gens-Horizon mitigates this threat:

1. **Extraction Path Boundary Inspection:**
   Every archive entry path is cleaned and verified to remain strictly inside the target directory; any traversal attempt (`..`) or absolute path is rejected immediately.
2. **Binary Signature Verification:**
   Before initiating decompression, the engine confirms the presence of the standard ZIP magic header `0x504B0304` (`PK\x03\x04`) and verifies that the Central Directory is readable.
3. **Streaming Decompression (`archive/zip`):**
   Extraction streams entries with bounded sizes rather than buffering the entire archive into memory, ensuring stability on large modpack archives.

---

## 3. Deterministic Historical Rollback (`operations/rollback.go`)

If a world save is damaged by gameplay errors or a faulty mod:
- Each cloud synchronization session creates a unique historical snapshot identified by its timestamp and manifest hash.
- Running `--rollback --instance "Name" --target "<timestamp>"` reconstructs the exact directory structure as it existed at that precise moment by chronologically reverting or replaying deltas.
