# Winux Desktop: Phase 0 Findings, Architecture and Roadmap

Status: **approved 2026-12-22** (architecture A and the nested package set). Surveyed 2026-12-22.
Nothing has been installed or configured. No code has been built yet; items marked
*unverified* must be settled by a Phase 1 experiment.

## 1. Environment

| Area | Finding | Consequence |
|---|---|---|
| Machine | MacBookAir8,2, i5-8210Y (2 cores, 4 threads), 15 GiB RAM, 305 GB free | Memory and disk are fine; compile time is the constraint |
| OS | Ubuntu 26.04.1, kernel 7.3.4-2-t2 | T2-specific kernel; hardware quirks may not reproduce elsewhere |
| Session | **GNOME on Wayland, via GDM** (Cinnamon 6.4 is installed but not running) | A nested Wayland window works today |
| GPU | Intel UHD 617, i915, Mesa 26.0.8, OpenGL ES 3.2 | GLES compositor rendering is hardware accelerated |
| Display | 2560x1600 at 60 Hz, 290x180 mm | Needs HiDPI, so fractional scaling is a day-one requirement |
| DRM nodes | i915 is `card1`; `card2`-`card5` are DisplayLink (evdi) virtual cards | GPU selection must never assume `card0` or "first card" |
| Backlight | Only `acpi_video0` (type firmware, 80 steps) | Brightness control on this machine is *unverified* |
| Services | NetworkManager, BlueZ, UPower, power-profiles-daemon, polkit, PipeWire, WirePlumber all active | All planned integrations can be tested here |
| Seat | systemd-logind active, seatd absent | libseat uses its logind backend |
| Virtualization | VT-x and `/dev/kvm` present; QEMU not installed | VM testing is possible later |

Tools present: gcc 15.2, git, gh, pkg-config, Docker, Flatpak, Xwayland 24.1, Alacritty, Nemo,
Nautilus. Missing: Rust, Cargo, and nearly all development headers.

### Package installation has a side effect to avoid

Simulated with `apt-get -s`:

| Set | New | Upgraded |
|---|---|---|
| Nested development only | 21 | **0** |
| Full, including `libgbm-dev` | 50 | **13: the live Mesa and libdrm stack, 26.0.8 to 26.2.4** |

`libgbm-dev` is needed only to run on real hardware (DRM/KMS). Phase 1 therefore starts with the
nested set, and the graphics upgrade becomes a separate decision.

Nested set: `rustup cmake pkg-config libwayland-dev libxkbcommon-dev libegl-dev libgles-dev libpulse-dev mold weston foot`

## 2. Ecosystem

| Component | State | Decision |
|---|---|---|
| Smithay | 0.7.1 (2026-12-16) is 0.7.0 (2025-06) plus 2 commits. `master` is active, with breaking changes | Pin a git commit |
| Iced | 0.14.0 (2025-12), MSRV 1.88, reactive rendering; 0.15 in development | Use 0.14.0 for the shell, subject to the spike |
| iced_exwlshell | 0.21.4, targets Iced 0.14; layer-shell, popups, session lock | Use it; it succeeds `iced_layershell` in the same repository |
| xwayland-satellite | 0.8.3, standalone rootless Xwayland bridge | Fallback only |
| zbus | 6.8.0, MSRV 1.89 | Use for all D-Bus work |
| pipewire (crate) | 0.10.1 | Not used: sound goes through the PulseAudio protocol, which PipeWire also speaks |
| bluer | 0.17.4 | Not needed; call BlueZ through zbus |

**Why Smithay from git.** niri and cosmic-comp both pin git commits rather than a release. The
release also lacks `image_copy_capture` (screenshots and screen sharing) and `background_effect`,
both present on `master`. This is a deliberate exception to "prefer stable dependencies". Upgrades
happen on purpose, one commit bump at a time.

**Iced's gap.** Iced's own windowing cannot create panels. That depends on `iced_exwlshell`, a small
project (159 GitHub stars). It is the most fragile dependency in the plan, so all use of it is kept
in one crate.

**Licensing.** Smithay, Iced and iced_exwlshell are MIT. niri and cosmic-comp are GPL-3.0: we may
study them, but copying their code would require Winux to be GPL-3.0 compatible.

