#!/usr/bin/env bash
# A sample for generic nesting in shell scripts. It is clean for
# `shfmt -i 4 -ci`, which indents case items as Emacs's sh-mode does.

set -euo pipefail

usage() {
    echo "usage: $0 [-v] FILE..." >&2
    exit 2
}

verbose=0
while getopts "vh" opt; do
    case "$opt" in
        v) verbose=1 ;;
        h)
            usage
            ;;
        *)
            echo "unknown option" >&2
            usage
            ;;
    esac
done
shift $((OPTIND - 1))

for file in "$@"; do
    if [[ ! -f "$file" ]]; then
        echo "missing: $file" >&2
        continue
    elif [[ "$verbose" -eq 1 ]]; then
        echo "checking $file"
    else
        :
    fi
    count=$(grep -c "TODO" "$file" || true)
    if ((count > 0)) &&
        [[ "$verbose" -eq 1 ]]; then
        echo "$file: $count"
    fi
done

find . -name '*.sh' -type f |
    sort |
    while read -r path; do
        printf '%s\n' "$path"
    done

curl --fail --silent --show-error \
    --location \
    --output /dev/null \
    "https://example.com/" || echo "offline"

(
    cd /tmp
    ls
)

{
    echo "grouped"
    echo "output"
} >/dev/null

cat <<EOF
A heredoc keeps
    its lines as they are.
EOF

message="a string
  that spans lines"
echo "$message"
