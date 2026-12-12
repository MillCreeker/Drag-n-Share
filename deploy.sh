#!/usr/bin/env bash
# Build Drag-n-Share and push the build output to the DEV or PROD deploy repo.
# The deploy repo's GitHub Action then deploys it to the Hostinger VPS.
#
# Usage: ./deploy.sh dev|prod [--dry-run]
set -euo pipefail

TARGET="${1:-}"
DRY_RUN=false
[[ "${2:-}" == "--dry-run" ]] && DRY_RUN=true

case "$TARGET" in
    dev)
        REPO="https://github.com/MillCreeker/drag-n-share-dev.git"
        WEB_HOST="dev.drag-n-share.com"
        API_HOST="api-dev.drag-n-share.com"
        TRNS_HOST="trns-dev.drag-n-share.com"
        ;;
    prod)
        REPO="https://github.com/MillCreeker/drag-n-share-prod.git"
        WEB_HOST="drag-n-share.com"
        API_HOST="api.drag-n-share.com"
        TRNS_HOST="trns.drag-n-share.com"
        ;;
    *)
        echo "Usage: $0 dev|prod [--dry-run]" >&2
        exit 1
        ;;
esac

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
cd "$ROOT"
WORK="$ROOT/.deploy"

cleanup() { rm -rf "$WORK"; }
trap cleanup EXIT

if [[ "$TARGET" == "prod" ]]; then
    if [[ -n "$(git status --porcelain)" ]]; then
        echo "Working tree is not clean. Commit or stash before deploying to PROD." >&2
        exit 1
    fi
    read -r -p "Deploy to PROD (drag-n-share.com)? Type 'prod' to confirm: " answer
    [[ "$answer" == "prod" ]] || { echo "Aborted."; exit 1; }
fi

COMMIT="$(git rev-parse --short HEAD)"
GIT_NAME="$(git config user.name)"
GIT_EMAIL="$(git config user.email)"
DIRTY=""
[[ -n "$(git status --porcelain)" ]] && DIRTY="-dirty"

echo "==> Building ($COMMIT$DIRTY)"
cleanup
mkdir -p "$WORK"
MSYS_NO_PATHCONV=1 docker build -f deploy/Dockerfile.build --output .deploy/build .

echo "==> Assembling deploy repo"
OUT="$WORK/repo"
mkdir -p "$OUT/bin" "$OUT/web"
cp -r deploy/runtime/. "$OUT/"
cp "$WORK/build/api" "$WORK/build/transmittor" "$OUT/bin/"
cp -r "$WORK/build/web/.output" "$OUT/web/"
sed -i \
    -e "s/__WEB_HOST__/$WEB_HOST/" \
    -e "s/__API_HOST__/$API_HOST/" \
    -e "s/__TRNS_HOST__/$TRNS_HOST/" \
    "$OUT/.github/workflows/deploy.yml"
cat > "$OUT/DEPLOY_INFO" <<EOF
target:  $TARGET
source:  MillCreeker/Drag-n-Share@$COMMIT$DIRTY
built:   $(date -u +%Y-%m-%dT%H:%M:%SZ)
web:     https://$WEB_HOST
EOF

cd "$OUT"
git init -q -b main
git config core.autocrlf false
git add -A
git -c user.name="$GIT_NAME" -c user.email="$GIT_EMAIL" \
    commit -q -m "Deploy $COMMIT$DIRTY to $TARGET"

if $DRY_RUN; then
    echo "==> Dry run: would force-push to $REPO. Contents:"
    git ls-files | grep -v '^web/.output/' ; echo "web/.output/ ($(git ls-files web/.output | wc -l) files)"
    exit 0
fi

echo "==> Pushing to $REPO"
git push --force "$REPO" main
echo "==> Done. Watch the deploy: ${REPO%.git}/actions"
