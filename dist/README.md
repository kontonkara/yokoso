# The greeter

`yokoso greeter` is a login screen for [greetd](https://sr.ht/~kennylevinsen/greetd/).
It is an ordinary window that asks for its whole output, so it runs in a
kiosk compositor such as cage. greetd starts it as its default session:

```toml
# /etc/greetd/config.toml
[terminal]
vt = 1

[default_session]
command = "cage -s -d -- yokoso greeter"
user = "greeter"
```

It talks to greetd over `$GREETD_SOCK`, which greetd sets. The password,
or whatever PAM asks, goes to greetd as typed; a wrong one is refused and
asked for again. The session chosen is started with its entry's `Exec`.

What it reads, as the user greetd runs it as (`greeter` above):

- Sessions: `wayland-sessions/*.desktop` in `$XDG_DATA_HOME` and
  `$XDG_DATA_DIRS` (`/usr/local/share:/usr/share` when unset). Where the
  system keeps them elsewhere, name the directory in `greeter.session_dirs`.
- People: `/etc/passwd`, uid 1000 and up with a login shell.
- The config: `$XDG_CONFIG_HOME/yokoso/config.toml` (or `~/.config/…`) of
  that user:

  ```toml
  [greeter]
  user = ""          # who logs in when nobody has yet
  session = "niri"   # the session chosen when none has been yet
  show_users = true  # the list of people beside the name
  session_dirs = []  # more directories of session entries
  ```

- What it keeps: who logged in last and into which session, in
  `$XDG_STATE_HOME/yokoso/greeter.json` (or `~/.local/state/…`). The user
  needs a home it may write to.

Suspend, restart and power off go to logind on the system bus; the
buttons are greyed when logind says no.
