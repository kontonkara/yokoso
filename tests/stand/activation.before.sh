# The stand's window and tray item, built beside the shell; and what the
# shell says to apps, heard on the bus.
cargo build -q --release --example window --example fake_tray
window=$(dirname "$binary")/examples/window
fake_tray=$(dirname "$binary")/examples/fake_tray
dbus-monitor --session "type='signal',interface='org.freedesktop.Notifications'" >"$out/signals.log" 2>&1 &
others="${others:-} $!"
