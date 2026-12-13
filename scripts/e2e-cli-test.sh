#!/usr/bin/env bash
# End-to-end test script for unifs-cli using the local provider.
# Runs every CLI command as a regular user would, step by step.
# Usage: ./scripts/e2e-cli-test.sh
set -euo pipefail

BIN="./target/debug/unifs-cli"
DATA_DIR="/tmp/unifs-e2e-script-$$"
PASS="testpass123"

cleanup() {
    rm -rf "$DATA_DIR"
}
trap cleanup EXIT

echo "============================================================"
echo "unifs-cli end-to-end test (local provider)"
echo "============================================================"

# ------------------------------------------------------------------
# 1. connect-account local
# ------------------------------------------------------------------
echo ""
echo "--- 1. connect-account local ---"
"$BIN" --data-dir "$DATA_DIR" connect-account local

# ------------------------------------------------------------------
# 2. create-vault
# ------------------------------------------------------------------
echo ""
echo "--- 2. create-vault ---"
"$BIN" --data-dir "$DATA_DIR" create-vault "$PASS" encrypted

# ------------------------------------------------------------------
# 3. unlock-vault
# ------------------------------------------------------------------
echo ""
echo "--- 3. unlock-vault ---"
"$BIN" --data-dir "$DATA_DIR" unlock-vault "$PASS"

# ------------------------------------------------------------------
# 4. session-state (should be Unlocked)
# ------------------------------------------------------------------
echo ""
echo "--- 4. session-state ---"
"$BIN" --data-dir "$DATA_DIR" session-state

# ------------------------------------------------------------------
# 5. folder (root, should be empty)
# ------------------------------------------------------------------
echo ""
echo "--- 5. folder root (empty) ---"
"$BIN" --data-dir "$DATA_DIR" folder

# ------------------------------------------------------------------
# 6. create-folder (root)
# ------------------------------------------------------------------
echo ""
echo "--- 6. create-folder Photos ---"
"$BIN" --data-dir "$DATA_DIR" create-folder Photos

# ------------------------------------------------------------------
# 7. create-folder with parent
# ------------------------------------------------------------------
echo ""
echo "--- 7. create-folder Vacation inside Photos ---"
"$BIN" --data-dir "$DATA_DIR" create-folder Vacation Photos

# ------------------------------------------------------------------
# 8. folder root (tree)
# ------------------------------------------------------------------
echo ""
echo "--- 8. folder root (tree) ---"
"$BIN" --data-dir "$DATA_DIR" folder

# ------------------------------------------------------------------
# 9. folder Photos (tree)
# ------------------------------------------------------------------
echo ""
echo "--- 9. folder Photos ---"
"$BIN" --data-dir "$DATA_DIR" folder Photos

# ------------------------------------------------------------------
# 10. folder NonExistent (error case)
# ------------------------------------------------------------------
echo ""
echo "--- 10. folder NonExistent (error) ---"
set +e
"$BIN" --data-dir "$DATA_DIR" folder NonExistent
set -e

# ------------------------------------------------------------------
# 11. upload-files to root
# ------------------------------------------------------------------
echo ""
echo "--- 11. upload-files to root ---"
echo "hello world" > /tmp/e2e-test-file.txt
"$BIN" --data-dir "$DATA_DIR" upload-files /tmp/e2e-test-file.txt

# ------------------------------------------------------------------
# 12. upload-files to Photos
# ------------------------------------------------------------------
echo ""
echo "--- 12. upload-files to Photos ---"
echo "photo data" > /tmp/e2e-test-photo.txt
"$BIN" --data-dir "$DATA_DIR" upload-files /tmp/e2e-test-photo.txt --parent Photos

# ------------------------------------------------------------------
# 13. folder root (tree with files)
# ------------------------------------------------------------------
echo ""
echo "--- 13. folder root ---"
"$BIN" --data-dir "$DATA_DIR" folder

# ------------------------------------------------------------------
# 14. folder Photos
# ------------------------------------------------------------------
echo ""
echo "--- 14. folder Photos ---"
"$BIN" --data-dir "$DATA_DIR" folder Photos

# ------------------------------------------------------------------
# 15. download-file (from root, before any moves)
# ------------------------------------------------------------------
echo ""
echo "--- 15. download-file e2e-test-file.txt ---"
"$BIN" --data-dir "$DATA_DIR" download-file e2e-test-file.txt /tmp/e2e-downloaded.txt
cat /tmp/e2e-downloaded.txt
echo ""

# ------------------------------------------------------------------
# 16. file details
# ------------------------------------------------------------------
echo ""
echo "--- 16. file e2e-test-file.txt ---"
"$BIN" --data-dir "$DATA_DIR" file e2e-test-file.txt

