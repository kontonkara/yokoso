# Commands and IPC

## CLI subcommands

| Command | Description |
| --- | --- |
| `yokoso` / `yokoso shell [--window]` | Start the desktop shell. `--window` runs the bar in a regular window for testing. |
| `yokoso settings [page\|key]` | Open or raise the settings window at a page (`look`, `bar`, `wallpaper`, `launcher`, `control`, `notifications`, `osd`, `clipboard`, `screenshots`, `lock`, `session`, `greeter`, `about`) or a specific key (e.g. `bar.height`). |
| `yokoso validate [file]` | Validate `config.toml` and `overrides.toml`, or a single TOML file. |
| `yokoso doctor [--json]` | Run environment diagnostics (config, niri IPC and rules include, iGPU/Mesa setup, PipeWire, system D-Bus services, polkit, PAM, recorders, and optional helpers). |
| `yokoso launcher [toggle\|open\|close] [text]` | Toggle, open (optionally pre-filled with `text`), or close the launcher. |
| `yokoso control [toggle\|open\|close] [page]` | Toggle, open (optionally at `wifi`, `bluetooth`, `sound`, `power`, `night`, or `displays`), or close the control center. |
| `yokoso session [toggle\|open\|close]` | Toggle, open, or close the session menu. |
| `yokoso lock` | Lock the session until unlocked via PAM. If already locked by yokoso, exits cleanly. |
| `yokoso greeter` | Run the `greetd` login screen. |
| `yokoso shot area\|screen\|window [seconds]` | Take a screenshot via niri, optionally after a delay. |
| `yokoso shot record [screen\|area]\|stop\|folder` | Start/stop screen or area recording (using `[shot.record]` hardware settings or `shot.recorder`), or open the screenshots folder. |
| `yokoso dmenu [options]` | Read choices from stdin and print the selected line to stdout. Options: `-p`/`--prompt`, `--password`, `--index`, `--only-match`, `--select <line>`. |
| `yokoso notify [options] <summary> [body]` | Send a desktop notification directly to the running yokoso shell (`-u`/`--urgency low\|normal\|critical`, `-a`/`--app <name>`, `-i`/`--icon <name>`, `-t`/`--timeout <ms>`, `--transient`). |
| `yokoso apps [query]` | List installed desktop applications, or rank matches for `query`. |
| `yokoso launch <id[/action]> [typed]` | Launch an application (or desktop action) in its own systemd scope. |
| `yokoso probe [--window\|--lock\|--clipboard] [--idle SECONDS]` | Diagnostic surface for GPU, scale, lock protocol, clipboard, and idle testing. |
| `yokoso demo [--layer]` | Interactive showcase of all `yokoso-ui` elements. |
| `yokoso msg [--settings\|--greeter\|--lock] <command> [args…]` | Send an IPC command to a running yokoso process. |

## IPC (`yokoso msg`)

The shell listens on `$XDG_RUNTIME_DIR/yokoso-<WAYLAND_DISPLAY>.sock` (one JSON request per line, one JSON response per line).

### General

- `yokoso msg ping` — returns `"pong"`.
- `yokoso msg stats` — returns wakeups, frame count, last frame time in ms, and partial-damage count.
- `yokoso msg dump` — returns full JSON state of the running shell (useful for bug reports).
- `yokoso msg reload` — reload `config.toml` and `overrides.toml` immediately.
- `yokoso msg bar [show|hide|toggle]` — show, hide, or toggle the bar.
- `yokoso msg palette` — returns the active Material 3 palette JSON (also exported to `$XDG_STATE_HOME/yokoso/palette.{json,css}`).
- `yokoso msg settings [page]` — open the settings window.
- `yokoso msg lock` — spawn `yokoso lock`.

### Notifications and OSD

- `yokoso msg notifications quiet [on|off|toggle|<minutes>]` — control quiet mode (Do Not Disturb), or enable it for up to 720 minutes.
- `yokoso msg notifications clear [app]` — clear all notification history, or only entries from `app`.
- `yokoso msg notifications invoke <id> [action]` — invoke a notification action.
- `yokoso msg notifications reply <id> <text>` — send an inline reply to a notification.
- `yokoso msg osd try` — trigger a sample OSD pill.

### Launcher, Control center, Night light, Idle

- `yokoso msg launcher [toggle|open|close] [text]` — same as `yokoso launcher`.
- `yokoso msg control [toggle|open|close] [page]` — same as `yokoso control`.
- `yokoso msg control wifi …` / `bluetooth …` / `sound …` / `power …` — query or operate control center subsystems.
- `yokoso msg night [state|on|off|toggle|try|temperature <kelvin>]` — inspect or adjust night light.
- `yokoso msg idle [awake [on|off|toggle]]` — inspect idle state or toggle Keep awake.
- `yokoso msg game [state|on|off|toggle]` — inspect or toggle game mode (disables blur/animations, silences toasts, keeps awake per `[game]`).

### Session, Wallpaper, Screenshots, Clipboard

- `yokoso msg session [toggle|open|close|lock|logout|suspend|hibernate|reboot|poweroff [--yes]]` — control the session menu or run an action directly (`logout`, `reboot`, and `poweroff` require `--yes`).
- `yokoso msg wallpaper` / `yokoso msg wallpaper backdrop` — inspect current wallpaper / backdrop state.
- `yokoso msg wallpaper next` — advance to the next wallpaper in the configured folder.
- `yokoso msg wallpaper set <path>` — write `wallpaper.path` into `overrides.toml` and apply it.
- `yokoso msg shot area|screen|window [seconds]` / `record` / `stop` / `folder` — same as `yokoso shot`.
- `yokoso msg clipboard [list|clear|pause [on|off|toggle]|copy <n>]` — inspect or manage clipboard history (`1` is the newest entry).

### Targeting other processes

Pass `--settings`, `--greeter`, or `--lock` after `yokoso msg` to talk to those separate processes:

```sh
yokoso msg --lock ping
yokoso msg --greeter dump
yokoso msg --settings ping
```

## Logging

yokoso logs to stderr (or the systemd journal) using `tracing`. Control verbosity with `YOKOSO_LOG` (same syntax as `RUST_LOG`, default `info`):

```sh
YOKOSO_LOG=debug yokoso shell --window
```
