# PAM for the lock screen is the stand's own: a directory with one service
# in it, which takes one password, checked by a script (pam_exec gives it
# the password on stdin). The machine's own PAM is never asked.
mkdir -p "$out/pam"
cat >"$out/pam/check" <<'EOT'
#!/bin/sh
IFS= read -r typed || true
[ "$typed" = "zyxwright" ]
EOT
chmod +x "$out/pam/check"
cat >"$out/pam/yokoso" <<EOT
auth [success=done default=ignore] pam_exec.so expose_authtok quiet $out/pam/check
auth required pam_deny.so
account required pam_permit.so
EOT
export YOKOSO_PAM_CONFDIR=$out/pam