# ------------------------------------------------------------------
# 17. rename
# ------------------------------------------------------------------
echo ""
echo "--- 17. rename e2e-test-file.txt to notes.txt ---"
"$BIN" --data-dir "$DATA_DIR" rename e2e-test-file.txt notes.txt

# ------------------------------------------------------------------
# 18. folder root (after rename)
# ------------------------------------------------------------------
echo ""
echo "--- 18. folder root (after rename) ---"
"$BIN" --data-dir "$DATA_DIR" folder

# ------------------------------------------------------------------
# 19. move notes.txt to Photos
# ------------------------------------------------------------------
echo ""
echo "--- 19. move notes.txt to Photos ---"
"$BIN" --data-dir "$DATA_DIR" move notes.txt Photos

# ------------------------------------------------------------------
# 20. folder Photos (after move)
# ------------------------------------------------------------------
echo ""
echo "--- 20. folder Photos (after move) ---"
"$BIN" --data-dir "$DATA_DIR" folder Photos

# ------------------------------------------------------------------
# 21. delete notes.txt (in Photos) - expected error:
#     name resolution only works in root folder
# ------------------------------------------------------------------
echo ""
echo "--- 21. delete notes.txt (in Photos, expected error) ---"
set +e
"$BIN" --data-dir "$DATA_DIR" delete notes.txt
set -e

# ------------------------------------------------------------------
# 22. delete e2e-test-photo.txt from Photos - expected error
# ------------------------------------------------------------------
echo ""
echo "--- 22. delete e2e-test-photo.txt from Photos (expected error) ---"
set +e
"$BIN" --data-dir "$DATA_DIR" delete e2e-test-photo.txt
set -e

# ------------------------------------------------------------------
# 23. folder Photos (files still there)
# ------------------------------------------------------------------
echo ""
echo "--- 23. folder Photos (files still there) ---"
"$BIN" --data-dir "$DATA_DIR" folder Photos

# ------------------------------------------------------------------
# 24. upload delete-me.txt to root, then delete it (works)
# ------------------------------------------------------------------
echo ""
echo "--- 24. upload e2e-delete-me.txt to root ---"
echo "to be deleted" > /tmp/e2e-delete-me.txt
"$BIN" --data-dir "$DATA_DIR" upload-files /tmp/e2e-delete-me.txt

echo ""
echo "--- 25. delete e2e-delete-me.txt from root ---"
"$BIN" --data-dir "$DATA_DIR" delete e2e-delete-me.txt

# ------------------------------------------------------------------
# 26. folder root (after delete)
# ------------------------------------------------------------------
echo ""
echo "--- 26. folder root (after delete) ---"
"$BIN" --data-dir "$DATA_DIR" folder

# ------------------------------------------------------------------
# 27. search
# ------------------------------------------------------------------
echo ""
echo "--- 27. search photo ---"
"$BIN" --data-dir "$DATA_DIR" search photo

# ------------------------------------------------------------------
# 28. settings
# ------------------------------------------------------------------
echo ""
echo "--- 28. settings ---"
"$BIN" --data-dir "$DATA_DIR" settings

# ------------------------------------------------------------------
# 29. storage-stats
# ------------------------------------------------------------------
echo ""
echo "--- 29. storage-stats ---"
"$BIN" --data-dir "$DATA_DIR" storage-stats

# ------------------------------------------------------------------
# 30. recovery-status
# ------------------------------------------------------------------
echo ""
echo "--- 30. recovery-status ---"
"$BIN" --data-dir "$DATA_DIR" recovery-status

# ------------------------------------------------------------------
# 31. accounts
# ------------------------------------------------------------------
echo ""
echo "--- 31. accounts ---"
"$BIN" --data-dir "$DATA_DIR" accounts

# ------------------------------------------------------------------
# 32. operations
# ------------------------------------------------------------------
echo ""
echo "--- 32. operations ---"
"$BIN" --data-dir "$DATA_DIR" operations

# ------------------------------------------------------------------
# 33. change-password
# ------------------------------------------------------------------
echo ""
echo "--- 33. change-password ---"
"$BIN" --data-dir "$DATA_DIR" change-password "$PASS" newpass456

# ------------------------------------------------------------------
# 34. unlock-vault with new password
# ------------------------------------------------------------------
echo ""
echo "--- 34. unlock-vault with new password ---"
"$BIN" --data-dir "$DATA_DIR" unlock-vault newpass456

# ------------------------------------------------------------------
# 35. set-encryption-default
# ------------------------------------------------------------------
echo ""
echo "--- 35. set-encryption-default plain ---"
"$BIN" --data-dir "$DATA_DIR" set-encryption-default plain

# ------------------------------------------------------------------
# 36. settings (after change)
# ------------------------------------------------------------------
echo ""
echo "--- 36. settings (after change) ---"
"$BIN" --data-dir "$DATA_DIR" settings

echo ""
echo "============================================================"
echo "All e2e tests completed successfully!"
echo "============================================================"
