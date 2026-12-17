#!/usr/bin/env bash
# Applies pending database migrations, then deploys the cloud service.
set -euo pipefail
cd "$(dirname "$0")"
npx --yes wrangler d1 migrations apply chat-app-cloud --remote
npx --yes wrangler deploy
