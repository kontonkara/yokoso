# yokoso

A desktop shell for Wayland, written in Rust and drawn directly on the GPU without a toolkit. Built for **niri**.

> **Status:** Pre-1.0 (`0.3.0`). Daily-drivable on niri: bar, control center, launcher, notifications, OSD, wallpaper, clipboard history, screenshots/recording, idle management, lock screen, polkit agent, greeter, and settings window. Configuration and IPC may still evolve before `1.0`.

![yokoso desktop](docs/pictures/desktop.png)

## Install

```nix
# flake.nix
inputs.yokoso.url = "github:kontonkara/yokoso";
```

```nix
# Home Manager
imports = [ inputs.yokoso.homeManagerModules.default ];
programs.yokoso.enable = true;
```

```sh
# Or build from source
cargo build --release
```

## Documentation

- [Installation](docs/install.md) — Nix flake, Home Manager, NixOS greeter/PAM, other distros, systemd, and niri setup
- [Usage](docs/usage.md) — Bar modules, control center, launcher, notifications, OSD, lock screen, greeter, and settings
- [Configuration](docs/config.md) — Every config key, defaults, and examples
- [Commands & IPC](docs/commands.md) — CLI subcommands and `yokoso msg`
- [Development](docs/development.md) — Dev shell, tests, headless stand, and screenshots
- [Changelog](CHANGELOG.md) — Release history
- [Architecture](ARCHITECTURE.md) & [Scope](SCOPE.md)

## License

MIT
