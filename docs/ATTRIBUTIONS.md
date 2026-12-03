# Attributions & Provenance

## Independence & Non-Affiliation Disclaimer

**Nomarchy is NOT Omarchy.** Nomarchy (`nomarchy-server`) is an independent, unofficial community headless Arch Linux server OS. It is not affiliated with, endorsed by, sponsored by, or maintained by **Omarchy** (`omacom/omarchy`), **Basecamp**, or **37signals**.

For technical compatibility with upstream Arch/`pkgs.omarchy.org` packages, unit dependencies, and local AI ecosystem tools, Nomarchy retains internal paths and identifiers such as `/usr/share/omarchy`, `/etc/omarchy-*`, `omarchy-*.slice`, `omarchy-*.service`, and `omarchy-server-status`.

Nomarchy builds directly on existing open-source ecosystems and specifies clear boundaries between upstream software, targeted ecosystem projects, and original work authored in this repository.

## Upstream Projects & Open-Source Foundations

| Area / Component | Upstream Attribution | Role in Nomarchy |
|---|---|---|
| Base distribution, edition structure, kernel (`linux-omarchy`), ALPM baseline | **Omarchy** ([omacom/omarchy](https://github.com/omacom/omarchy), `omacom/omarchy-pkgs`) & **Arch Linux** (`pacman`, `libalpm`, `mkinitcpio`, `arch-install-scripts`) | Core OS baseline, package split baseline, and upstream package baseline tracked for compatibility (independent/unofficial) |
| Local AI runtime, routing gateway & model registry (targeted by RFC & manifests) | **0xSero** (`0xSero/omarchy-local-ai`, `0xSero/harness-bridge`), **Sybil Solutions** (`sybil-solutions/gateway`, `sybil-solutions/local-ai-registry`) | Model serving, inference socket protocols, and local AI gateway alignment in [RFC-omarchy-server-ai.md](RFC-omarchy-server-ai.md) |
| Sandboxed agent orchestrator (role manifest target) | **herdr** (`herdrdev/herdr-core`) | Referenced in [agent-worker.packages](../install/server/roles/agent-worker.packages) |
| Workspace namespace & filesystem sandbox | **Bubblewrap** ([containers/bubblewrap](https://github.com/containers/bubblewrap)) | Underlying sandboxing primitive invoked by `omarchy-sandbox-run` (`--net none`, `--perms 0000`) |
| Zero-trust egress & UNIX-socket routing proxies | **Caddy** (`caddyserver/caddy`), **socat**, **tinyproxy** (`tinyproxy/tinyproxy`) | Verified Caddy v2.11 UNIX-socket reverse-proxy configs and sandbox gateway bridging |
| Container & microVM runtimes | **Docker / Moby**, **containerd**, **Podman** (`containers/podman`), **crun** (`containers/crun`), **libkrun / krun** (`containers/libkrun`), **passt** | Role overlays and low-overhead container/microVM execution |
| Kernel subsystems, init, networking & imaging | **Linux kernel** (`ext4 fast_commit`, `Btrfs`, `zram`, `LZ4`, `TCP BBR` + `fq`, `virtio-scsi`, `kvm-clock`), **systemd** (`networkd`, `resolved`, `oomd`, `sysusers`, `tmpfiles`, `zram-generator`, `mkosi`), **QEMU** (`qemu-img`) | Filesystem/network/cgroup primitives and qcow2 virtualization image generation |
| Git performance primitives | **Git** (`git-worktree`, `fsmonitor--daemon`, `commit-graph`, `untrackedCache`, parallel checkout) | Built-in acceleration features configured in [gitconfig](../default/git/gitconfig) and orchestrated by [omarchy-worktree](../bin/omarchy-worktree) |
| SSH, mesh networking, cryptography & encrypted unlock | **OpenSSH**, **Tailscale**, **GnuPG**, **Clevis / LUKS / tpm2-tools / tinyssh / sbctl / Limine** | Headless auth, GPG signature checks, and RFC NBDE disk recovery (`recovery-nbde.packages`) |

## Original Work Authored in Nomarchy

- **Specification & Multi-Model Adversarial Hardening:** [RFC-omarchy-server-ai.md](RFC-omarchy-server-ai.md) (Draft v93), synthesized across multi-model review rounds (`codex/gpt-6.2-astra`, `claudeAgent/claude-opus-5-5`, `antigravity/gemini-4-neon`), documenting the two-stage upgrade split rollout, NBDE recovery, and root-cause fixes including the upstream `pacman-key --verify` `PIPESTATUS` bug and `/data/agent-accounts` permission model.
- **Server Runtime & Security Tooling:** Original scripts, C launcher, ALPM/GPG tooling, and udev/initcpio integration in:
  - [bin/](../bin/) (`omarchy-edition`, `omarchy-edition-server`, `omarchy-server-status`, `omarchy-worktree`, `omarchy-dev-check-server-packages`)
  - [boot/sync-device-lockdown](../boot/sync-device-lockdown) & [initcpio/install/](../initcpio/install/) (`omarchy-device-lockdown`, `omarchy-server-slim`)
  - [lib/](../lib/) (`omarchy-sandbox-run.c`, `omarchy-sandbox-run.sh`, `omarchy-server-calc-limits`, `alpm-plan`, `verify-pkg-sig`, `split-lock-reap`, `egress-caddy-run`, `ssh-login-wrapper`, `update-boot-check`)
  - [default/](../default/), [etc/](../etc/), [install/](../install/), and [scripts/build-server-image.sh](../scripts/build-server-image.sh) — headless OS tuning, package split manifests, benchmark-validated configs, and direct-UKI `qcow2` builder.
