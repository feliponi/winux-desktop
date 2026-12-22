# Phase 1 Nested Proof of Concept Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** A Winux compositor that runs in a window on the current desktop, manages Wayland and X11 applications, and hosts an Iced taskbar whose cost has been measured.

**Architecture:** `winux-wm` holds pure window-management logic. `winux-compositor` adapts it to Smithay using the winit backend. `spikes/taskbar` is throwaway code that decides the shell toolkit.

**Tech Stack:** Rust 1.93.1, Smithay (git), Iced 0.14, iced_exwlshell 0.21.4.

**Spec:** `docs/phase-0-architecture.md`

## Global Constraints

- Smithay is pinned to rev `907cdaa774f9d7d62a2767a4de98bd4c6780df12`, `default-features = false`. Never enable `backend_gbm`, `backend_drm`, `backend_udev` or `renderer_pixman` in this phase: their headers are not installed.
- Install no package beyond the approved nested set. Do not touch GDM, session files or system configuration.
- `winux-wm` has no Smithay dependency.
- English for code, comments and docs. No code copied from niri or cosmic-comp. Smithay's `smallvil` and `anvil` (MIT) may be adapted, with attribution in `NOTICE`.
- No redraw while nothing changes.
- Every commit passes `scripts/check.sh`.
- Out of scope: server-drawn title bars, snap layouts, Alt+Tab UI (later phases); hardware backend (Phase 1b).

## Review Focus

1. An application crashes while its window is being dragged or resized: the grab ends and the compositor keeps running. (Task 3)
2. The focused window closes: focus moves to the most recently used visible window. (Task 2)
3. The compositor window shrinks: every window keeps a reachable part on screen, and maximized windows refit. (Task 2)
4. A window is resized past its minimum from the top or left: it stops, and the opposite edge does not move. (Task 2)
5. Xwayland is missing or dies: Wayland applications keep working and the log says so. (Task 6)

## File Structure

```
Cargo.toml  rust-toolchain.toml  .gitignore  NOTICE  LICENSE  README.md
.cargo/config.toml              mold linker
.github/workflows/ci.yml        runs scripts/check.sh
scripts/check.sh                fmt, clippy, tests
scripts/smoke.sh                nested tests with real applications
scripts/measure.sh              PSS and idle CPU of given PIDs
crates/winux-wm/src/            lib.rs, geometry.rs, stack.rs, resize.rs
crates/winux-compositor/src/    main.rs, state.rs, winit.rs, render.rs, input.rs, keybindings.rs,
                                xwayland.rs, grabs/{mod,move_grab,resize_grab}.rs,
                                handlers/{mod,compositor,xdg_shell,layer_shell,scale}.rs
spikes/taskbar/                 separate workspace, throwaway
docs/phase-1-results.md
```

---

### Task 1: Workspace and a compositor that shows an application

**Files:** Create the root files, `scripts/check.sh`, `scripts/smoke.sh`, CI, and the compositor's `main.rs`, `state.rs`, `winit.rs`, `input.rs`, `handlers/`.

**Interfaces:**
- Produces: `struct Winux` (state type, holding `space: Space<Window>`, `seat`, `display_handle`, `loop_handle: LoopHandle<'static, Winux>`).
- Produces: CLI `winux-compositor [--command <program>] [--exit-after <seconds>] [--scale <f64>] [--no-xwayland]`.
- Produces: log lines `window mapped app_id=<id>` and `window closed app_id=<id>` on stderr. Smoke tests depend on this exact text.

- [ ] **Step 1:** Confirm prerequisites: `rustc -V` prints 1.93.1; `pkg-config --modversion wayland-server xkbcommon egl` prints three versions.
- [ ] **Step 2:** `git init -b main`. Create the workspace with `resolver = "3"`, edition 2024, `rust-version = "1.93"`, license `GPL-3.0-or-later`. Dev profile: `opt-level = 0`, `debug = "line-tables-only"`, and `[profile.dev.package."*"] opt-level = 2`.
- [ ] **Step 3:** Write `scripts/check.sh`: `cargo fmt --check`, then `cargo clippy --workspace --all-targets -- -D warnings`, then `cargo test --workspace`.
- [ ] **Step 4:** Write `scripts/smoke.sh`. Each case is a function that starts its own compositor with `--exit-after 8` and its own log file. Cases run in parallel; the script prints PASS or FAIL per case and exits nonzero on any failure. First cases, each asserting `window mapped app_id=` and exit status 0:

