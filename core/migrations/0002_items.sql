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

-- A complete state of an Item. The device chooses the ID, except for a Revision that the Core made. No right to
-- delete one or to change its content.
CREATE TABLE core.revisions (
  id               uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  item_id          uuid NOT NULL REFERENCES core.items (id) ON DELETE CASCADE,
  parent_id        uuid,
  -- Only after a merge by the Core: the Revision that a device sent.
  merged_parent_id uuid,
  encoding         text NOT NULL,
  content          text NOT NULL,
  deleted          boolean NOT NULL,
  -- What the Core answered to the device; NULL for a Revision that the Core made.
  outcome          text,
  -- Whether the state of the Item has what this Revision changed. Only then can it be the common ancestor of a merge.
  merged           boolean NOT NULL,
  author_id        uuid NOT NULL REFERENCES core.users (id) ON DELETE CASCADE,
  created_at       timestamptz NOT NULL DEFAULT now(),
  UNIQUE (item_id, id),
  FOREIGN KEY (item_id, parent_id) REFERENCES core.revisions (item_id, id),
  FOREIGN KEY (item_id, merged_parent_id) REFERENCES core.revisions (item_id, id)
);
ALTER TABLE core.revisions ENABLE ROW LEVEL SECURITY;
-- The policy of core.items limits the subquery to the Items of the User. EXISTS looks up one Item; IN would read all.
CREATE POLICY revisions_own ON core.revisions FOR ALL TO core_user
  USING (EXISTS (SELECT FROM core.items WHERE items.id = item_id))
  WITH CHECK (EXISTS (SELECT FROM core.items WHERE items.id = item_id) AND author_id = core.current_user_id());
GRANT SELECT, INSERT ON core.revisions TO core_user;
GRANT UPDATE (merged) ON core.revisions TO core_user;

-- The Item is written before its first Revision, hence the deferred reference.
ALTER TABLE core.items ADD FOREIGN KEY (id, current_revision_id) REFERENCES core.revisions (item_id, id)
  DEFERRABLE INITIALLY DEFERRED;

-- What the current Revision of an Item does not show although a device sent it. The open versions of one place and what the
-- current Revision shows there are a Conflict. No index on the texts: a long one would not fit into it.
CREATE TABLE core.conflict_versions (
  id                      uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  item_id                 uuid NOT NULL REFERENCES core.items (id) ON DELETE CASCADE,
  -- The order in which the Core received them.
  position                bigint GENERATED ALWAYS AS IDENTITY,
  -- The place: a field of an entry, the entry, a field of the Item, or without both the whole Item.
  entry_id                text,
  field                   text,
  -- What the version has at the place; NULL if it deletes it.
  content                 text,
  -- The latest Revision with this version. Its successor follows on from it.
  revision_id             uuid NOT NULL,
  -- NULL as long as the User has not decided.
  resolved_by_revision_id uuid,
  -- What the version costs in an answer: its texts, and about 256 bytes for the rest.
  bytes                   integer NOT NULL GENERATED ALWAYS AS (
    256 + octet_length(coalesce(content, '')) + octet_length(coalesce(entry_id, '')) + octet_length(coalesce(field, ''))
  ) STORED,
  UNIQUE (item_id, position),
  FOREIGN KEY (item_id, revision_id) REFERENCES core.revisions (item_id, id),
  FOREIGN KEY (item_id, resolved_by_revision_id) REFERENCES core.revisions (item_id, id)
);
ALTER TABLE core.conflict_versions ENABLE ROW LEVEL SECURITY;
CREATE POLICY conflict_versions_own ON core.conflict_versions FOR ALL TO core_user
  USING (EXISTS (SELECT FROM core.items WHERE items.id = item_id));
GRANT SELECT, INSERT ON core.conflict_versions TO core_user;
GRANT UPDATE (revision_id, resolved_by_revision_id) ON core.conflict_versions TO core_user;
