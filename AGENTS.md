# Photorust agent notes

- Every new editing feature is added as a command in `src/command.rs` with a test in `tests/commands.rs`. The GUI and agents use the same core code.
- After a version bump, run `scripts/install.sh`: it replaces the installed app behind the taskbar pin and reloads the taskbar.
