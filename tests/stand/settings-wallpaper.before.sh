shell_args="settings wallpaper"
# A picture: red all over, small enough to be read at once; and a file that
# is not one.
magick -size 4x4 xc:'#ff0000' "$HOME/red.png"
printf 'not a picture\n' >"$HOME/note.txt"
