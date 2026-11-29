# A compositor that knows no activation tokens, and a shell that was itself
# started with one, as from a launcher; the stand's tray item, and what the
# shell says to apps, heard on the bus.
cargo build -q --release --example fake_tray
fake_tray=$(dirname "$binary")/examples/fake_tray
dbus-monitor --session "type='signal',interface='org.freedesktop.Notifications'" >"$out/signals.log" 2>&1 &
others="${others:-} $!"
export YOKOSO_ACTIVATION=off XDG_ACTIVATION_TOKEN=zyxw-stale DESKTOP_STARTUP_ID=zyxw-stale
