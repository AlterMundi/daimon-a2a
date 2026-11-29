#!/bin/sh
# Standalone secret scan fallback. The canonical scanner is
# `cargo xtask secrets`; this script mirrors its headline patterns for
# environments without a Rust toolchain. It excludes itself and the git
# hook, which must name the patterns they search for.
set -u

ROOT=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)

if grep -RInE \
    --exclude-dir=.git \
    --exclude-dir=target \
    --exclude=secret-scan.sh \
    --exclude=pre-commit \
    -e '-----BEGIN (RSA |OPENSSH )?PRIVATE KEY-----' \
    -e 'gh[pou]_[A-Za-z0-9]{20,}' \
    -e 'github_pat_[A-Za-z0-9_]{20,}' \
    -e 'AKIA[0-9A-Z]{16}' \
    -e 'xox[bp]-[A-Za-z0-9-]{10,}' \
    "$ROOT"
then
    echo "secret-scan: credential-shaped strings found (see above)" >&2
    exit 1
fi

echo "secret-scan: no findings"
