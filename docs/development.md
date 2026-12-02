# Development

See [ARCHITECTURE.md](../ARCHITECTURE.md) for the design and invariants, and [SCOPE.md](../SCOPE.md) for the roadmap.

## Development shell

With Nix, enter a shell containing the Rust toolchain, `clippy`, `rustfmt`, Wayland/PAM libraries, and the headless test stand tools (`sway`, `niri`, `grim`, `imagemagick`, `jq`, `wlrctl`, `wtype`, `wl-clipboard`, `dbus`):

```sh
nix develop
```

## Checks and tests

Run format, lints, unit tests, and the full headless stand suite:

```sh
nix develop -c tests/all.sh
```

Run individual stand scripts by name (matching filenames in `tests/stand/`):

```sh
nix develop -c tests/all.sh bar control launcher
```

Run only Rust checks without the stand:

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

Check Nix modules:

```sh
nix flake check
```

## How the stand works

`tests/stand.sh` launches an isolated D-Bus bus, a headless `sway` compositor, and a nested `niri` instance inside a temporary `XDG_RUNTIME_DIR`.

- Rendering is pinned to the integrated GPU through Mesa (`WLR_RENDER_DRM_DEVICE=/dev/dri/renderD128` and Mesa's EGL vendor JSON) so it never touches your live desktop or wakes a suspended discrete NVIDIA GPU.
- Every process spawned by a stand run is tracked and terminated on exit.
- `tests/stand.sh` also checks `/proc/$PID/maps` and `/proc/$PID/fd` to verify the shell never loads NVIDIA libraries.

## Documentation screenshots

Screenshots in `docs/pictures/` are captured on the headless stand using the default dark Material theme and peach accent. Regenerate them with:

```sh
nix develop -c docs/shots.sh
```
