#!/usr/bin/env bash
# Tells a workflow whether the pull request changes one of the given paths (Markdown does not count): relevant=true|false.
# The checks of the parts are required for a merge. A workflow with a `paths:` filter would never report them, and the
# pull request would wait forever; a skipped job counts as passed. Needs a checkout with fetch-depth 2.
# Any doubt counts as a change: another event, a failed comparison, a change to this script.
set -u
relevant=true
if [ "$GITHUB_EVENT_NAME" = pull_request ] \
  && git diff --quiet HEAD^1 HEAD -- "$@" tools/pull_request_changes.sh ':(exclude,glob)**/*.md'; then
  relevant=false
fi
echo "relevant=$relevant" | tee -a "$GITHUB_OUTPUT"
