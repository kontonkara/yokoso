# Changelog

All notable changes to yokoso are documented in this file.

## [0.3.0] - 2026-12-06

### Added
- **Control Center & Hardware**:
  - Live **Displays** sub-page via niri IPC (`Outputs` / `niri msg output`) for resolution, refresh rate, scale, rotation, VRR, and monitor power with last-display protection.
  - **Bluetooth audio profile switching** (A2DP codecs, HFP/HSP, Off) directly under connected devices via PipeWire (`pw-dump`) and `wpctl set-profile`.
  - **Offline solar schedule** (`night.mode = "solar"`) computing local sunrise and sunset via NOAA equations from `night.latitude` / `night.longitude`, including polar day/night handling.
  - **Game mode** (`[game]`, `game` tile, `yokoso msg game`) disabling blur/animations, silencing toasts, and keeping awake manually or automatically on fullscreen windows.
  - **Wi-Fi QR code sharing**, external monitor brightness fallback via `ddcutil`, and user-defined `[[control.custom]]` quick tiles.
- **Bar & Popups**:
  - Bar visual styles (`bar.look = "whole" | "islands" | "capsules"`), compact 3-column control center tiles (`control.size = "small"`), and smart auto-hide (`bar.auto_hide`, `bar.auto_hide_mode = "always" | "fullscreen" | "occupied"`).
  - Wildcard multi-monitor support (`bar.screens = ["*"]`) with fallback to primary display and stale output pruning on hotplug.
  - New bar modules: `system` (CPU, RAM, swap, temperature, load, uptime popup), `title` (focused window title), `locks` (Caps/Num Lock), interactive failed systemd `units` popup (restart, clear, inline journal logs), and user-defined `[[bar.scripts]]` modules.
  - Workspace labels (`none`, `numbers`, `roman`, `names`), active indicator shapes (`round`, `pill`, `bar`), and module percentage/SSID labels.
  - Live niri screencast tracking in `privacy`, Pomodoro/countdown timer in the calendar popup, and live recording elapsed timer on the bar.
- **Launcher**:
  - Streamlined slash-modes (`/win`, `/calc`, `/emoji`, `/shot`, `/clip`, `/wall`, `/ps`, `/color`, `/keys`) replacing the tab bar, with inline math and currency conversion (`launcher.currency`), wallpaper preview thumbnails, process inspector/killer (`/ps`), interactive screen color picker (`/color`), and niri keybindings cheatsheet (`/keys`) parsing `config.kdl` and `include`s.
  - Pinned and hidden desktop entry lists (`launcher.pinned`, `launcher.hidden`).
- **Capture & Recording**:
  - Hardware-accelerated screen recording configuration (`[shot.record]`: backend auto-detection, VAAPI iGPU device pinning, codec, FPS, quality, audio tracks, cursor, format) and interactive area recording via `slurp`.
- **Theming, Blur & Audio**:
  - Wallpaper-derived Material 3 palette source (`look.palette = "wallpaper"`), typography and UI sizing (`look.font`, `look.font_size`, `look.scale`, `look.radius`, `look.opacity`), and optional UI feedback sounds (`[sounds]`) via `pw-play`.
  - Granular compositor background blur (`ext-background-effect-v1`: `look.blur`, `look.toast_blur`, `look.bar_blur`, `look.settings_blur`, `look.real_blur`) with rounded blur regions, tight popup/launcher surfaces, opaque regions, and partial damage updates.
  - Configurable notification and OSD positions (`notifications.position`, `osd.position`).
- **Settings, Greeter & Diagnostics**:
  - Grouped settings sidebar with live Nix/TOML override preview, per-page reset, look presets, installed font picker, test sound button, Greeter page, and full GUI editors for `[[bar.scripts]]`, `[[control.custom]]`, `[[launcher.modes]]`, tray pinned/hidden lists, and `[wallpaper.outputs]`.
  - Greeter idle screen fade, preferred output pinning (`F4` cycling), UEFI reboot button, and systemd-boot entry selector.
  - `yokoso doctor [--json]` environment diagnostic command checking config, niri IPC/rules, iGPU/Mesa setup, PipeWire, D-Bus services, polkit, PAM, and capture tools.

### Fixed
- Bounded StatusNotifierItem D-Bus calls with timeouts and refreshed open tray menus live on `LayoutUpdated`.
- Pruned disconnected outputs cleanly across lock screen and bar surfaces on monitor hotplug.
- Switched lock screen password prompt focus to the clicked monitor and kept auth/session/settings surfaces crisp when blur is enabled.

## [0.2.0] - 2026-12-02

### Added
- Media player popup with cover art, seek slider, player switcher, and shuffle/repeat controls.
- Clipboard image history with thumbnails, direct paste, and optional bar shortcut module.
- Wallpaper cross-fade transitions, slideshow timer, and `/wall` launcher mode.
- Night light control center tile and sub-page, failed systemd units bar module, workspace app icons, battery idle overrides, per-app timed quiet mode, configurable bar wheel zones, and `look.density`.
- Automatic popup height measurement and compact notification toasts.

### Fixed
- Suppressed duplicate niri screenshot notifications when `shot.notify` is enabled, fixed tooltip clipping over panels, and updated unread notification counts across clear/remove/trim.

## [0.1.0] - 2026-12-02

### Added
- Initial pre-1.0 release of yokoso: GPU-rendered Wayland desktop shell and greeter for niri including bar, control center (Wi-Fi, Bluetooth, PipeWire mixer, power profiles), launcher and dmenu mode, notification daemon and OSD, wallpaper and overview backdrop, clipboard history, screenshots/recording, idle management, PAM lock screen, polkit agent, greetd greeter, and live settings window.
