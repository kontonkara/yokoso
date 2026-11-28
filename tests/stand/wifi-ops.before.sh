# The stand's network manager, with what the Wi-Fi page asks of it: the
# real interfaces and paths, on the stand's bus standing in for the system's.
cargo build -q --release --example fake_nm
fake_nm=$(dirname "$binary")/examples/fake_nm
"$fake_nm" >"$out/fake_nm.log" 2>&1 &
others="${others:-} $!"
for _ in $(seq 50); do
	busctl --user status org.freedesktop.NetworkManager >/dev/null 2>&1 && break
	sleep 0.1
done
# Every signal it sends, a line of JSON each, to look back on.
busctl --user monitor --json=short org.freedesktop.NetworkManager >"$out/bus.json" 2>"$out/monitor.log" &
others="${others:-} $!"
