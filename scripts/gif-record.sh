#!/usr/bin/env bash
# Records part of the screen and saves it as a GIF in ~/Pictures/gifs.
#
#   gif-record.sh DELAY region          select an area with slurp
#                                       (DELAY seconds before selecting)
#   gif-record.sh DELAY output NAME     a whole monitor (e.g. DP-1)
#
# Recording stops on SIGINT or SIGTERM (the bar sends one;
# from a terminal, Ctrl+C). The video is then converted with ffmpeg using a
# palette made from the clip itself, so colors stay close to the original.
#
# Progress is printed one word per line for the bar to follow:
#   recording | converting | done <path> | cancelled | failed

set -u

delay=${1:-0}
mode=${2:-region}
dir="$(xdg-user-dir PICTURES 2>/dev/null || echo "$HOME/Pictures")/gifs"
fps=15
# Wider clips are scaled down: a full 1440p monitor as GIF gets very heavy.
max_width=1280

# Before slurp too: started from the bar, the menu must be gone (fade-out
# included) before slurp opens, or slurp does not show up.
sleep "$delay"

case "$mode" in
    region)
        # stdin from /dev/null: when it is not a terminal, slurp reads boxes to
        # choose from it, and would wait forever on the pipe the bar gives.
        geometry=$(slurp -d </dev/null) || { echo cancelled; exit 0; }
        args=(-g "$geometry")
        ;;
    output)
        [ -n "${3:-}" ] || { echo failed; exit 1; }
        args=(-o "$3")
        ;;
    *)
        echo failed
        exit 1
        ;;
esac

mkdir -p "$dir"
tmp=$(mktemp --suffix=.mp4)
out="$dir/$(date +%Y-%m-%d_%H-%M-%S).gif"
trap 'rm -f "$tmp"' EXIT

wf-recorder "${args[@]}" -f "$tmp" -y >/dev/null 2>&1 &
recorder=$!
echo recording

# A stop signal reaches this script; wf-recorder ends cleanly on SIGINT and
# writes out the file. `wait` returns early when a trap runs, hence the loop.
trap 'kill -INT "$recorder" 2>/dev/null' INT TERM
while kill -0 "$recorder" 2>/dev/null; do
    wait "$recorder"
done
trap - INT TERM

if [ ! -s "$tmp" ]; then
    echo failed
    notify-send --app-name=GIF --icon=video-x-generic "GIF recording failed" "wf-recorder wrote no video"
    exit 1
fi

echo converting
filter="fps=$fps,scale='min(iw,$max_width)':-1:flags=lanczos,split[a][b];[a]palettegen=stats_mode=diff[p];[b][p]paletteuse=dither=bayer:bayer_scale=4"
if ! ffmpeg -nostdin -y -loglevel error -i "$tmp" -vf "$filter" "$out"; then
    echo failed
    notify-send --app-name=GIF --icon=video-x-generic "GIF conversion failed" "ffmpeg could not convert the recording"
    exit 1
fi

# Copied as a file, so it pastes as an attachment (Discord, file managers...).
printf 'file://%s\n' "$out" | wl-copy --type text/uri-list
size=$(du -h "$out" | cut -f1)
# The notification waits for a click on one of its actions (buttons on the
# notification; middle click runs the first one). It runs detached, so this script ends now
# and the bar is free for the next recording.
setsid -f bash -c '
    case "$(notify-send --app-name=GIF --icon=image-gif \
            --action=open="Open GIF" --action=folder="Show in folder" \
            "GIF saved ($2)" "$1")" in
        open) xdg-open "$1" ;;
        folder) dolphin --select "$1" ;;
    esac
' gif-notify "$out" "$size" >/dev/null 2>&1 </dev/null
echo "done $out"
