# The stand's own greetd, built beside the shell: one user, one password,
# and what it is asked to start written down. Two sessions made up in the
# stand's data home, and the user who logs in named by the config.
cargo build -q --release --example fake_greetd
export GREETD_SOCK="$XDG_RUNTIME_DIR/zyxw-greetd.sock"
"$(dirname "$binary")/examples/fake_greetd" "$GREETD_SOCK" "$out/started.json" --notes >"$out/fake_greetd.log" 2>&1 &
others="${others:-} $!"
for _ in $(seq 50); do
	[ -S "$GREETD_SOCK" ] && break
	sleep 0.1
done
mkdir -p "$XDG_DATA_HOME/wayland-sessions"
printf '[Desktop Entry]\nName=Zyxw Alpha\nExec=zyxw-alpha --session\nType=Application\n' >"$XDG_DATA_HOME/wayland-sessions/zyxw-alpha.desktop"
printf '[Desktop Entry]\nName=Zyxw Beta\nExec=zyxw-beta "two words" --flag\nDesktopNames=zyxwbeta;\nType=Application\n' >"$XDG_DATA_HOME/wayland-sessions/zyxw-beta.desktop"
printf '[greeter]\nuser = "zyxwuser"\nsession = "zyxw-alpha"\n' >"$XDG_CONFIG_HOME/yokoso/config.toml"
shell_args="greeter"
# Let in, it is gone: that is its end, not its death.
may_quit=1
