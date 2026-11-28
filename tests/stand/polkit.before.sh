# polkit's authority, the stand's own, on the stand's bus standing in for the
# system's; and a helper of the stand's in place of polkit's setuid one: it
# speaks the same lines and takes one password.
cargo build -q --release --example fake_polkit
fake_polkit=$(dirname "$binary")/examples/fake_polkit
"$fake_polkit" >"$out/fake_polkit.log" 2>&1 &
others="${others:-} $!"
for _ in $(seq 50); do
	busctl --user status org.freedesktop.PolicyKit1 >/dev/null 2>&1 && break
	sleep 0.1
done
cat >"$out/helper.sh" <<'EOT'
#!/bin/sh
# The user as its argument, the cookie as its first line; then what the
# real one writes for a password asked, and how it ends.
read -r cookie
echo "$1 $cookie" >>"$0.runs"
printf 'PAM_PROMPT_ECHO_OFF Password: \n'
read -r answer || exit 1
if [ "$answer" = "zyxw-right" ]; then
	busctl --user call org.freedesktop.PolicyKit1 /org/freedesktop/PolicyKit1/Authority \
		org.freedesktop.PolicyKit1.Authority AuthenticationAgentResponse2 'us(sa{sv})' \
		"$(id -u)" "$cookie" unix-user 1 uid u "$(id -u)" >/dev/null
	echo SUCCESS
else
	echo FAILURE
fi
EOT
chmod +x "$out/helper.sh"
rm -f "$out/helper.sh.runs"
export XDG_SESSION_ID=zyxw7
printf '[polkit]\nhelper = "%s"\n' "$out/helper.sh" >"$XDG_CONFIG_HOME/yokoso/config.toml"
