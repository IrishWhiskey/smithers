#!/usr/bin/env bash
set -euo pipefail

TASKS_DIR="$(cd "$(dirname "$0")/tasks" && pwd)"

for task in "$TASKS_DIR"/[0-9][0-9]-*.md; do
  name="$(basename "$task")"
  [[ "$name" == 00-* ]] && continue
  echo ""
  echo "========================================"
  echo "  Running: $name"
  echo "========================================"
  echo ""
  claude --dangerously-skip-permissions --output-format text -p "$(cat "$task")"
  echo ""
  echo "  Completed: $name"
  echo "----------------------------------------"
done

echo ""
echo "All tasks completed."
