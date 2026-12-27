#!/usr/bin/env bash
# Run with ImageMagick 7 after adding or replacing a Telegram upload.
# WebKitGTK can alias high-contrast edges when shrinking a 640px JPEG
# directly to a 36px account photo or a 64px picker option.
set -euo pipefail
cd "$(dirname "$0")/.."
mkdir -p public/telegram
for source in src-tauri/src/messaging/telegram/avatars/*.jpg; do
    name=$(basename "$source" .jpg)
    for size in 36 64 72 128; do
        magick "$source" -filter Lanczos -resize "${size}x${size}" -strip \
            -define webp:lossless=true "public/telegram/$name-$size.webp"
    done
done
