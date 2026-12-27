# Usage

## The bar

The bar sits on any edge of your screen (`bar.position` as `top`, `bottom`, `left`, or `right`; `bar.look` as `whole`, `islands`, or `capsules`, with optional `bar.auto_hide` and `bar.auto_hide_mode` as `always`, `fullscreen`, or `occupied`) and renders the modules configured in `bar.left`, `bar.center`, and `bar.right`.

| Module | Click / Wheel / Middle-click |
| --- | --- |
| `launcher` | Click toggles the launcher. |
| `workspaces` | Shows niri workspaces and window columns (or app icons with `bar.workspaces.apps = true`). Click switches workspace; scroll wheel cycles workspaces. |
| `media` | Shows current MPRIS track. Click opens the media player popup (cover art, seek slider, player switcher, shuffle/repeat); right-click toggles play/pause; middle-click skips to the next track; scroll wheel switches previous/next track. |
| `clock` | Click opens the calendar popup (with local `.ics` events via `bar.clock.calendars` and a built-in Pomodoro/countdown timer); scroll wheel changes months. |
| `weather` | Optional local weather icon and temperature powered by Open-Meteo (disk-cached, zero network when omitted from the bar). Click opens conditions and a 4-day forecast popup. |
| `privacy` | Appears in red when microphone, camera, or screen sharing is active. Click mutes/unmutes microphone (dimmed when muted) or stops PipeWire screen casts; scroll adjusts mic gain; middle-click opens the sound mixer (or runs `bar.privacy.on_click`). |
| `tray` | StatusNotifierItem icons. Click activates; right-click opens the item menu. Supports optional collapsed drawer (`bar.tray.drawer`). |
| `layout` | Shows current keyboard layout. Click or scroll wheel switches layout. |
| `network` | Shows Wi-Fi, Ethernet, VPN, or airplane mode. Click opens the Wi-Fi page in the control center (or runs `bar.network.on_click`). |
| `sound` | Click opens the sound mixer (or runs `bar.sound.on_click`); scroll wheel changes volume; middle-click toggles mute. |
| `battery` | Shows charge and state. Click opens the power page (or runs `bar.battery.on_click`). |
| `power` | Shows current power profile. Click cycles to the next profile. |
| `control` | Click toggles the control center. |
| `notifications` | Bell with unread count and quiet state. Click opens notification history; middle-click toggles quiet mode (Do Not Disturb). |
| `clipboard` | Optional clipboard shortcut. Click opens the launcher in `/clip` mode; middle-click pauses or resumes clipboard recording. |
| `units` | Failed systemd units indicator (system and user). Hidden when no units are failed; click opens the failed units popup (restart, clear, inline journal logs); middle-click copies the list. |
| `system` | Optional CPU, memory, and temperature monitor (polled only when placed on the bar). Click opens detailed stats (CPU, RAM, swap, CPU temp, load average, uptime). |
| `title` | Optional active focused window title. |
| `locks` | Optional Caps Lock / Num Lock indicator (hidden when both locks are off). |
| `session` | Power button that opens the session menu. |

Right-clicking a module or empty space on the bar opens a context menu with a direct jump to that module's settings section and general Bar settings. Scrolling on empty space in the start, middle, or end bar thirds can be bound to volume, brightness, workspace, or media actions via `[bar.wheel]`. When a bar panel is open and `bar.hover_switch = true`, moving the pointer onto another module with a panel switches directly to it.

While screen recording is active, a red recording indicator with a live elapsed timer appears automatically on the bar; clicking it stops the recording.

## Control center

![Control center](pictures/desktop.png)

Open with `yokoso control toggle` or by clicking the control module on the bar.

- **Quick sliders** for output volume and screen brightness.
- **Quick tiles** (configurable via `control.tiles`, `large` 2/row or `small` 3/row via `control.size`): Wi-Fi, Bluetooth, Airplane mode, Night light, Power profile, Keep awake, and Game mode (disables blur/animations, silences toasts, keeps awake, with optional fullscreen auto-trigger).
- **Sub-pages** for full Wi-Fi network scanning/joining (WPA-PSK, WPA3, PEAP company networks, hidden networks, and a captive-portal sign-in), Bluetooth pairing/connection management (including A2DP / HFP-HSP audio profile switching via PipeWire), per-stream PipeWire sound mixer, display configuration (resolution, refresh rate, scale, rotation, position next to another screen, VRR, power), power profile selection, and night light schedule/temperature.

## Launcher

![Launcher](pictures/launcher.png)

Open with `yokoso launcher toggle` or click the launcher button on the bar.

Default search finds desktop applications, evaluates math expressions and currency conversions (e.g. `100 usd to eur`, `$50 rub`) inline, and lists matching open windows. Type `> <cmd>` to run a shell command, `? <query>` to search the web using `launcher.web`, or `/` to browse specialized slash-modes (press `Tab` or `Return` to enter a mode, `BackSpace` on an empty query to return to default search):