```
case_foot       --command foot        expects app_id=foot
case_alacritty  --command alacritty   expects app_id=Alacritty
```

- [ ] **Step 5:** Run `scripts/smoke.sh`. Expected: both FAIL, binary missing.
- [ ] **Step 6:** Adapt `smallvil` to `Winux` with Smithay features `backend_winit`, `wayland_frontend`, `desktop`. Set `WAYLAND_DISPLAY` only on spawned children, through `Command::env`, not on the compositor process. Advertise dmabuf through the winit backend's renderer so GPU clients avoid copies.
- [ ] **Step 7:** Run `scripts/smoke.sh` and `scripts/check.sh`. Expected: all PASS.
- [ ] **Step 8:** Commit: `feat: nested compositor running Wayland applications`.

### Task 2: Window-management logic

**Files:** Create `crates/winux-wm/`; tests live beside each module.

**Interfaces — produces:**

```rust
pub struct Rect { pub x: i32, pub y: i32, pub w: i32, pub h: i32 }
pub struct WindowId(pub u64);
pub struct Edges { pub left: bool, pub right: bool, pub top: bool, pub bottom: bool }

pub fn resize(start: Rect, edges: Edges, delta: (i32, i32), min: (i32, i32), max: Option<(i32, i32)>) -> Rect;

impl WindowStack {
    pub fn new(work_area: Rect) -> Self;
    pub fn add(&mut self, id: WindowId, size: (i32, i32)) -> Rect; // cascades by 32 px, takes focus
    pub fn remove(&mut self, id: WindowId);
    pub fn focus(&mut self, id: WindowId);                         // raises, unminimizes
    pub fn focused(&self) -> Option<WindowId>;
    pub fn visible(&self) -> Vec<WindowId>;                        // bottom to top
    pub fn geometry(&self, id: WindowId) -> Option<Rect>;
    pub fn set_geometry(&mut self, id: WindowId, rect: Rect);
    pub fn is_maximized(&self, id: WindowId) -> bool;
    pub fn toggle_maximize(&mut self, id: WindowId) -> Option<Rect>;
    pub fn minimize(&mut self, id: WindowId);
    pub fn unminimize_last(&mut self) -> Option<WindowId>;
    pub fn focus_next(&mut self) -> Option<WindowId>;
    pub fn set_work_area(&mut self, area: Rect) -> Vec<(WindowId, Rect)>; // only windows that changed
}
```

- [ ] **Step 1:** Write failing tests. Work area is `(0,0,1280,752)` unless stated.

```
resize_right_bottom:            (100,100,400,300) right+bottom by (50,20)              -> (100,100,450,320)
resize_left_stops_at_min:       (100,100,400,300) left by (500,0), min (200,100)       -> (300,100,200,300)
resize_top_stops_at_min:        (100,100,400,300) top by (0,500), min (200,100)        -> (100,300,400,100)
resize_respects_max:            (0,0,400,300) right by (900,0), max (600,600)          -> (0,0,600,300)
second_window_cascades:         second add is offset (32,32) from the first
add_larger_than_work_area:      add (3000,2000)                                        -> clamped to (0,0,1280,752)
close_focused_refocuses_mru:    add 1,2,3; focus 1; remove 1                           -> focused 3
close_skips_minimized:          add 1,2,3; minimize 2; remove 3                        -> focused 1
maximize_round_trip:            toggle twice restores the original rect
minimize_hides_and_refocuses:   add 1,2; minimize 2 -> visible [1], focused 1
unminimize_last_is_lifo:        minimize 1 then 2 -> returns 2, then 1, then None
shrink_refits_maximized:        maximized window, area becomes (0,0,800,552)           -> (0,0,800,552)
shrink_keeps_window_reachable:  window at x=1200, area width 800 -> x <= 800-64, y within 0..=area.h-32
unknown_id_is_ignored:          every method on an unknown id leaves the state unchanged, no panic
```

