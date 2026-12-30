#!/usr/bin/env bash
# PostToolUse on Edit|Write: format a Rust file Claude just changed, and hand back what cannot be parsed.
f=$(jq -r '.tool_input.file_path // empty')
case "$f" in *.rs) ;; *) exit 0 ;; esac
cd "${CLAUDE_PROJECT_DIR:-.}" || exit 0
command -v rustfmt >/dev/null || exit 0  # no Rust here is not Claude's to fix
if ! out=$(rustfmt --edition 2024 "$f" 2>&1); then
  echo "rustfmt cannot format $f:" >&2
  echo "$out" >&2
  exit 2
fi
exit 0
