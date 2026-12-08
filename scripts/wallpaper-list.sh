#!/usr/bin/env bash
# Lists the wallpapers folder and makes sure every image has a thumbnail.
# Usage: wallpaper-list.sh <folder>
# Output: one line per image, sorted by name: <image path>\t<thumbnail path>
# (the thumbnail is empty if it could not be made).
#
# Thumbnails live in ~/.cache/wallpaper-theme/thumbs. Their name depends on the
# path, size and modification time of the image, so a changed file gets a new
# one; thumbnails of images that are gone are deleted.
set -uo pipefail

DIR="${1:-$HOME/Pictures/Wallpapers}"
CACHE="${XDG_CACHE_HOME:-$HOME/.cache}/wallpaper-theme/thumbs"
WIDTH=320
HEIGHT=180
mkdir -p "$DIR" "$CACHE"

declare -A keep
while IFS= read -r -d '' img; do
    [[ "$img" == *$'\n'* || "$img" == *$'\t'* ]] && continue
    key="$(printf '%s|%s' "$img" "$(stat -c '%s %Y' -- "$img")" | sha1sum | cut -c1-40).jpg"
    thumb="$CACHE/$key"
    if [ ! -s "$thumb" ]; then
        tmp="$CACHE/.$key.$$.jpg"
        if magick "$img[0]" -auto-orient -thumbnail "${WIDTH}x${HEIGHT}^" -gravity center \
                -extent "${WIDTH}x${HEIGHT}" -strip -quality 85 "$tmp" 2> /dev/null; then
            mv -f "$tmp" "$thumb"
        else
            rm -f "$tmp"
            thumb=""
        fi
    fi
    keep["$key"]=1
    printf '%s\t%s\n' "$img" "$thumb"
done < <(find "$DIR" -maxdepth 1 -type f \( -iname '*.png' -o -iname '*.jpg' -o -iname '*.jpeg' \
            -o -iname '*.webp' -o -iname '*.jxl' -o -iname '*.avif' \) -print0 | sort -z)

for thumb in "$CACHE"/*.jpg; do
    [ -e "$thumb" ] || continue
    [ -n "${keep["$(basename "$thumb")"]:-}" ] || rm -f "$thumb"
done
