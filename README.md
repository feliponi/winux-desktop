# Winux Desktop

**A lightweight, Windows 11-inspired desktop environment for Linux, built with Rust.**

Winux aims to bring a familiar, modern desktop experience to Linux without the overhead of a full desktop environment.

Designed to run alongside existing desktop environments, Winux is an independent project, not a Linux distribution.

<img width="1281" height="794" alt="image" src="https://github.com/user-attachments/assets/5b8bd5a4-4467-4dc6-9d72-a89a54ff0422" />

## Project Status

<code>Early development · Proof of concept</code>

The core compositor and window management are working. The desktop shell is under active development, with the taskbar, Start menu, quick settings, notifications and a settings application implemented. The controls for battery, brightness, Wi-Fi and Bluetooth have only been tested with simulated devices so far.

Winux currently runs as a nested Wayland session, allowing development and testing without replacing the host desktop.

## Technology

- **Rust** - Core implementation
- **Wayland / Smithay** - Display server and compositor
- **Iced / wgpu** - Desktop shell and GPU rendering
- **XWayland** - Compatibility with legacy X11 applications

## Getting Started

### Requirements

Currently tested on Ubuntu 26.04 with Rust installed through [rustup](https://rustup.rs).

```bash
sudo apt install cmake pkg-config libwayland-dev libxkbcommon-dev libgbm-dev libseat-dev libinput-dev libudev-dev \
  libegl-dev libgles-dev libpulse-dev mold xwayland foot
```

### Build

```bash
cargo build --release
```

### Run

```bash
cargo run --release -- --command foot
```

This launches Winux inside a window on your existing desktop. Your current desktop configuration remains untouched.

## Development

Run the project checks:

```bash
scripts/check.sh
```

Run graphical session tests, invisibly (needs `weston`):

```bash
scripts/smoke.sh
```

See [docs/STATUS.md](docs/STATUS.md) for the current development status, setup instructions, known limitations, and next steps.

<img width="1278" height="789" alt="image" src="https://github.com/user-attachments/assets/4e808e1b-bc2f-4652-adc7-636feb2a52d3" />

## Roadmap

- [x] Core Wayland compositor
- [x] Window management
- [x] Application discovery and launching
- [x] Initial desktop shell
- [x] Taskbar foundation
- [x] Start menu
- [x] Window switcher
- [x] Multi-monitor support (simulated screens; real monitors not tested yet)
- [x] Notifications
- [x] Settings application
- [x] Quick settings: sound, brightness, battery, Wi-Fi, Bluetooth (simulated devices; real hardware not tested yet)
- [ ] Performance optimization and hardware validation
- [ ] Independent desktop session and distribution packaging
- [ ] Lock screen and screen sharing
- [ ] A few desktop widgets: weather, processor and memory
- [ ] [Winux AI](docs/winux-ai.md): interact with the desktop in natural language through native, local-first AI agents (planned)

## Contributing

Winux is an evolving open-source project. Contributions, ideas, testing, and feedback are welcome.

Please check the project documentation before submitting changes.

## Support the project

If you like Winux and want to help it grow, you can [support it on Ko-fi](https://ko-fi.com/feliponi/goal?g=1).

## License

[GPL-3.0-or-later](LICENSE)

---

*Winux is an independent open-source project inspired by the Windows 11 user experience. It is not affiliated with or endorsed by Microsoft.*
