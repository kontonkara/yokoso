# Installation

yokoso targets Wayland compositors with layer-shell support, with **niri** as the primary compositor.

## Nix flake

Add yokoso to your flake inputs:

```nix
{
  inputs.yokoso.url = "github:kontonkara/yokoso";
}
```

### Home Manager

The Home Manager module installs `yokoso` and generates `$XDG_CONFIG_HOME/yokoso/config.toml` from `settings`:

```nix
{ inputs, ... }:
{
  imports = [ inputs.yokoso.homeManagerModules.default ];

  programs.yokoso = {
    enable = true;
    settings = {
      bar.position = "top";
      look.palette = "auto";
    };
  };
}
```

Changes made inside `yokoso settings` are written to `overrides.toml` beside `config.toml` and never conflict with Home Manager. Its **Export & About** page shows a live Nix or TOML preview and copies your overrides with one click.

### NixOS (PAM lock screen and greetd greeter)

The NixOS module creates the `yokoso` PAM service required by `yokoso lock` and optionally configures `greetd` to run `yokoso greeter` inside `cage` (with `agreety` as a fallback and automatic integrated-GPU selection on hybrid laptops):

```nix
{ inputs, ... }:
{
  imports = [ inputs.yokoso.nixosModules.default ];

  services.yokoso = {
    enable = true;
    greeter = {
      enable = true;
      settings = {
        greeter.session = "niri";
        greeter.scale = 1.0;
        look.theme = "dark";
      };
      # Optional: link a Stylix base16 palette, per-user avatars, and backdrops.
      # paletteFile = ...;
      # avatars.alice = ./alice.png;
      # backgrounds.alice = ./wallpaper.jpg;
      # extraEnvironment = {
      #   XCURSOR_THEME = "Bibata-Modern-Classic";
      #   XCURSOR_SIZE = "24";
      # };
    };
  };
}
```

Keyboard layout settings from `services.xserver.xkb` are forwarded automatically to the greeter environment.

## Building from source (other distributions)

### Build dependencies

- Rust toolchain `1.88` or newer
- `pkg-config`
- Development headers for `wayland`, `libxkbcommon`, and `linux-pam`

At runtime, EGL and GLES 3 are loaded dynamically through `libglvnd` / Mesa. Optional runtime helpers: `wpctl` and `pw-dump` (PipeWire audio), `pw-play` (UI feedback sounds), `wf-recorder` or `gpu-screen-recorder` (screen recording), `qalc` (advanced calculator), `ddcutil` (external monitor brightness), and `wtype` (direct paste from clipboard/emoji).

### Build and install

```sh
cargo build --release
install -Dm755 target/release/yokoso /usr/local/bin/yokoso
```

To use `yokoso lock` outside NixOS, ensure `/etc/pam.d/yokoso` exists (or set `lock.pam_service` in [config.md](config.md); if `/etc/pam.d/yokoso` is missing, yokoso falls back to `login`).

For `yokoso greeter` under `greetd` without NixOS, see [dist/README.md](../dist/README.md).

## Running with systemd

The package installs `dist/yokoso.service` and `dist/yokoso-fallback.service` as user units bound to `graphical-session.target`:

```sh
systemctl --user enable --now yokoso.service
```

If `yokoso shell` fails three times within a minute, systemd stops restarting it and invokes `yokoso-fallback.service`, which runs `$XDG_CONFIG_HOME/yokoso/fallback` if that executable exists (requires systemd 254 or newer).

## niri integration

yokoso writes window and layer rules it needs (floating the settings window, placing the overview wallpaper backdrop, and `xray false` on the bar, panels, launcher, toasts, OSD, and settings window when `look.real_blur = true`) to `~/.local/state/yokoso/niri.kdl`. Include it from your niri `config.kdl`:

```kdl
include optional=true "~/.local/state/yokoso/niri.kdl"
```

When using compositor background blur (`[look]` `blur` / `bar_blur` / `toast_blur` / `settings_blur`), blur radius and passes are controlled by niri's global `blur { ... }` block (for lightweight integrated GPUs, `passes 1; offset 2.5; noise 0.0; saturation 1.2;` keeps glass crisp and cheap).

Recommended niri keybindings:

```kdl
binds {
    Mod+D { spawn "yokoso" "launcher" "toggle"; }
    Mod+V { spawn "yokoso" "launcher" "open" "/clip "; }
    Mod+N { spawn "yokoso" "control" "toggle"; }
    Mod+Escape { spawn "yokoso" "session" "toggle"; }
    Mod+L { spawn "yokoso" "lock"; }
    Print { spawn "yokoso" "shot" "area"; }
}
```

Apps launched by yokoso, clicked tray items, and notification actions receive `xdg_activation_v1` tokens so niri focuses or raises them automatically.
