#!/usr/bin/env bash
# Copies an image into the wallpapers folder and prints where it ended up.
# Usage: import-wallpaper.sh <folder> [image]   (without image: file chooser)
# Exit codes: 0 = imported (path on stdout), 3 = cancelled, 1 = error.
#
# An existing file with the same name is never overwritten: if it is the same
# image it is reused, otherwise the copy gets a new name ("name-2.png"...).
set -uo pipefail

DIR="${1:-$HOME/Pictures/Wallpapers}"
src="${2:-}"
mkdir -p "$DIR" || { echo "cannot create $DIR" >&2; exit 1; }

if [ -z "$src" ]; then
    filter="Images | *.png *.jpg *.jpeg *.webp *.jxl *.avif *.PNG *.JPG *.JPEG *.WEBP *.JXL *.AVIF"
    src="$(zenity --file-selection --title="Import wallpaper" --file-filter="$filter" 2> /dev/null)"
    [ -n "$src" ] || exit 3
fi

src="$(realpath -e -- "$src" 2> /dev/null)" || { echo "file not found" >&2; exit 1; }
case "${src,,}" in
    *.png|*.jpg|*.jpeg|*.webp|*.jxl|*.avif) ;;
    *) echo "unsupported format: $(basename -- "$src")" >&2; exit 1 ;;
esac

dir="$(realpath -- "$DIR")"
# Already in the folder: nothing to copy.
if [ "$(dirname -- "$src")" = "$dir" ]; then
    printf '%s\n' "$src"
    exit 0
fi

# hyprpaper's IPC cannot take a path with a comma.
name="$(basename -- "$src")"
name="${name//,/_}"
stem="${name%.*}"
ext="${name##*.}"

candidate="$dir/$name"
n=1
while [ -e "$candidate" ]; do
    if cmp -s -- "$src" "$candidate"; then
        printf '%s\n' "$candidate"
        exit 0
    fi
    n=$((n + 1))
    candidate="$dir/$stem-$n.$ext"
done

cp -n -- "$src" "$candidate" && [ -f "$candidate" ] || { echo "could not copy the image" >&2; exit 1; }
printf '%s\n' "$candidate"