- [ ] **Step 2:** `cargo test -p winux-wm`. Expected: fails to compile, items undefined.
- [ ] **Step 3:** Implement. Keep one `Vec` in most-recently-used order; stacking order is that order reversed.
- [ ] **Step 4:** `cargo test -p winux-wm`. Expected: 14 passed.
- [ ] **Step 5:** Commit: `feat(wm): window stack, focus and resize logic`.

### Task 3: Interactive window management

**Files:** Create `keybindings.rs`, `grabs/`. Modify `state.rs`, `input.rs`, `handlers/xdg_shell.rs`, `scripts/smoke.sh`.

**Interfaces:**
- Consumes: `WindowStack`, `resize`.
- Produces: `Winux::sync_layout(&mut self)`, the only function that applies `WindowStack` to `Space`; `enum Action { Close, ToggleMaximize, Minimize, Unminimize, FocusNext, Quit }`; `fn action_for(mods: Mods, key: Keysym) -> Option<Action>`, where `struct Mods { alt: bool, shift: bool, ctrl: bool, logo: bool }`.

The host desktop captures Super, so nested bindings use Alt+Shift.

| Keys | Action | Keys | Action |
|---|---|---|---|
| Alt+Shift+Q | Close | Alt+Shift+U | Unminimize |
| Alt+Shift+M | ToggleMaximize | Alt+Shift+J | FocusNext |
| Alt+Shift+N | Minimize | Alt+Shift+E | Quit |

Alt+left drag moves; Alt+right drag resizes from the nearest corner.

- [ ] **Step 1:** Failing unit tests in `keybindings.rs`: each row maps to its action; the same keys without Alt, and with Ctrl added, map to `None`.
- [ ] **Step 2:** Add smoke case `case_client_killed`: start foot, `kill -9` it after 3 s, assert `window closed app_id=foot` and compositor exit status 0.
- [ ] **Step 3:** Run both. Expected: FAIL.
- [ ] **Step 4:** Implement actions, title-bar and Alt-drag grabs, and client requests for maximize, minimize, move and resize. Dragging a maximized window restores it under the pointer. On each motion a grab checks that its window is alive, and unsets itself if not.
- [ ] **Step 5:** Run `scripts/check.sh` and `scripts/smoke.sh`. Expected: PASS.
- [ ] **Step 6:** Manual check with foot and Alacritty open: move, resize from all corners, maximize, minimize, restore, close; `kill -9` a client mid-drag. Record results in `docs/phase-1-results.md`.
- [ ] **Step 7:** Commit: `feat: move, resize, maximize, minimize and close windows`.

### Task 4: Idle rendering and fractional scale

**Files:** Create `render.rs`, `handlers/scale.rs`. Modify `winit.rs`, `scripts/smoke.sh`.

**Interfaces — produces:** `Winux::queue_redraw(&mut self)`; log line `frames=<n>` at exit, counting submitted frames.

- [ ] **Step 1:** Add smoke cases. `case_idle`: no client, assert `frames` is at most 10 over 8 s. `case_scale`: `--scale 1.5` with foot, assert it maps and the log contains `preferred_scale=1.5`.
- [ ] **Step 2:** Run. Expected: `case_idle` FAILS, because the smallvil loop redraws continuously.
- [ ] **Step 3:** Request a host redraw only from `queue_redraw`, called on surface commit, input that changes the scene, layout change and host resize. Submit only the damage returned by `OutputDamageTracker`, using the buffer age. Send frame callbacks after each submit; a client that commits without damage must still get its callback.
- [ ] **Step 4:** Add `wp_fractional_scale_v1` and `wp_viewporter`; the output uses `Scale::Fractional`.
- [ ] **Step 5:** Run smoke and check. Expected: PASS. Manually confirm smooth typing and scrolling in foot, and sharp text at 1.5.
- [ ] **Step 6:** Commit: `feat: redraw on demand and fractional scaling`.

### Task 5: Layer shell

**Files:** Create `handlers/layer_shell.rs`. Modify `render.rs`, `input.rs`, `state.rs`.

**Interfaces:**
- Consumes: `WindowStack::set_work_area`.
- Produces: `wlr-layer-shell` with popups; `Winux::update_work_area(&mut self)`, which logs `work_area=<x>,<y>,<w>,<h>` whenever it changes.

