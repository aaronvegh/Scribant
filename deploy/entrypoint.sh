#!/bin/sh
# The Scribant image's entrypoint (spec 6.9, decision 0040).
#
# It starts as root, does only what needs root, and runs everything else as the unprivileged
# `scribant` user. `serve` (the default) makes the server's role and database if they are
# missing, installs or upgrades the audit schema, makes the master key of an install the
# installer has just written (decision 0188), then starts the server. `push-relay` starts
# the push relay, `help-form` the website's help form, and `demo-desk` and `demo-place` the
# demo servers, which run on our machine alone (decisions 0143, 0194, 0198). `backups` is the backup service, which takes the instance's
# backups on the schedule set in the console (decision 0190). Any other word is a `scribant`
# command, such as `setup`, `backup` or `restore`.
set -eu

SCRIBANT_UID=10001
command="${1:-serve}"
[ "$#" -gt 0 ] && shift

# `init`, `init-mail` and `init-mailgun` write the install, each part owned by whoever reads it, so they stay
# root; they run in the `setup` service, which mounts the install directory, not the settings.
# `install` writes an install too, in the directory mounted at /install, and with Docker's
# socket starts it (decisions 0163, 0188). `upgrade` changes one there, the same way (0189);
# `init-upgrades` lets an Owner ask for that in Admin, and `upgrade-helper` does it (0200).
if [ "$command" = init ] || [ "$command" = init-mail ] || [ "$command" = init-mailgun ] || [ "$command" = install ] || [ "$command" = upgrade ] || [ "$command" = init-upgrades ] || [ "$command" = upgrade-helper ]; then
    exec scribant "$command" "$@"
fi

if [ "$(id -u)" = 0 ]; then
    # PostgreSQL's administrator, whose password only root can read, for the steps below.
    if [ -r /run/secrets/postgres_password ] && [ "$command" != demo-desk ]; then
        password=$(head -n 1 /run/secrets/postgres_password)
        case "$password" in
            "" | *[!A-Za-z0-9._~-]*)
                echo "scribant: the PostgreSQL password may hold only letters, digits and ._~-" >&2
                exit 1
                ;;
        esac
        SCRIBANT_ADMIN_DATABASE_URL="postgres://postgres:${password}@postgres:5432/scribant"
        export SCRIBANT_ADMIN_DATABASE_URL
    fi
    # Named volumes and bind mounts start out owned by root. The backup service only reads
    # the server's data, so it leaves that volume to the server.
    dirs="/var/lib/scribant /var/lib/scribant-push /backups"
    [ "$command" = backups ] && dirs=/backups
    # The desk makes the places' folders, and nobody else is to open them.
    [ "$command" = demo-desk ] && dirs="/places /places/* /places/*/config /places/*/data /var/lib/scribant-demo"
    for dir in $dirs; do
        if [ -d "$dir" ] && [ "$(stat -c %u "$dir")" != "$SCRIBANT_UID" ]; then
            chown "$SCRIBANT_UID:$SCRIBANT_UID" "$dir"
            chmod 0700 "$dir"
        fi
    done
    exec setpriv --reuid="$SCRIBANT_UID" --regid="$SCRIBANT_UID" --clear-groups \
        --inh-caps=-all --bounding-set=-all --no-new-privs -- "$0" "$command" "$@"
fi

case "$command" in
    serve)
        scribant prepare-database
        scribant install-audit --role scribant
        # The server never holds the administrator's password.
        unset SCRIBANT_ADMIN_DATABASE_URL
        scribant first-master-key
        exec scribant-server --config "$SCRIBANT_CONFIG"
        ;;
    restore)
        # A restore goes into an empty database: nothing is installed in it first.
        scribant prepare-database
        exec scribant restore "$@"
        ;;
    backups)
        # It keeps the administrator's password, which a backup needs, and waits for the
        # server to make the database: it installs nothing itself.
        exec scribant backups "$@"
        ;;
    push-relay)
        exec scribant-push --config "${SCRIBANT_PUSH_CONFIG:-/etc/scribant-push/relay.toml}"
        ;;
    help-form)
        exec scribant-help --config "${SCRIBANT_HELP_CONFIG:-/etc/scribant-help/help.toml}"
        ;;
    demo-desk)
        exec scribant-demo desk --config "${SCRIBANT_DEMO_CONFIG:-/etc/scribant-demo/demo.toml}"
        ;;
    demo-place)
        exec scribant-demo place "$@"
        ;;
    master-key | probe | compose-file | feed-check | help | --help | --version)
        exec scribant "$command" "$@"
        ;;
    *)
        # Said only when they fail: what a command prints is its own.
        scribant prepare-database > /dev/null
        scribant install-audit --role scribant > /dev/null
        exec scribant "$command" "$@"
        ;;
esac
