# The stand's own logind, built beside the shell, on the stand's bus
# standing in for the system's: there before the shell looks for it.
cargo build -q --release --example fake_logind
fake_logind=$(dirname "$binary")/examples/fake_logind
"$fake_logind" >"$out/fake_logind.log" 2>&1 &
others="${others:-} $!"
for _ in $(seq 50); do
	busctl --system status org.freedesktop.login1 >/dev/null 2>&1 && break
	sleep 0.1
done
