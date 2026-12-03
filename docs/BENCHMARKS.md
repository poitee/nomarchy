# Nomarchy Benchmarks

Real-VM interleaved A/B benchmarks comparing **Nomarchy** (`nomarchy-server`, an independent, unofficial headless Arch Linux server OS not affiliated with Omarchy) against a live **Desktop Omarchy** AI VM on the same QEMU/KVM (`q35`, `OVMF`, `virtio-scsi-single`, `cpu=host`, Dual Xeon E5-2650 v3) hypervisor host.

## Methodology & Invariants

- **Strict Execution Discipline:** Multi-VM runs alternate `A, B, A, B...` order across trials (`errors = 0`), with CPU turbo pre-warmed, `clocksource=kvm-clock` active, CPU mitigations ON, write barriers ON, and temporary workspaces deleted cleanly after each run.
- **No Unfair Format Inflation:** In the agentic filesystem suite, both VMs execute isolated tasks directly using native Bubblewrap sandboxes and `ext4`-backed workspace storage (`ext4 -O fast_commit` `/data/workspaces` on Nomarchy vs `ext4` `/persist` on Desktop Omarchy) alongside Docker container cold-start comparisons.

---

## 1. Same-Spec Parity Benchmark (`8 vCPU / 24 GiB` vs `8 vCPU / 24 GiB`)

Measured in consolidated rounds `a6_final_verified` (agentic workload suite) and `r7_agentic_rebuilt` (system/infrastructure suite) after clean rebuild.

![Nomarchy Server vs Desktop Omarchy Parity Chart](../assets/benchmarks-parity.png)

### Side-by-Side Parity Scorecard

| Workload (`n`) | Desktop Omarchy (`8c/24G`) Median (Min–Max) | Nomarchy Server (`8c/24G`) Median (Min–Max) | Speedup (`Desktop / Nomarchy`) | Limiter / Engineering Explanation |
|---|---|---|---|---|
| **5,000-file `git worktree add`** (`n=5`) | `748.61 ms` (`689.29–815.30`) | **`321.48 ms`** (`265.20–399.19`) | **`2.33x` faster** | `checkout.workers=0`, `thresholdForParallelism=50`, `index.skipHash=true`, `looseCompression=1`, `commitGraph` |
| **5,000-file clean `git status`** (`n=5`) | `19.49 ms` (`14.94–157.22`) | **`11.34 ms`** (`9.93–17.01`) | **`1.72x` faster** | Global `core.fsmonitor=true` + `untrackedCache=true` removes 5k-`lstat()` racy-git tail spikes (`157 ms` max vs `17 ms`) |
| **5,000-file dirty `git status` (350 paths)** (`n=5`) | `20.39 ms` (`17.36–168.47`) | **`18.24 ms`** (`17.53–20.01`) | **`1.12x`** (8.4x lower tail) | Same `fsmonitor` + `index.skipHash=true` keeps worst case at `20.01 ms` vs `168.47 ms` |
| **350-file `git add -A` & `git commit`** (`n=5`) | Add: `97.70 ms` (`85.27–123.07`)<br>Commit: `56.23 ms` (`48.93–77.93`) | Add: **`83.18 ms`** (`77.53–97.02`)<br>Commit: **`46.98 ms`** (`44.70–55.41`) | Add: **`1.17x`**<br>Commit: **`1.20x`** | `fsyncMethod=batch`, `looseCompression=1`, `index.skipHash=true` |
| **500x SQLite WAL transactions** (`synchronous=FULL`, `n=5`) | `1860.61 ms` (`1338.88–8187.13`) | **`1008.30 ms`** (`810.05–2595.81`) | **`1.85x` faster** | `ext4 -O fast_commit` + `nodiscard`; floor set by hypervisor ZIL sync latency |
| **500x create+write+`fsync`** (`n=5`) | `1687.80 ms` (`1353.15–1738.36`) | **`1025.50 ms`** (`892.75–1632.17`) | **`1.65x` faster** | `ext4 -O fast_commit` journal commit path with barriers enabled |
| **4-way parallel agent worktree turn** (`n=3`) | `515.26 ms` (`504.50–695.18`) | **`398.77 ms`** (`346.86–400.30`) | **`1.29x` faster** | `sched_autogroup_enabled=0`, `fsmonitor`, `limits.d`, `kvm-clock`, lower OS load (`0.54` vs `0.86`) |
| **Sandboxed 6-tool agent turn (`bwrap`, 2k repo)** (`n=5`) | `382.87 ms` (`264.01–461.17`) | **`337.82 ms`** (`305.86–371.15`) | **`1.13x`** | Zero-fork C launcher (`--workspace` + `--perms 0000`); ~200 ms is Python/CLI startup floor |
| **Empty `bwrap` isolation spawn** (`n=10`) | `11.94 ms` (`8.38–14.20`) | **`9.62 ms`** (`7.91–11.65`) | **`1.24x`** | Direct C `execvp("bwrap")` with `--perms 0000 --tmpfs /data/agent-accounts` |
| **5,000-file `rg` search (bare / `bwrap`)** (`n=5`) | Bare: `34.18 ms`<br>`bwrap`: `45.96 ms` | Bare: `34.42 ms`<br>`bwrap`: `44.39 ms` | **`0.99x` / `1.04x`** (parity) | Identical Xeon vCPU & hot page cache |
| **5,000-file `git worktree remove` + branch del** (`n=5`) | `160.70 ms` (`150.70–181.72`) | `214.64 ms` (`203.20–255.26`) | **`0.75x`** (`-54 ms` tradeoff) | Intentional teardown step stops per-worktree `fsmonitor--daemon` cleanly (~54 ms once vs saving ~150 ms on status spikes) |
| **Docker cold start (`alpine true`, `n=7`)** | `a6`: `978.09 ms`<br>`r7`: `1085.05 ms` | `a6`: **`451.20 ms`**<br>`r7`: **`491.08 ms`** | **`2.17x` (`a6`) / `2.21x` (`r7`)** | `ext4 -O fast_commit` + `crun` + `overlay2` + `cgroupfs` + `userland-proxy: false` |
| **Post-loader boot (`r7`, `n=5`) / Cold VM→SSH** | `15.60 s` *(n=1 live)* / `3m 14.9s` full | **`8.32 s`** (`7.86–8.98 s`) / **`18.66 s`** (`18.58–20.66 s`) | **`1.87x`** (`10.45x` vs full boot) | `omarchy-server-slim` `udev`+`lz4` UKI + `systemd-networkd` + masked boot units |
| **OS Footprint (`r7` / `a6`)** | `951` pkgs, `9.91 GiB` `/usr`, `22` svcs, `4194 MiB` total / `2560 MiB` OS est | **`392`** pkgs, **`3.17 GiB`** `/usr`, **`15`** svcs, **`1291 MiB`** idle (`1516 MiB` Docker), **`11.7 GiB` `lz4` zram** | **`2.43x` pkgs, `3.12x` `/usr`, `1.98x–3.25x` RAM** | Headless profile frees ~`1.3–2.9 GiB` extra RAM on 24 GiB guests |

