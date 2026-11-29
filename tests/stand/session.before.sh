# A logind of the stand's own, that only writes down what it is asked and
# can neither hibernate nor restart; a lock and a logging out that are
# scripts writing down what they were run with.
: >"$out/logind.calls"
"$(dirname "$binary")/examples/fake_power" "$out/logind.calls" Hibernate Reboot >"$out/fake_power.log" 2>&1 &
others="${others:-} $!"
for _ in $(seq 50); do
	busctl --user status org.freedesktop.login1 >/dev/null 2>&1 && break
	sleep 0.1
done
cat >"$out/did.sh" <<'EOT'
#!/bin/sh
echo "$@" >>"$0.args"
EOT
chmod +x "$out/did.sh"
: >"$out/did.sh.args"
cat >"$XDG_CONFIG_HOME/yokoso/config.toml" <<EOT
[session]
confirm_seconds = 2
lock_command = ["$out/did.sh", "lock"]
logout_command = ["$out/did.sh", "logout"]
EOT
