#!/usr/bin/env bash
# Git hook installer: logic lives in src/bin/install-git-hooks.rs.
# This script only forwards so docs / existing callers keep the same path.
set -euo pipefail
exec cargo run --quiet --bin install-git-hooks -- "$@"
