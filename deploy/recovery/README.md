# Encrypted off-host recovery

Optional operations templates for Linux systemd hosts and macOS. Core itself uses no external backup program. These scripts require age, OpenSSH and a local administrator on each side.

1. Generate a dedicated age identity on the recovery device. Select a key type supported by both installed versions. Store the identity separately from the service and keep an offline recovery copy. Supply only the public recipient line to the VM at /etc/collab-recovery/recipient. Never put keys in a repository.
2. Install snapshot and export as root-owned executable files in /etc/collab-recovery. Install the two template units under /etc/systemd/system. They expect a collab-NAME account, a collab@NAME service and a collab-gateway service. Create /var/lib/collab-recovery/NAME with owner collab-NAME, group collab-pull and mode 2750. The setgid directory gives the pull account read-only access to ciphertext. Enable collab-backup@NAME.timer and start collab-backup@NAME.service once. The timer keeps the latest encrypted copy on the host.
3. Give the dedicated pull account only a restricted, forced-command public key with `restrict,command="/etc/collab-recovery/export"`. Keep its authorized_keys root-controlled. Disable password login. Use a separate pull account per trust domain if needed.
4. On the recovery Mac, use a private directory containing pull installed as pull-job, the age executable, identity, pull SSH private key, known_hosts pinned independently, server (one SSH hostname), hosts (one NAME and HTTPS origin per line) and a backups directory. Use a user LaunchAgent to run the absolute path to pull-job hourly and at login. Test a failure notification and check last-ok after setup. Missed pulls while asleep or logged out may skip snapshots.
5. The Mac verifies decryption before accepting each ciphertext. Confirm the last-ok hash against the encrypted file. The retention filter removes copies more than 14 full days old when a new one arrives. Reserve space for database growth, WAL and encrypted snapshots. Use independent availability monitoring if this Mac is not always on.

## Restore drill

On a trusted recovery device, create an empty 0700 directory on protected storage. Decrypt the selected file with age to a new private database, verify its integrity, and run `collab restore NEW_NAME FILE --channel CHANNEL --port FREE_PORT`. Do not start it on a live network. Compare events, references, source approvals, grants, revocations and invitations to the authoritative state. Remove plaintext test copies after verification.

A snapshot contains credential hashes and all released content. Protect it. A restored database can re-enable revoked access. Reconcile or rotate credentials before exposing a restored service. Keep exactly one authoritative writer. Restore TLS, service settings and profiles separately. Before downgrading to a version without source policies, revoke every runner and pending source invite.
