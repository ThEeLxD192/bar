#!/usr/bin/env bash
# Night light schedule (hyprsunset.service, started and stopped by
# hyprsunset.timer / hyprsunset-off.timer in ~/.config/systemd/user).
#
#   nightlight.sh apply           start or stop the night light for the current
#                                 time (at login; does nothing if the schedule is off)
#   nightlight.sh set HH:MM HH:MM new on / off times, then apply
#   nightlight.sh enable | disable
#                                 turn the schedule on (and apply) or off
#
# The times live in drop-ins (<timer>.d/schedule.conf) that replace the
# OnCalendar= of the timers, so the unit files themselves are not rewritten.
set -euo pipefail

UNIT_DIR="${XDG_CONFIG_HOME:-$HOME/.config}/systemd/user"
ON_TIMER=hyprsunset.timer
OFF_TIMER=hyprsunset-off.timer

die() { echo "nightlight: $*" >&2; exit 1; }

# "HH:MM" of a timer's OnCalendar, e.g. 20:00.
timer_time() {
    systemctl --user show --value -p TimersCalendar "$1" \
        | grep -oE 'OnCalendar=[^ ]+ [0-9]{2}:[0-9]{2}' | head -n1 | awk '{print $2}'
}

minutes() { echo $((10#${1%%:*} * 60 + 10#${1##*:})); }

valid_time() { [[ "$1" =~ ^([01][0-9]|2[0-3]):[0-5][0-9]$ ]]; }

write_dropin() {
    local timer=$1 time=$2
    mkdir -p "$UNIT_DIR/$timer.d"
    printf '# Written by ~/.config/bar/scripts/nightlight.sh\n[Timer]\nOnCalendar=\nOnCalendar=*-*-* %s:00\n' \
        "$time" > "$UNIT_DIR/$timer.d/schedule.conf"
}

# Night light on if now is inside [on, off), which may cross midnight.
apply() {
    systemctl --user is-enabled --quiet "$ON_TIMER" || return 0
    local on off now
    on=$(timer_time "$ON_TIMER"); off=$(timer_time "$OFF_TIMER")
    [ -n "$on" ] && [ -n "$off" ] || die "cannot read the timers"
    on=$(minutes "$on"); off=$(minutes "$off"); now=$(minutes "$(date +%H:%M)")
    local inside=0
    if [ "$on" -lt "$off" ]; then
        [ "$now" -ge "$on" ] && [ "$now" -lt "$off" ] && inside=1
    elif [ "$on" -gt "$off" ]; then
        { [ "$now" -ge "$on" ] || [ "$now" -lt "$off" ]; } && inside=1
    fi
    local running=0
    systemctl --user is-active --quiet hyprsunset.service && running=1
    if [ "$inside" = 1 ] && [ "$running" = 0 ]; then
        systemctl --user start hyprsunset.service
    elif [ "$inside" = 0 ] && [ "$running" = 1 ]; then
        # 2>/dev/null: systemd warns that the timer could start it again.
        systemctl --user stop hyprsunset.service 2>/dev/null
    fi
}

case "${1:-}" in
    apply)
        apply
        ;;
    set)
        [ $# -eq 3 ] || die "usage: nightlight.sh set HH:MM HH:MM"
        valid_time "$2" && valid_time "$3" || die "times must be HH:MM"
        [ "$2" != "$3" ] || die "on and off times must differ"
        write_dropin "$ON_TIMER" "$2"
        write_dropin "$OFF_TIMER" "$3"
        systemctl --user daemon-reload
        # Restarting only the enabled ones keeps a disabled schedule disabled.
        if systemctl --user is-enabled --quiet "$ON_TIMER"; then
            systemctl --user restart "$ON_TIMER" "$OFF_TIMER"
        fi
        apply
        ;;
    enable)
        systemctl --user enable --now "$ON_TIMER" "$OFF_TIMER"
        apply
        ;;
    disable)
        systemctl --user disable --now "$ON_TIMER" "$OFF_TIMER"
        ;;
    *)
        die "usage: nightlight.sh apply | set HH:MM HH:MM | enable | disable"
        ;;
esac
