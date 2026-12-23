# Phase 3 results, part A

Measured on 2026-12-23 under WSL 2 (WSLg) on Windows 11, Ubuntu 26.04.1, 12 processor threads, NVIDIA
RTX 3060. Everything here ran with fake services: WSL has no battery, Wi-Fi or Bluetooth. **What this
means on real hardware is open**, see [the list for the MacBook](#to-check-on-the-macbook).

## Limits

One screen of 1280x800, scale 1, one terminal, no Xwayland, release builds, one run each, with all fake
services running. Memory is PSS; graphics memory is not included. CPU is the average of 20 s.

| | Limit | Software rendering | GPU (D3D12) |
|---|---|---|---|
| Compositor and interface | 300 MiB | 173 MiB | 169 MiB |
| CPU, idle | 0.5% | 0.0% | 0.1% |
| Start menu opening | 100 ms | 37 ms | 35 ms |
| Quick settings, network, Bluetooth, sound, notifications opening | 100 ms | 27-34 ms | 17-33 ms |

`winux-settings` takes 139 MiB while it is open (software rendering), and nothing when it is closed.

## If services crash

`case_services_crash` kills UPower, NetworkManager, BlueZ, logind and the sound server at once, with the
network panel open. The panel closes, the symbols disappear, the window gets the keyboard back, and
everything returns when the services do. If the interface itself crashes, see
[Phase 2](phase-2-results.md#if-the-interface-crashes); it then forgets the notifications.

## Independent review

A reviewer who had not taken part read the whole change. The code confirmed all 17 findings, and they are
fixed. The serious ones:

- More than 64 signals at once, as a Wi-Fi scan can cause, froze battery, brightness, network and
  Bluetooth for good.
- One notification with a huge text stopped the same thread for minutes. A flood of them could end the
  interface or fill its memory.
- A password being typed for one network could be sent to another whose connection had just failed.
- An open access point with the name of a secured one could take its place. Now the secured one is shown.
- Settings with a wrong password stayed if the user gave up before the failure.
- Banners covered open panels and took their clicks.
- One refused change of the brightness removed its control for up to a minute.
- Two programs saving settings at the same time could undo each other's change.

These have tests, except the memory limits and the access point with a borrowed name. Fixed without a test of their own: the scan when the network
page opens, the picture check away from the window's thread, late pictures of notifications, the height
of quick settings, and repairing a wallpaper that failed. Not from the review: Escape now also closes the
small menus of the taskbar.

## To check on the MacBook

First the open points of [Phase 2](phase-2-results.md#still-to-do-on-the-macbook). They matter most: a
defect there may explain others here. Then `scripts/run.sh` in the GNOME session. The controls are real.

**State on 2026-12-23**, in Winux nested in GNOME. *Log* means that the log of the session shows it, *seen* that
the user reported it.

| Item | Result |
|---|---|
| 1 | Passed, some cases only when run one at a time |
| 2 | Percentage right (seen). Pulling the cable: **not checked** |
| 3 | **Not checked** |
| 4 | Volume and another output work (log), also a Bluetooth headset. Mute works (seen) |
| 5 | **Not checked** |
| 6 | Connected headset works (log). Turning Bluetooth off and on works (seen) |
| 7 | Firefox, GIMP, LibreOffice, VS Code and Nautilus open inside Winux (log), and a notification arrives (seen). Chrome opened in GNOME, where it was already running, a known gap. Saved passwords and the speed of file dialogs: **not checked** |
| 8 | **Not checked** |
| 9 | On an external monitor at scale 1.5, without Xwayland: compositor 34.3 MiB, interface 44.6 MiB, together 79 MiB; idle CPU 0.25% and 0.05%. At 2560x1600: **not measured** |

1. All of `scripts/smoke.sh` (68 cases). It uses fake services only.
2. Battery: the same percentage as in GNOME; pulling the cable changes the symbol.
3. Brightness: the slider in quick settings changes the screen, and GNOME's keys move the slider.
4. Sound: volume, mute, and another device, with PipeWire.
5. Wi-Fi: the list, turning it off and on, a wrong and a right password on a network that is not saved.
6. Bluetooth: connect a paired device. Turn it off in GNOME and on in Winux (`/dev/rfkill`).
7. Programs on the message bus of the session: a browser still knows its saved passwords, file dialogs
   open without delay, Nautilus opens inside Winux, and a notification arrives.
   If another notification program such as dunst is installed, check that it does not take over.
8. A VPN, if there is one: the Wi-Fi symbol stays right, and Disconnect ends the Wi-Fi, not the VPN.
9. The table above, at 2560x1600 with scale 1.5.