| Mode | Prefix | Purpose |
| --- | --- | --- |
| Windows | `/win` | Switch focus to open niri windows (`Shift+Return` closes the selected window). |
| Calc | `/calc` | Evaluate math expressions and conversions; `Return` copies the result. |
| Emoji | `/emoji` | Search emoji, typographic/math symbols, and Unicode codepoints (`u+2192` / `0x2192`); `Shift+Return` copies without typing. |
| Files | `/files` | Async file search under `$HOME` (`fd` with pure-Rust fallback); `Return` opens with `xdg-open`, `Shift+Return` copies path, `Ctrl+Return` opens parent folder. |
| Capture | `/shot` | Take area/screen/window screenshots (immediate or delayed) and start/stop screen recording. |
| Clipboard | `/clip` | Browse, search, copy (`Return`), direct-paste (`Ctrl+Return`), pin (`Ctrl+P`), delete (`Shift+Return`), pause, or clear text and image clipboard history. |
| Wallpapers | `/wall` | Browse and apply wallpapers from `wallpaper.folder` (or the current wallpaper's directory) with smooth cross-fade. |
| Processes | `/ps` | Inspect running user processes sorted by memory; press `Return` twice for `SIGTERM`, `Shift+Return` twice for `SIGKILL`. |
| Color | `/color` | Pick any pixel color from the screen via niri (`PickColor`), copy `#rrggbb` (or `rgb(...)` with `Shift+Return` from recent colors). |
| Keys | `/keys` | Browse and search niri keybindings parsed from `config.kdl` (including `include`s, `hotkey-overlay-title`, and `// @section` headers); `Return` copies the key combo. |

You can also define custom script-backed modes in `[[launcher.modes]]` (see [config.md](config.md)).

### dmenu mode

Pipe newline-separated choices into `yokoso dmenu`:

```sh
printf "alpha\nbeta\ngamma\n" | yokoso dmenu -p "Pick one"
```

Supports `-p`/`--prompt`, `--password`, `--index`, `--only-match`, and `--select`. Exits with status `1` if cancelled.

## Notifications and OSD

![Notification toasts](pictures/toasts.png)

![Notification history](pictures/notifications.png)

yokoso implements `org.freedesktop.Notifications`. If another notification daemon is running, yokoso waits and takes over once it exits.

- Toasts appear in the configured screen corner (`notifications.position`, default `top-right`) on the focused output (`notifications.visible` at a time). Hovering a toast pauses its timer.
- Left-click triggers the default action; right-click dismisses; middle-click triggers "Mark as read" (or the first action); action chips and inline replies are sent back to the application.
- Per-app quiet mode can be toggled directly from a toast or notification history (for `1h`, `8h`, or indefinitely).
- Critical notifications stay longer and can appear above fullscreen windows (`notifications.over_fullscreen`).
- Notification history and quiet mode persist in `$XDG_STATE_HOME/yokoso/notifications.json`.
- Markup in notification bodies is stripped to plain text.

The **OSD** appears briefly at the configured edge (`osd.position`, `bottom` or `top`) of the main screen when volume, microphone, audio output, brightness, keyboard layout, or power profile changes. Pointer events pass through it.

Optional compositor background blur (`[look]` `blur`, `toast_blur`, `bar_blur`, `settings_blur`, `real_blur`, `opacity`) uses `ext-background-effect-v1`, typography and sizing scale via `look.font`, `look.font_size`, and `look.scale`, and optional UI feedback sounds (`[sounds]`) play via `pw-play`.

## Lock screen, idle, and session menu

- `yokoso lock` locks all outputs using `ext-session-lock-v1` and authenticates via PAM (`lock.pam_service`) and optional `fprintd` fingerprint verification (`lock.fingerprint`), with optional media playback controls (`lock.show_media`). It runs as a separate process so a shell restart never drops the lock. A screen reader sees the password field and the Unlock button; the typed password stays off the accessibility bus and only its length is shown as dots.
- Idle management (`[idle]`) dims screens, locks the session, turns monitors off, and optionally suspends after configured timeouts. Active media playback (`idle.playing_holds`) or the Control Center **Keep awake** tile pauses idle steps.
- `yokoso session toggle` opens the session overlay (lock, logout, suspend, hibernate, reboot, poweroff). Destructive actions require a second confirmation click when `session.confirm = true`.

## Greeter

![Greeter](pictures/greeter.png)

`yokoso greeter` is a fullscreen login screen for `greetd`. It shares the lock screen's layout (clock, date, hostname, battery indicator, per-user avatar and blurred backdrop, password reveal toggle, keyboard layout indicator, and power buttons with two-click confirmation).

- On multi-monitor setups, set `greeter.output` to pin a preferred monitor or press `F4` to cycle which output displays the greeter.
- Optional `greeter.idle` fades the screen to black after inactivity (`0` disables), `greeter.firmware` adds a two-click Reboot to UEFI button, and `greeter.boot_entries` adds a systemd-boot entry selector.
- Unavailable power actions (e.g. suspend when disabled by logind) and single-choice user/session pickers are hidden automatically.

## Settings window

![Settings window](pictures/settings.png)

Open with `yokoso settings [page|key]`, e.g. `yokoso settings look` or `yokoso settings bar.height`.

All changes apply live and are saved to `$XDG_CONFIG_HOME/yokoso/overrides.toml`. Pages with active overrides show an indicator dot in the grouped sidebar, and the **Export & About** footer shows a live Nix or TOML preview of `overrides.toml` with one-click copy and reset back to `config.toml`.
