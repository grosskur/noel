-- Schema and reporting queries for the task tracker.
CREATE TABLE projects (
  id bigserial PRIMARY KEY,
  name varchar(200) NOT NULL,
  archived boolean NOT NULL DEFAULT FALSE,
  created_at timestamptz NOT NULL DEFAULT now()
);

CREATE TABLE members (
  id bigserial PRIMARY KEY,
  login text NOT NULL UNIQUE,
  display_name text,
  joined_on date NOT NULL
);

CREATE TABLE tasks (
  id bigserial PRIMARY KEY,
  project_id bigint NOT NULL REFERENCES projects (id) ON DELETE CASCADE,
  assignee_id bigint REFERENCES members (id),
  title text NOT NULL,
  done boolean NOT NULL DEFAULT FALSE,
  estimate numeric(6, 2),
  priority int NOT NULL DEFAULT 0,
  created_at timestamptz NOT NULL DEFAULT now(),
  closed_at timestamptz
);

CREATE INDEX tasks_project_idx ON tasks (project_id, done);

CREATE UNIQUE INDEX members_login_idx ON members (lower(login));

/* Tags are free-form labels; a task may have many. */
CREATE TABLE task_tags (
  task_id bigint NOT NULL REFERENCES tasks (id) ON DELETE CASCADE,
  tag text NOT NULL,
  PRIMARY KEY (task_id, tag)
);

INSERT INTO projects (name)
  VALUES ('Storage sync'), ('Billing'), ('It''s quoted');

INSERT INTO members (login, display_name, joined_on)
  VALUES ('mira', 'Mira Okafor', '2024-02-11'),
  ('dev', 'Dev Patel', '2025-06-30');

UPDATE
  tasks
SET
  done = TRUE,
  closed_at = now()
WHERE
  project_id = 1
  AND title LIKE 'Rotate%'
  AND closed_at IS NULL;

DELETE FROM task_tags
WHERE tag IN ('obsolete', 'wontfix');

-- Open tasks per project, with the share that is assigned.
SELECT
  p.name,
  count(*) AS open_tasks,
  count(t.assignee_id) AS assigned,
  round(100.0 * count(t.assignee_id) / nullif(count(*), 0), 1) AS pct_assigned
FROM
  projects p
  JOIN tasks t ON t.project_id = p.id
WHERE
  NOT t.done
  AND NOT p.archived
GROUP BY
  p.name
HAVING
  count(*) > 5
ORDER BY
  open_tasks DESC,
  p.name ASC
LIMIT 20;

-- Each member's busiest week.
WITH weekly AS (
  SELECT
    m.login,
    date_trunc('week', t.closed_at) AS week,
    count(*) AS closed
  FROM
    tasks t
    INNER JOIN members m ON m.id = t.assignee_id
  WHERE
    t.closed_at >= now() - interval '90 days'
  GROUP BY
    m.login,
    week
),
ranked AS (
  SELECT
    login,
    week,
    closed,
    rank() OVER (PARTITION BY login ORDER BY closed DESC) AS r
  FROM
    weekly
)
SELECT
  login,
  week,
  closed
FROM
  ranked
WHERE
  r = 1;

SELECT
  t.id,
  t.title,
  CASE WHEN t.priority >= 10 THEN
    'urgent'
  WHEN t.priority > 0 THEN
    'normal'
  ELSE
    'low'
  END AS bucket,
  coalesce(m.display_name, m.login, '(nobody)') AS assignee
FROM
  tasks t
  LEFT JOIN members m ON m.id = t.assignee_id
WHERE
  t.estimate BETWEEN 0.5 AND 8
  AND t.created_at > '2026-01-01'::date
ORDER BY
  t.created_at DESC;

CREATE VIEW open_tasks AS
SELECT
  *
FROM
  tasks
WHERE
  NOT done;

INSERT INTO members (login, display_name, joined_on)
  VALUES ('mira', 'Mira Okafor', '2024-02-11')
ON CONFLICT (login)
  DO UPDATE SET display_name = excluded.display_name;

-- SQLite: at most 500 tasks per project.
CREATE TRIGGER tasks_limit
BEFORE INSERT ON tasks
WHEN (SELECT count(*) FROM tasks WHERE project_id = NEW.project_id) >= 500
BEGIN
  SELECT RAISE(ABORT, 'task_limit');
END;

DROP TABLE IF EXISTS old_tasks;