## 3. Architecture

### Approaches considered

| | A. Smithay compositor + Iced shell | B. Existing compositor (labwc) + our shell | C. Build on COSMIC |
|---|---|---|---|
| Work before a usable desktop | Highest | Lowest | Medium |
| Control of snap, Alt+Tab, animation | Full | Limited to what labwc exposes | High, through a fork |
| Main cost | We own input, focus, XWayland, multi-monitor | C dependency; window features hit a ceiling | GPL-3.0; permanent merge burden |

**Recommended: A**, matching the brief. The shell uses only standard or wlr protocols, so it can also
run on labwc. That keeps B available as a fallback and lets shell work proceed if the compositor stalls.

### Processes

```
winux-session            starts and supervises the processes below
 |- winux-compositor     Smithay: windows, input, outputs, XWayland, snapping, Alt+Tab
 |- winux-shell          Iced: wallpaper, desktop icons, taskbar, Start, quick settings, notifications
 '- winux-settings       Iced: ordinary application, runs only while open
```

A fourth process, `winux-ai`, so far only fetches weather forecasts when asked. More is planned for [Winux AI](winux-ai.md#2-architecture-planned). Neither
inference nor orchestration of agents runs in the compositor or the shell.

- **One shell process, not one per component.** Each Iced process carries its own renderer, fonts and
  icon cache. Components remain separate crates.
- **Compositor and shell are separate**, so a shell crash never closes applications.
- **Compositor and shell talk over Wayland**: `wlr-layer-shell`, `wlr-foreign-toplevel-management`
  (taskbar control), `ext-workspace`. A small versioned Unix socket covers the rest, such as snap layouts.
- Smithay supplies only the read-only `ext-foreign-toplevel-list`. We implement the wlr version.

### Workspace

```
crates/
  winux-compositor/    binary
  winux-shell/         binary; the only crate using iced_exwlshell
  winux-settings/      binary (Phase 3)
  winux-ai/            binary; carries out one request and ends; the only crate that uses the internet
  winux-assistant/     pure logic: what a request in words asks for
  winux-session/       binary (Phase 5)
  winux-wm/            pure logic: layout, snapping, focus order; no Smithay types
  winux-config/        typed TOML configuration, live reload
  winux-ipc/           compositor/shell message types
  winux-system/        D-Bus services and sound (Phase 3)
  winux-apps/          .desktop files, icons, search, launching
```

Changes from the brief: taskbar, Start menu and notifications begin as modules in `winux-shell` and
become crates only when they earn it. `winux-wm` is new, so window behaviour can be unit tested
without a display. Crates are created in the phase that needs them.

### Rendering on this GPU

- Compositor: GLES, damage tracking, no redraw when idle, direct scanout for full-screen windows.
- Transparency (`appearance.transparency`) lets shine through what is behind, without blur. Mica effect, not built: blur the
  wallpaper **once** and cache it. No live blur by default.
- Shell: Iced with its GPU renderer (wgpu). [Phase 1](phase-1-results.md) chose the CPU renderer, but in
  Phase 2 moving a whole menu took it 33 ms per frame at 2560x1600, against 8 ms on the GPU.

### XWayland

Use Smithay's built-in X11 window manager. Old X11 applications position their own windows, which
suits a stacking desktop; satellite's README notes Wayland offers clients no absolute positioning.
Satellite remains the fallback if maintaining this proves too costly.

## 4. Risks

| # | Risk | Response |
|---|---|---|
| 1 | **Title bars will not be uniform.** GNOME-style and many browser windows draw their own | Draw Windows-style bars where applications allow it. Offer snap layouts through Super+Z and screen-edge dragging, not only by hovering maximize |
| 2 | ~~Iced shell memory or popup behaviour is inadequate~~ Settled in Phase 1: 16 MiB with the menu open, see [results](phase-1-results.md). Animation was too slow with the CPU renderer | Settled in Phase 2: the GPU renderer, at the cost of more memory; see [results](phase-2-results.md) |
| 3 | Scope: a desktop is years of work for one person | Each phase ends in something usable; no phase starts before its predecessor's exit test passes |
| 4 | Screen sharing and screenshots need a portal backend | Planned in Phase 3 |
| 5 | Smithay API churn; new `iced_exwlshell` versions need a newer Rust than the pinned 1.93.1 | Pinned versions; Smithay types stay out of `winux-wm`; update the compiler deliberately |
| 6 | Slow builds on a 2-core fanless CPU | mold, few features, optimized dependencies only, small crates |
| 7 | DisplayLink virtual cards confuse GPU selection | Select by render node; test with evdi loaded |
| 8 | Nemo's desktop icons will probably not work: `nemo-desktop` has no layer-shell linkage | Draw icons in our shell; use Nemo or Nautilus for file windows |
| 9 | Microsoft trademarks and assets | Use original or openly licensed icons, fonts and wallpaper. Review the name "Winux" before any public release |
| 10 | Winux AI: a small local model may be too weak or too slow, or act wrongly | Measure before building; few typed actions, checked outside the model. See [its risks](winux-ai.md#7-risks) |

### Missing from the brief, but required for daily use

Lock screen, idle and suspend handling, polkit authentication prompts, keyring access, clipboard
persistence, input methods, and an XDG portal backend.

## 5. Roadmap

Each phase ends with a working prototype.

**Phase 1: proof of concept (nested window)**
1. Install the nested package set and a pinned Rust toolchain; create the workspace and CI checks.
2. Compositor opens in a window and runs Alacritty and foot.
3. Move, resize, maximize, minimize, close, focus; logic unit tested in `winux-wm`.
4. Fractional scaling and layer-shell.
5. XWayland with one X11 application.
6. **Iced spike:** a taskbar with a popup, measured under both renderers.

*Exit:* the listed applications work nested; the toolkit decision is made from measurements.

**Phase 1b: real hardware.** Needs separate approval for the Mesa upgrade. Run from a spare TTY,
leaving GDM and existing sessions untouched. *Exit:* one hour of use, clean VT switching and exit.

**Phase 2: shell.** Wallpaper, taskbar, Start menu, application search and launching, multiple
monitors, Alt+Tab. *Exit:* all applications named in the brief launch and are controlled from the taskbar.

**Phase 3: system integration.** Network, Bluetooth, audio, battery, brightness, notifications, quick
settings, first settings pages, polkit agent, portals, lock and idle. *Exit:* a full working day without
returning to GNOME.

**Phase 4: Windows 11 experience.** Snap layouts, workspaces, system tray, calendar, themes, desktop icons, a few
widgets.

*Widgets*, requested on 2026-12-23: small transparent displays on the wallpaper. Only a few of our own (weather, processor,
memory), each switched on in the settings; no framework and no store. Limits: the weather widget may only ask the
service while it is switched on, and the figures must not break the goal of 0.5% processor use at rest. Before building,
try whether existing programs such as Conky or eww already work: Winux offers the protocol they use for this
(`wlr-layer-shell`), but none was tested.

**Winux AI: native computer use.** Requested on 2026-12-23. A native part of Winux, not a separate program:
the user asks in their own words, and local agents under one orchestrator work with them on the desktop, visibly and
within permissions. Since 2026-12-23 it comes last, after Phase 5. It is an epic beside the phases, with stages AI-01 to AI-10 in
[its own document](winux-ai.md#9-stages), and moves none of the phases. AI-01 (architecture and feasibility) has begun;
the rest waits.

**Phase 5: distribution.** Session file, `.deb` and `.rpm` packages, tests of install, upgrade and
removal in VMs alongside other desktops.

### Measurements

Record at the end of every phase: PSS of each process, idle CPU, redraws while idle (target: none), and
launch time. Initial shell-plus-compositor target is the brief's 300-500 MB. For rough comparison,
`gnome-shell` showed 160 MiB PSS during this survey, with part of the system swapped out, so its true
footprint may be higher.

### Testing

Unit tests for `winux-wm`, `winux-config` and `winux-apps`; protocol tests with Smithay's `wlcs`
harness once windows work; nested smoke tests with real applications.

## 6. Open decisions

1. Is this for daily use by the author, or for others to install?
2. Project license.
3. Approval of the Mesa upgrade needed for Phase 1b.
