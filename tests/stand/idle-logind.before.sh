# The stand's own logind, on the stand's bus standing in for the system's;
# no step of the idle ones on, and a lock that writes down that it was
# called, and, when asked to by a flag file, says it is up as the lock
# screen does.
cargo build -q --release --example stand_logind
"$(dirname "$binary")/examples/stand_logind" >"$out/logind.log" 2>&1 &
others="${others:-} $!"
for _ in $(seq 50); do
	busctl --user status org.freedesktop.login1 >/dev/null 2>&1 && break
	sleep 0.1
done
: >"$out/locks"
printf '#!/bin/sh\necho locked >>"%s"\nif [ -e "%s/say-locked" ]; then busctl --user call org.freedesktop.login1 /org/freedesktop/login1/session/zyxw org.freedesktop.login1.Session SetLockedHint b true; fi\n' "$out/locks" "$out" >"$out/lock.sh"
chmod +x "$out/lock.sh"
printf '[idle]\ndim = 0\nlock = 0\nscreens_off = 0\nlock_command = ["%s"]\n' "$out/lock.sh" >"$XDG_CONFIG_HOME/yokoso/config.toml"
