-- Items of all Modules with their Revisions, and what the sync needs (ADR 0002, 0008, 0016).

-- The last change number of a User. Every change to an Item of the User takes the next number and holds the lock of this
-- row until its transaction ends. So the numbers become visible in their order, and a device that asks for everything
-- after a number misses nothing. A sequence cannot do that: two transactions can end in another order.
CREATE TABLE core.change_counters (
  user_id     uuid PRIMARY KEY REFERENCES core.users (id) ON DELETE CASCADE,
  last_change bigint NOT NULL
);
ALTER TABLE core.change_counters ENABLE ROW LEVEL SECURITY;
CREATE POLICY change_counters_own ON core.change_counters FOR ALL TO core_user
  USING (user_id = core.current_user_id());
GRANT SELECT, INSERT ON core.change_counters TO core_user;
GRANT UPDATE (last_change) ON core.change_counters TO core_user;

-- The device chooses the ID.
CREATE TABLE core.items (
  id                  uuid PRIMARY KEY,
  owner_id            uuid NOT NULL REFERENCES core.users (id) ON DELETE CASCADE,
  module              text NOT NULL,
  item_type           text NOT NULL,
  current_revision_id uuid NOT NULL,
  -- The number of the last change to this Item, its Revisions or its Conflicts.
  change_number       bigint NOT NULL,
  UNIQUE (owner_id, change_number)
);
ALTER TABLE core.items ENABLE ROW LEVEL SECURITY;
CREATE POLICY items_own ON core.items FOR ALL TO core_user USING (owner_id = core.current_user_id());
GRANT SELECT, INSERT ON core.items TO core_user;
GRANT UPDATE (current_revision_id, change_number) ON core.items TO core_user;

-- A complete state of an Item. The device chooses the ID. No right to change or delete one.
CREATE TABLE core.revisions (
  id         uuid PRIMARY KEY,
  item_id    uuid NOT NULL REFERENCES core.items (id) ON DELETE CASCADE,
  parent_id  uuid,
  encoding   text NOT NULL,
  content    text NOT NULL,
  deleted    boolean NOT NULL,
  author_id  uuid NOT NULL REFERENCES core.users (id) ON DELETE CASCADE,
  created_at timestamptz NOT NULL DEFAULT now(),
  UNIQUE (item_id, id),
  FOREIGN KEY (item_id, parent_id) REFERENCES core.revisions (item_id, id)
);
ALTER TABLE core.revisions ENABLE ROW LEVEL SECURITY;
-- The policy of core.items limits the subquery to the Items of the User.
CREATE POLICY revisions_own ON core.revisions FOR ALL TO core_user
  USING (item_id IN (SELECT id FROM core.items))
  WITH CHECK (item_id IN (SELECT id FROM core.items) AND author_id = core.current_user_id());
GRANT SELECT, INSERT ON core.revisions TO core_user;

-- The Item is written before its first Revision, hence the deferred reference.
ALTER TABLE core.items ADD FOREIGN KEY (id, current_revision_id) REFERENCES core.revisions (item_id, id)
  DEFERRABLE INITIALLY DEFERRED;

-- An open Conflict. Its versions are Revisions, in the order in which the Core received them.
CREATE TABLE core.conflicts (
  id      uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  item_id uuid NOT NULL UNIQUE REFERENCES core.items (id) ON DELETE CASCADE
);
ALTER TABLE core.conflicts ENABLE ROW LEVEL SECURITY;
CREATE POLICY conflicts_own ON core.conflicts FOR ALL TO core_user USING (item_id IN (SELECT id FROM core.items));
GRANT SELECT, INSERT ON core.conflicts TO core_user;

CREATE TABLE core.conflict_versions (
  conflict_id uuid NOT NULL REFERENCES core.conflicts (id) ON DELETE CASCADE,
  position    bigint GENERATED ALWAYS AS IDENTITY,
  revision_id uuid NOT NULL UNIQUE REFERENCES core.revisions (id) ON DELETE CASCADE,
  PRIMARY KEY (conflict_id, position)
);
ALTER TABLE core.conflict_versions ENABLE ROW LEVEL SECURITY;
CREATE POLICY conflict_versions_own ON core.conflict_versions FOR ALL TO core_user
  USING (conflict_id IN (SELECT id FROM core.conflicts));
GRANT SELECT, INSERT ON core.conflict_versions TO core_user;
GRANT UPDATE (revision_id) ON core.conflict_versions TO core_user;