- [ ] **Step 1:** Build the pinned binding's `workspace_bar` example (rev `2d3b45fc971244b97ac6e971a2399f26320042ed`, exclusive zone 30 at the top) in the target directory, not the repository. Add `case_layer`: run it, assert a logged work area whose `y` is 30.
- [ ] **Step 2:** Run. Expected: FAIL.
- [ ] **Step 3:** Implement with `layer_map_for_output`. Draw order: background, bottom, windows, top, overlay. Honour keyboard interactivity. Implement popup grabs, so a click outside dismisses a popup (`smallvil` leaves this undone).
- [ ] **Step 4:** Run smoke and check. Expected: PASS. Manually confirm that maximized windows stop at the bar.
- [ ] **Step 5:** Commit: `feat: layer-shell surfaces and work area`.

### Task 6: XWayland

**Files:** Create `xwayland.rs`. Modify `state.rs`, `handlers/`, `grabs/`, `scripts/smoke.sh`.

**Interfaces — produces:** log lines `xwayland ready display=:<n>` and `xwayland unavailable: <reason>`; `DISPLAY` set on children spawned after readiness.

- [ ] **Step 1:** Add smoke cases. `case_x11`: `env -u WAYLAND_DISPLAY alacritty` with `DISPLAY` set, assert it maps. `case_x11_missing`: start the compositor with a `PATH` lacking Xwayland, assert `xwayland unavailable` and that foot maps. `case_x11_dies`: kill the Xwayland child that this compositor started (match by parent PID, never by name, since the host desktop runs its own), assert foot stays mapped and exit status is 0.
- [ ] **Step 2:** Run. Expected: FAIL.
- [ ] **Step 3:** Enable Smithay's `xwayland` feature. Implement `XwmHandler`, `XWaylandShellHandler` and clipboard transfer in both directions, using `anvil/src/shell/x11.rs` as reference but replacing its `expect` on spawn with the logged fallback. Managed X11 windows join `WindowStack`; override-redirect windows (menus, tooltips) do not.
- [ ] **Step 4:** Run smoke and check. Expected: PASS. Manually check menus and copy/paste between an X11 and a Wayland application.
- [ ] **Step 5:** Commit: `feat: XWayland support`.

### Task 7: Iced taskbar spike and toolkit decision

**Files:** Create `spikes/taskbar/`, `scripts/measure.sh`.

Throwaway: no unit tests, and no code moves to the product without a new design.

- [ ] **Step 1:** Write `scripts/measure.sh <pid>...`: 5 s settle, then 20 s of sampling; prints PSS plus swapped PSS in MiB, and average CPU percent.
- [ ] **Step 2:** Build a 48 px bottom taskbar: centered Start button, five icons, a clock updating once a minute, and a 640x720 Start popup with a search field and a 6x3 icon grid. Cargo features `cpu` (tiny-skia) and `gpu` (wgpu).
- [ ] **Step 3:** In release builds at scale 1.5, one renderer at a time, three runs each, record: PSS closed and open, idle CPU, and popup opening latency (click to first popup frame, median of 10).
- [ ] **Step 4:** Check by hand: click outside dismisses, typing in search works, text is sharp, reopening 20 times does not grow memory by more than 5 MiB.
- [ ] **Step 5:** Decide by this rule. Iced passes if some renderer gives PSS at most 120 MiB with the popup open, idle CPU at most 0.5%, latency at most 100 ms, and every check in Step 4. Prefer `cpu` if both pass. If neither passes, stop and present the numbers with the GTK4 alternative.
- [ ] **Step 6:** Commit: `spike: measure Iced taskbar under both renderers`.

### Task 8: Close the phase

- [ ] **Step 1:** Run every smoke case and `scripts/check.sh`; paste the output into `docs/phase-1-results.md`.
- [ ] **Step 2:** Test Firefox, one GTK and one Qt application if installed; note anything unavailable as untested.
- [ ] **Step 3:** Record compositor PSS and idle CPU, clean and incremental build times, known defects, and the toolkit decision. Update risks in the architecture document. Write `README.md` with build, run and key bindings.
- [ ] **Step 4:** Commit: `docs: record Phase 1 results`. Request approval before Phase 1b.