### Optimization Progression (`a0` -> `a6`, Same-Spec `8c/24G` Medians)

| Round | `wt_add` 5k | `st_clean` 5k | `st_dirty` 5k | `git_commit` 350 | 6-Tool Turn (`bwrap`) | 4-Way Parallel | 500x `fsync` | 500x SQLite WAL | `docker` Cold | What Changed |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---|
| `a0_baseline` | 773.6 ms | 20.6 ms | 21.3 ms | 57.4 ms | 460.0 ms | 522.1 ms | 1101.0 ms | 1067.2 ms | 651.7 ms | Pre-tuning server baseline |
| `a1_storage_vfs_zram` | 718.9 ms | 24.8 ms | 39.2 ms | 55.6 ms | 446.5 ms | 469.5 ms | 1078.1 ms | 1037.5 ms | **418.1 ms** | `/data` `nodiscard` + `fstrim.timer`, `11.7G lz4 zram`, VFS sysctls |
| `a2_git_agent_engine` | **251.2 ms** | 222.1 ms | 200.3 ms | 45.9 ms | 449.1 ms | 642.5 ms | 1128.1 ms | 1110.7 ms | 540.1 ms | Parallel checkout sped up `wt_add` `2.86x` and surfaced same-second racy-git `stat()` cliff |
| `a3_sandbox_worktree_runtime` | 288.8 ms | 13.2 ms | 21.2 ms | **39.8 ms** | 299.5 ms | 387.1 ms | 1072.0 ms | 1022.4 ms | 426.4 ms | `core.fsmonitor=true` eliminated racy-git cliff + C `--workspace` launcher + `omarchy-worktree` |
| `a4_kernel_ab` | 299.1 ms | 11.8 ms | **15.7 ms** | 42.0 ms | **196.3 ms** | **312.5 ms** | 1151.3 ms | **844.9 ms** | 437.2 ms | 2×2 A/B showed `clocksource=kvm-clock` + default preemption beat `lazy + tsc` |
| `a5_final_rebuilt` | 276.0 ms | **11.2 ms** | 18.3 ms | 43.6 ms | 265.4 ms | 360.7 ms | **948.7 ms** | 855.6 ms | 429.5 ms | Clean `qcow2` rebuild (`bwrap` empty spawn `8.77 ms`) |
| `a6_final_verified` | 321.5 ms | 11.3 ms | 18.2 ms | 47.0 ms | 337.8 ms | 398.8 ms | 1025.5 ms | 1008.3 ms | 451.2 ms | Clean rebuild + `--perms 0000 --tmpfs /data/agent-accounts` hardening |

