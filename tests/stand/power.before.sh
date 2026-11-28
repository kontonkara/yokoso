# The stand's own power-profiles-daemon, built beside the shell, on the
# stand's bus standing in for the system's.
cargo build -q --release --example fake_profiles
fake_profiles=$(dirname "$binary")/examples/fake_profiles
"$fake_profiles" >"$out/fake_profiles.log" 2>&1 &
fake_pid=$!
others="${others:-} $fake_pid"
for _ in $(seq 50); do
	busctl --user status org.freedesktop.UPower.PowerProfiles >/dev/null 2>&1 && break
	sleep 0.1
done
