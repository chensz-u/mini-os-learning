# Vendored easy-fs

Source: https://github.com/rcore-os/rCore-Tutorial-v3/tree/47bbec297476f0009b8b3ac99fc9fb11743bd837/easy-fs

Revision: `47bbec297476f0009b8b3ac99fc9fb11743bd837`. The source files retain their upstream authorship; the upstream GPL-3.0 license is included as `LICENSE`.

Local changes:

- Pin `spin` 0.9.9 and `lazy_static` 1.5.0; upstream spin 0.7 versions are yanked. Add license metadata and remove a workspace-ignored release profile.
- Export `block_cache_sync_all` so kernel shutdown and the host packer can explicitly flush dirty blocks.
- Add `Inode::size()` to check file and aggregate capacity limits before upstream allocation, which uses `unwrap` on a full bitmap.

The upstream allocator is not a recoverable disk-full implementation. The wrapper and packer therefore restrict each file to 1 MiB, the root to 64 entries, and aggregate logical file data to 24 MiB on a fixed 32 MiB image. There are no subdirectories, delete, rename, journaling, or crash-recovery guarantees.
