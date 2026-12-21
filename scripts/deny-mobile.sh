#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
targets=$(awk '$1=="#" && $2=="mobile-target" {print $3}' deny.toml)
[[ $(echo "$targets" | sort -u | wc -l) -eq 3 ]] || exit 1
for target in $targets; do
    echo "Checking $target"
    cargo deny --offline --locked --manifest-path crates/veildraft-mobile/Cargo.toml \
        --config deny.toml --target "$target" check
    tree=$(cargo tree --locked --offline --target "$target" -p veildraft-mobile -e normal,build --prefix none)
    if grep -E '^(pdfium-render|lopdf|tauri|uniffi[^ ]*) ' <<<"$tree"; then
        echo "Unexpected desktop or binding dependency for $target" >&2
        exit 1
    fi
done
