-- The Admin chooses the disk of the Backup in the Superapp (ADR 0018). The Core only leaves a wish here. The service passes
-- it to the disk helper of the Pi, and reports the disks and the answer.
ALTER TABLE core.backup_state
  ADD COLUMN disk_requested_at      timestamptz,
  -- NULL asks only for a new list.
  ADD COLUMN requested_disk_id      text CHECK (length(requested_disk_id) <= 64),
  -- The request that `disk_request_error` answers. After a new wish it is an older one.
  ADD COLUMN disk_answered_request  timestamptz,
  ADD COLUMN disk_request_error     text,
  ADD COLUMN disks                  jsonb NOT NULL DEFAULT '[]',
  ADD COLUMN chosen_disk_id         text,
  -- As the disk was called when it was connected last.
  ADD COLUMN chosen_disk_name       text,
  -- After the choice or the last Backup, never newer: to ask the disk again and again would keep it mounted.
  ADD COLUMN chosen_disk_free_bytes bigint;
-- The service has the right to change the whole table already.
GRANT UPDATE (disk_requested_at, requested_disk_id) ON core.backup_state TO core_user;