---

## 2. Scale-Up Benchmark (`18 vCPU / 64 GiB` + `1 TB` `ext4 fast_commit` vs `8 vCPU / 24 GiB` Desktop VM)

Socket-aligned headless AI dev lane (`18` vCPUs, `64 GiB` RAM, NUMA socket 0 `preferred`, `1 TB` `ext4 -O fast_commit` `/data`) tested head-to-head against the live `8c / 24G` Desktop Omarchy VM (`errors = 0`).

![Nomarchy Scale-Up Benchmark Chart](../assets/benchmarks-scaleup.png)

### Scale-Up Agentic & Multi-Core Scorecard

| Metric (`n`) | Desktop VM (`8c/24G`) Median (Min–Max) | Nomarchy Scale-Up (`18c/64G`) Median (Min–Max) | Delta | Notes & Limiters |
|---|---:|---:|---:|---|
| **`5k` clean `git status`** (`n=5`) | `107.89 ms` (`67.82–188.95`) | **`12.71 ms`** (`9.80–18.31`) | **`8.49x` faster** | `fsmonitor` + `ext4 fast_commit` vs busy desktop `/persist` |
| **`5k` dirty `git status`** (`n=5`) | `98.06 ms` (`83.48–146.78`) | **`19.62 ms`** (`17.89–30.65`) | **`5.00x` faster** | 350 modified paths tracked via index + daemon |
| **`5k` `git worktree add`** (`n=5`) | `791.88 ms` (`709.12–849.59`) | **`231.86 ms`** (`212.19–255.47`) | **`3.42x` faster** | Parallel checkout + `ext4 fast_commit` metadata |
| **350-file `git add -A`** (`n=5`) | `220.49 ms` (`90.20–259.80`) | **`81.85 ms`** (`75.29–101.71`) | **`2.69x` faster** | `looseCompression=1` + `index.skipHash=true` |
| **Docker cold start (`alpine true`)** (`n=7`) | `932.48 ms` (`858.90–1224.82`) | **`523.28 ms`** (`447.72–717.75`) | **`1.78x` faster** | `crun` + `overlay2` + `cgroupfs` on `1 TB` `/data` |
| **4-way parallel agent turn** (`n=3`) | `666.52 ms` (`525.47–818.24`) | **`378.52 ms`** (`370.88–390.16`) | **`1.76x` faster** | Headroom keeps concurrent workers uncontended |
| **`500x` durable `fsync`** (`n=5`) | `1971.58 ms` (`1768.20–2345.80`) | **`1191.35 ms`** (`950.82–1686.47`) | **`1.65x` faster** | `ext4 fast_commit` with barriers ON |
| **16-crate cold `cargo build`** (`--jobs 16` vs `8`, `n=5`) | `885.45 ms` (`850.66–1082.10`) | **`596.63 ms`** (`571.32–678.23`) | **`1.48x` faster** | Deterministic output verified (`RESULT=1859774209541934120`); `rustc 1.100.1` vs `1.99.0`; serial `app`+link tail |
| **8-way parallel worktree loop (`2k` repo)** (`n=5`) | Med `844.66 ms`<br>Max **`1278.17 ms`** | Med **`733.12 ms`**<br>Max **`809.67 ms`** | **`1.15x` med / `1.58x` tail** | Peak concurrency capped at `8` worker procs; `0` stray `fsmonitor--daemon` procs; load `0.62–1.05` vs `2.52–3.52` |
| **`zstd -6 -T0` (`128 MiB` -> `/dev/null`)** (`n=5`) | `118.35 ms` (`96.38–126.99`) | **`104.88 ms`** (`92.51–121.09`) | **`1.13x`** | `18,079 B` output match; ~100 ms thread-spawn floor |
| **`5k` `fd` walk / `git worktree remove`** (`n=5`) | `fd`: `27.78 ms`<br>`wt_rm`: `153.24 ms` | `fd`: `40.68 ms`<br>`wt_rm`: `231.33 ms` | **`0.68x` / `0.66x`** *(slower)* | `fd` spawns `18` vs `8` worker threads on a tiny 5k tree; synchronous `ext4` unlink + clean `fsmonitor` teardown |
