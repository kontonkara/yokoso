# shellcheck shell=sh
# The stand's BlueZ, built beside the shell, on the stand's bus standing in
# for the system's, for a script's .before.sh to start before the shell:
# `bz` says to it what a test wants (see the top of fake_bluez.rs), `agent
# yes|no [PIN]` starts a test's agent, its questions in $out/agent.log.
cargo build -q --release --example fake_bluez
fake_bluez=$(dirname "$binary")/examples/fake_bluez
: >"$out/agent.log"
"$fake_bluez" >"$out/fake_bluez.log" 2>&1 &
others="${others:-} $!"
for _ in $(seq 50); do
	busctl --user status org.bluez >/dev/null 2>&1 && break
	sleep 0.1
done
bz() { busctl --user call org.bluez / org.yokoso.Stand "$@"; }
agent() {
	"$fake_bluez" --agent "$@" >>"$out/agent.log" 2>&1 &
	others="${others:-} $!"
	for _ in $(seq 50); do
		[ "$(grep -c '^agent registered$' "$out/agent.log" 2>/dev/null)" -ge "${agents:-1}" ] && break
		sleep 0.1
	done
	agents=$((${agents:-1} + 1))
}
