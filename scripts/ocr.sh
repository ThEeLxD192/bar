#!/usr/bin/env bash
# Text from a screen region (OCR): select an area, its text goes to the
# clipboard and a notification shows what was copied.
#
#   ocr.sh [delay-seconds]
#
# Used by the screenshot menu (Super+S) and by Super+Shift+S. Needs grim,
# slurp, wl-copy and tesseract with the eng and spa data
# (tesseract-data-eng, tesseract-data-spa).
#
# Screen text is small for tesseract (it expects ~300 DPI), so the region is
# captured at 3x: without that it reads almost nothing.

set -u

delay=${1:-0}
langs=${OCR_LANGS:-spa+eng}
notify() { notify-send --app-name=OCR --icon=scanner "$@"; }

sleep "$delay"

# Esc or a right click in slurp cancels: nothing to do.
region=$(slurp) || exit 0

text=$(grim -g "$region" -s 3 -t png - | tesseract - - -l "$langs" 2>/dev/null)
if [ "${PIPESTATUS[0]}" -ne 0 ]; then
    notify --urgency=critical "OCR failed" "Could not capture the region."
    exit 1
fi

# tesseract ends with a form feed and blank lines. Drop trailing spaces and
# leading blank lines here; $( ) drops the trailing ones.
text=$(printf '%s' "$text" | tr -d '\f' | sed -e 's/[[:space:]]*$//' -e '/./,$!d')

if [ -z "${text//[[:space:]]/}" ]; then
    notify "No text found" "Try a larger area, or text with more contrast."
    exit 0
fi

printf '%s' "$text" | wl-copy

lines=$(printf '%s\n' "$text" | wc -l)
preview=$(printf '%s' "$text" | head -c 300)
[ "${#text}" -gt 300 ] && preview="$preview…"
notify "Text copied ($lines line$([ "$lines" -ne 1 ] && echo s))" "$preview"
