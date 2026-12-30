#!/usr/bin/env bash
# PreToolUse on Edit|Write: files only tools write.
f=$(jq -r '.tool_input.file_path // empty')
f="${f//\\//}"  # Windows paths
case "$f" in
  */Cargo.lock | Cargo.lock)
    echo "Cargo.lock is written by cargo: use \`cargo add\`, \`cargo remove\` or \`cargo update\`, not an edit." >&2
    exit 2 ;;
esac
exit 0
