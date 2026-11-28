# A window opened before the session is locked, and a picture of it there.
# Its runtime dir is its own, so that its socket is not the locker's.
display="$XDG_RUNTIME_DIR/$WAYLAND_DISPLAY"
mkdir -p "$work/run-window"
XDG_RUNTIME_DIR="$work/run-window" WAYLAND_DISPLAY="$display" env -u __EGL_VENDOR_LIBRARY_FILENAMES \
	"$binary" probe --window >"$out/window.log" 2>&1 &
others="${others:-} $!"
for _ in $(seq 50); do
	grep -q 'first frame' "$out/window.log" && break
	sleep 0.1
done
sleep 0.3
WAYLAND_DISPLAY=$outer grim "$out/before.png"
shell_args="probe --lock"
