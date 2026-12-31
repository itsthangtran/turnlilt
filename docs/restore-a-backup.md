# Go back to a backup

When this version opens a profile from an earlier one, it keeps a copy of the old data beside the new data, in a file such as `turnlilt.sqlite3.v2-backup`, named after the old version. An older profile gets one copy for each version it passes. It never replaces an existing file. If the name is taken, a number follows it, as in `turnlilt.sqlite3.v1-backup-2`. The copies stay until you delete a meeting. They still have its words, so they go with it, and after that there is no way back to the earlier version.

To go back to a backup, quit Turnlilt first. Set `profile` to the profile folder and `backup` to the name of the copy, then run the block below. Without `--profile`, the folder is `com.itsthangtran.turnlilt` in `Library/Application Support` of your home folder. The block moves the current store and its `-journal`, `-wal` and `-shm` files into a new folder and puts the backup in their place. **Never copy a backup over the store while one of those files is still there.** SQLite can then mix newer data into the backup without any error.

```sh
(
  set -e
  cd "$profile"
  test -f "$backup"
  newer=$(mktemp -d ./newer-store.XXXXXX)
  for file in turnlilt.sqlite3 turnlilt.sqlite3-journal turnlilt.sqlite3-wal turnlilt.sqlite3-shm; do
    if [ -e "$file" ]; then mv "$file" "$newer/"; fi
  done
  cp "$backup" turnlilt.sqlite3
)
```

The next start updates the restored store again. Recordings stay in the `media` folder. To undo the restore, quit Turnlilt, delete the same four files from the profile and move everything in the `newer-store` folder back, all together. Turnlilt never looks into that folder, so a meeting that you delete later stays in it.
