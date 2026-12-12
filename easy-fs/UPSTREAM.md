# Vendored easy-fs

Source: https://github.com/rcore-os/rCore-Tutorial-v3/tree/47bbec297476f0009b8b3ac99fc9fb11743bd837/easy-fs

Revision: `47bbec297476f0009b8b3ac99fc9fb11743bd837`. The source files retain their upstream authorship; the upstream GPL-3.0 license is included as `LICENSE`.

Local changes:

- Pin `spin` 0.9.9 and `lazy_static` 1.5.0; upstream spin 0.7 versions are yanked. Add license metadata and remove a workspace-ignored release profile.
- Export `block_cache_sync_all` so kernel shutdown and the host packer can explicitly flush dirty blocks.
- Add `Inode::size()` to check file and aggregate capacity limits before upstream allocation, which uses `unwrap` on a full bitmap.

- 2026-10-05: add checked inode/data/index allocation with preparation rollback, bounded bitmap accounting, directory tombstone reuse, name detachment and explicit last-owner inode reclamation. Legacy disk layouts remain unchanged. Kernel and packer use checked calls; old compatibility allocation methods remain for fresh-filesystem initialization.
- Key the shared block cache by device identity and block number, after a host test reproduced cross-device cache contamination.

- The shared MiniOS file layer now lives in [mini-vfs](../vfs/src/lib.rs). It supports directories, 64 named entries across the tree, a 1 MiB file limit and a 24 MiB logical quota. Deleted files still open count toward usage until the final reference is released.
- The ArceOS driver uses fallible block and cache operations. The original teaching kernel retains its legacy driver policy.
- MiniOS adds a [redo journal](../docs/design/storage-journal.md), commit boundaries and detached inode tracking. A separate 2 MiB prefix keeps the existing 32 MiB easy-fs layout intact. Plain images remain unjournaled.

These local changes retain the upstream GPL-3.0 license.
