# The stand's own UPower, built beside the shell, on the stand's bus
# standing in for the system's: there before the shell looks for it.
cargo build -q --release --example fake_upower
fake_upower=$(dirname "$binary")/examples/fake_upower
"$fake_upower" >"$out/fake_upower.log" 2>&1 &
upower_pid=$!
others="${others:-} $upower_pid"
for _ in $(seq 50); do
	busctl --system status org.freedesktop.UPower >/dev/null 2>&1 && break
	sleep 0.1
done
