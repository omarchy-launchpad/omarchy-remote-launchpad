# Test-only replacement for SSH. Treat the remote command as data.
[ "$0" = studio ] && [ ! -e "$HOME/offline" ] || exit 1
case "$1" in
    true) exit 0 ;;
    *"--desktop 'list'") cat "$HOME/apps.tsv" ;;
    'command -v python3'*) exit 0 ;;
    'if ! command -v hyprctl'*) echo unsupported ;;
    *) exit 1 ;;
esac
