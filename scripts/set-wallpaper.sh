#!/usr/bin/env bash
# Applies a wallpaper on every monitor (hyprpaper IPC) and makes it persistent
# (hyprpaper.conf). Usage: set-wallpaper.sh <image>
#
# Safe against rapid calls: each call records itself as the latest request and
# then waits for the lock; a call that is no longer the latest when it gets the
# lock (or between steps) exits without doing anything, so the last request
# always wins and is applied completely.
set -uo pipefail

# matugen scheme type, for the surfaces, text and colors with a meaning.
# content: the surfaces carry the source color's chroma (a vivid wallpaper
# gives warmer or cooler surfaces, a gray one gives gray), unlike tonal-spot,
# which turns every wallpaper into the same muted tones. The accents do not
# come from the scheme: see scripts/wallpaper-accents.py.
SCHEME_TYPE="scheme-content"

CONFIG_HOME="${XDG_CONFIG_HOME:-$HOME/.config}"
STATE_DIR="${XDG_STATE_HOME:-$HOME/.local/state}/wallpaper-theme"
STAGING="$STATE_DIR/staging"
LOG="$STATE_DIR/apply.log"
HYPRPAPER_CONF="$CONFIG_HOME/hypr/hyprpaper.conf"
MATUGEN_CONFIG="$CONFIG_HOME/matugen/config.toml"
mkdir -p "$STATE_DIR"

log() { printf '%s [%s] %s\n' "$(date '+%F %T')" "$$" "$*" >> "$LOG"; }
fail() { log "ERROR: $*"; echo "ERROR: $*" >&2; exit 1; }

[ $# -eq 1 ] || fail "usage: set-wallpaper.sh <image>"
img="$(realpath -e -- "$1" 2>/dev/null)" || fail "file not found: $1"
case "${img,,}" in
    *.png|*.jpg|*.jpeg|*.webp|*.jxl|*.avif) ;;
    *) fail "unsupported format (png, jpg, jpeg, webp, jxl, avif): $img" ;;
esac
# hyprctl splits the request on commas, so such a path cannot be sent.
[[ "$img" == *,* ]] && fail "path contains a comma, rename the file: $img"

# Last request wins.
ticket="$(date +%s%N)-$$"
printf '%s\n' "$ticket" > "$STATE_DIR/request"
superseded() { [ "$(cat "$STATE_DIR/request" 2>/dev/null)" != "$ticket" ]; }

exec 9> "$STATE_DIR/lock"
flock 9
superseded && { log "skipped (newer request): $img"; exit 0; }

log "applying: $img"

# 1. Live, on all monitors (empty monitor = every monitor).
out="$(hyprctl hyprpaper wallpaper ",$img,cover" 2>&1)" || fail "hyprpaper: $out"

# 2. Persistent: rewrite the `path =` line of hyprpaper.conf atomically.
#    hyprlang treats '#' as a comment; '##' is a literal '#'.
if [ -f "$HYPRPAPER_CONF" ]; then
    conf_path="${img//#/##}"
    tmp="$HYPRPAPER_CONF.tmp.$$"
    NEWPATH="$conf_path" awk '
        /^[[:space:]]*path[[:space:]]*=/ && !done {
            match($0, /^[[:space:]]*/); print substr($0, 1, RLENGTH) "path = " ENVIRON["NEWPATH"]; done = 1; next
        }
        { print }' "$HYPRPAPER_CONF" > "$tmp" && mv -f "$tmp" "$HYPRPAPER_CONF" \
        || { rm -f "$tmp"; fail "could not update $HYPRPAPER_CONF"; }
else
    fail "$HYPRPAPER_CONF not found"
fi
printf '%s\n' "$img" > "$STATE_DIR/current"

superseded && { log "newer request pending, stopping after the image: $img"; exit 0; }

