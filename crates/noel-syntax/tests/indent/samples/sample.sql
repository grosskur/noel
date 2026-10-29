-- A sample for generic nesting in SQL, in the layout of
-- `pg_format -s2 -g -u1`.

CREATE TABLE shelf (
  id bigint PRIMARY KEY,
  name text NOT NULL,
  created_at timestamptz NOT NULL DEFAULT now(),
  UNIQUE (name),
  CONSTRAINT name_length CHECK (length(name) < 100)
);

INSERT INTO shelf (id, name)
  VALUES (1, 'wood'), (2, 'metal');

UPDATE
  shelf
SET
  name = upper(name),
  created_at = now()
WHERE
  id = 1
  AND name <> '';

WITH counts AS (
  SELECT
    s.name,
    count(*) AS books
  FROM
    shelf s
    JOIN book b ON b.shelf_id = s.id
  WHERE
    b.title IS NOT NULL
  GROUP BY
    s.name
),
ranked AS (
  SELECT
    name,
    books
  FROM
    counts
)
SELECT
  name,
  CASE WHEN books > 10 THEN
    'many'
  WHEN books > 0 THEN
    'some'
  ELSE
    'none'
  END AS amount
FROM
  ranked
WHERE
  name IN (
    SELECT
      name
    FROM
      shelf)
GROUP BY
  name,
  books
HAVING
  count(*) > 1
ORDER BY
  books DESC
LIMIT 20;

DELETE FROM shelf
WHERE id > 100;

CREATE VIEW big_shelves AS
SELECT
  *
FROM
  shelf
WHERE
  id > 10;
