# Updates

**SETTINGS → SYSTEM → CHECK FOR UPDATES** fetches the latest MAGI release and
the latest BaseOS release from GitHub. Both updates can be fetched in one
pass. It needs Wi-Fi, a writable card and at least 20% battery.

For MAGI, the updater downloads the payload for the panel it is running on,
verifies its SHA-256 checksum, unpacks it in `/tmp`, and installs the managed
files: `System/` and `Overlays/`, plus `Themes/_template.ini`. It does not
touch `Config/`, `Games/`, `Saves/`, `Screenshots/`, `BIOS/`, `Logs/` or your
own theme files.

For BaseOS, the updater finds the latest release, matches the device model
(for example `baseos-rg35xxsp-1.7.2.bosupd` on RG35XX SP), and downloads the
`.bosupd` to the root of the card. It is written through a temporary file and
renamed into place. BaseOS applies it on the next boot and removes the payload.

When the screen says **UPDATE READY**, press **A** to restart. MAGI's new
version is used after the reboot, and BaseOS installs its update during boot.
If anything fails, the screen shows the reason and **B** returns to SETTINGS;
files already written stay valid, so the update can be retried.

Each file is written through the same temp-file-and-rename path as the rest of
MAGI. Do not power off while the install is running.