# 3. Palette from the wallpaper, rendered by matugen into the staging folder
#    (see ~/.config/matugen/config.toml), then installed into each target.
#
#    wallpaper-accents.py picks the source color among matugen's candidates
#    (the most dominant, unless it is almost gray: then the most colorful) and
#    works out the accents from the image's own colors; matugen imports them
#    as {{accents.*}} for the templates.
mapfile -t source_colors < <(timeout 60 matugen image "$img" --show-source-colors < /dev/null 2> /dev/null \
    | sed 's/\x1b\[[0-9;]*m//g' | grep -oE '#[0-9a-fA-F]{6}')
[ ${#source_colors[@]} -gt 0 ] || fail "matugen found no source colors in $img"

rm -rf "$STAGING"
mkdir -p "$STAGING"
accents="$STAGING/accents.json"
source="$(python3 -I "$(dirname "$(realpath "$0")")/wallpaper-accents.py" "$accents" "${source_colors[@]}" 2>&1)" \
    || fail "wallpaper-accents.py: $source"
[[ "$source" =~ ^[0-9]+$ ]] || fail "wallpaper-accents.py: unexpected output: $source"
log "source colors: ${source_colors[*]}; using index $source"

out="$(timeout 60 matugen image "$img" -c "$MATUGEN_CONFIG" -m dark -t "$SCHEME_TYPE" \
        --source-color-index "$source" --import-json "$accents" --quiet < /dev/null 2>&1)" \
    || fail "matugen: $(printf '%s' "$out" | sed 's/\x1b\[[0-9;]*m//g' | tail -3)"

# Do not put the colors of an older image on top of a newer one.
superseded && { log "newer request pending, palette discarded: $img"; exit 0; }

warnings=()
warn() { log "WARN: $*"; warnings+=("$*"); }

# Copies a rendered file to its place without leaving a half-written file.
install_file() {
    local src="$STAGING/$1" dest="$2"
    [ -s "$src" ] || { warn "$1 was not generated"; return 1; }
    mkdir -p "$(dirname "$dest")" || { warn "cannot create $(dirname "$dest")"; return 1; }
    cp -f "$src" "$dest.tmp.$$" && mv -f "$dest.tmp.$$" "$dest" \
        || { rm -f "$dest.tmp.$$"; warn "cannot write $dest"; return 1; }
}

# The bar (~/Repositories/bar) watches the file: nothing to reload.
install_file bar-colors.json "$STATE_DIR/colors.json"

# Hyprland borders: hyprland.lua runs this file at startup; apply it live too.
if install_file hyprland-colors.lua "$STATE_DIR/hyprland-colors.lua"; then
    out="$(hyprctl eval "dofile([[$STATE_DIR/hyprland-colors.lua]])" 2>&1)"
    [ "$out" = "ok" ] || warn "hyprland: $out"
fi

# kitty: included at the end of kitty.conf; SIGUSR1 reloads the config.
if install_file kitty-colors.conf "$STATE_DIR/kitty-colors.conf"; then
    pkill -USR1 -x kitty 2> /dev/null
fi

# hyprtoolkit (Hyprland dialogs, polkit agent): sourced at the end of
# hyprtoolkit.conf, read each time a dialog opens. (The app launcher is
# ~/Repositories/launcher: it reads colors.json every time it opens.)
install_file hyprtoolkit-colors.conf "$STATE_DIR/hyprtoolkit-colors.conf"

# hyprlock: sourced by hyprlock.conf; read every time the screen locks, so
# there is nothing to reload.
install_file hyprlock-colors.conf "$STATE_DIR/hyprlock-colors.conf"

# btop: theme selected in btop.conf; SIGUSR2 makes a running btop reload.
if install_file btop.theme "$CONFIG_HOME/btop/themes/wallpaper-theme.theme"; then
    pkill -USR2 -x btop 2> /dev/null
fi

if [ ${#warnings[@]} -gt 0 ]; then
    log "done with warnings: $img"
    printf 'WARN %s\n' "${warnings[@]}"
    exit 2
fi
log "done: $img"
echo "OK $img"
