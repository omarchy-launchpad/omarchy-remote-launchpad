# Test-only replacement for SSH. Treat the remote command as data.
case "$0" in
    studio|vm://omarchy:2222) ;;
    *) exit 1 ;;
esac
[ ! -e "$HOME/offline" ] || exit 1
case "$1" in
    true) exit 0 ;;
    *"--desktop 'list'"|*'exec "$server" connect')
        if [ "$0" = vm://omarchy:2222 ]; then
            state=$(cat "$HOME/vm-state")
            printf 'attempt\n' >> "$HOME/catalogue-attempts"
            case "$state" in
                denied) echo 'Permission denied (publickey).' >&2; exit 255 ;;
                booting) echo 'Connection timed out during banner exchange' >&2; exit 255 ;;
                starting-desktop) echo 'Omarchy Xwayland is not ready.' >&2; exit 75 ;;
                missing-agent)
                    case "$1" in
                        *'exec "$server" connect') echo 'Install the guest server using Set up access in Launchpad, or disable guest server mode.' >&2 ;;
                        *) echo 'Use Set up access in Manage Machines to install the bridge agent.' >&2 ;;
                    esac
                    exit 1
                    ;;
            esac
        fi
        case "$1" in
            *'exec "$server" connect')
                IFS= read -r hello && [ "$hello" = '{"op":"hello","version":1}' ] || exit 1
                printf '%s\n' '{"ok":{"version":1,"generation":"fixture","capabilities":["list_apps"]}}'
                IFS= read -r request && [ "$request" = '{"op":"list_apps"}' ] || exit 1
                printf '%s\n' '{"ok":{"apps":[{"id":"calc.desktop","name":"Calculator"}]}}'
                ;;
            *) cat "$HOME/apps.tsv" ;;
        esac
        ;;
    'command -v python3'*) exit 0 ;;
    'if ! command -v hyprctl'*) echo unsupported ;;
    *) exit 1 ;;
esac
