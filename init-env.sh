#!/usr/bin/env bash
# Creates the root .env with random local dev secrets (read by docker-compose.yml). Keeps an existing .env.
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")"

if [[ -f .env ]]; then
    echo ".env already exists, nothing to do."
    exit 0
fi

rand() { LC_ALL=C tr -dc A-Za-z0-9 < /dev/urandom | head -c "$1"; }

cat > .env <<EOF
DATABASE_PASSWORD=$(rand 32)
JWT_KEY=$(rand 48)
EOF
echo "Created .env"
