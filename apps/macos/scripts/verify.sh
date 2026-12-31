#!/usr/bin/env bash
# Proves today's Mac app through its real menu and saves the evidence. See
# .claude/skills/verify-turnlilt/SKILL.md for how to read and extend it.
#
#   apps/macos/scripts/verify.sh doctor              # read-only check of this Mac and the last build
#   apps/macos/scripts/verify.sh build               # build and sign both apps
#   apps/macos/scripts/verify.sh run                 # build, run the core, speech, capture and app tests, then every journey
#   apps/macos/scripts/verify.sh run <name...>       # build, then run the named journeys
#   apps/macos/scripts/verify.sh faults [name...]    # prove that the tests and journeys catch planted faults
#   apps/macos/scripts/verify.sh faults -            # the same, with the names from standard input
#   apps/macos/scripts/verify.sh self-test           # prove that cleanup, capture and count checks work
#   apps/macos/scripts/verify.sh list                # journey, group and fault names
#   apps/macos/scripts/verify.sh ci-commands         # what ci.yml runs on a Mac, for ci-commands.txt
#
# Only a complete run records the results that can stand in for a hosted macOS job.
#
# Journeys in the group @unlocked need an unlocked screen. Those in @any-screen do not.
#
# Exit codes: 0 pass, 1 the build, a test or a journey failed or a fault was missed, 2 environment
# problem (never a pass), 64 wrong usage, 128 plus the signal number when interrupted.
set -euo pipefail

root=$(cd "$(dirname "$0")/../../.." && pwd)
runner="$root/apps/macos/Verify/verify.mjs"

case "${1:-}" in
  doctor | build | run | faults | self-test) ;;
  *) exec node "$runner" "$@" ;; # list and usage need no session
esac

# One UI session per user, across worktrees. The kernel drops the lock when the runner exits,
# even after SIGKILL. node inherits descriptor 9 and does not pass it to its children.
TURNLILT_VERIFY_TMP=$(getconf DARWIN_USER_TEMP_DIR)
export TURNLILT_VERIFY_TMP
exec 9>>"${TURNLILT_VERIFY_TMP}turnlilt-verify.lock"
if ! /usr/bin/lockf -s -t 0 9; then
  echo "ENVIRONMENT: another verification session is running; wait for it to finish" >&2
  exit 2
fi
exec node "$runner" "$@"
