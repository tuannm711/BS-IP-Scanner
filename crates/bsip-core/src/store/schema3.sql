-- The type that the user chose, as the code of a kind. Empty means that the app decides.
ALTER TABLE device ADD COLUMN kind TEXT NOT NULL DEFAULT '';
