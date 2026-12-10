-- Hosted multi-user ownership, durable serverless generation jobs, and stateless authoring history.
-- Private V2 generation packs live in S3 under ADR 0026; there is no generation SQL schema.

-- Binds each hosted map to its authenticated Auth0 subject.
CREATE TABLE IF NOT EXISTS map.owners (
  map_id uuid PRIMARY KEY,
  subject text NOT NULL,
  created_at timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX IF NOT EXISTS map_owners_subject ON map.owners(subject, created_at DESC);

-- Durable serverless generation job state and stage-group resume pointers.
CREATE TABLE IF NOT EXISTS map.jobs (
  job_id uuid PRIMARY KEY,
  subject text NOT NULL,
  map_id uuid,
  parent_map_id uuid,
  parent_revision uuid,
  kind text NOT NULL,
  status text NOT NULL CHECK (status IN ('queued', 'running', 'succeeded', 'failed', 'canceled')),
  stage_through integer NOT NULL DEFAULT 0,
  target_through integer NOT NULL DEFAULT 0,
  published_map_id uuid,
  published_revision uuid,
  execution_arn text,
  request jsonb NOT NULL,
  error text,
  attempt integer NOT NULL DEFAULT 0,
  created_at timestamptz NOT NULL DEFAULT now(),
  updated_at timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX IF NOT EXISTS map_jobs_subject ON map.jobs(subject, created_at DESC);
CREATE INDEX IF NOT EXISTS map_jobs_map ON map.jobs(map_id) WHERE map_id IS NOT NULL;

-- Stateless real-scale terrain stroke undo/redo across cold Lambda invocations.
CREATE TABLE IF NOT EXISTS map.terrain_history (
  map_id uuid NOT NULL,
  revision uuid NOT NULL,
  sequence integer NOT NULL,
  undone boolean NOT NULL DEFAULT false,
  patch bytea NOT NULL,
  created_at timestamptz NOT NULL DEFAULT now(),
  PRIMARY KEY (map_id, revision, sequence),
  FOREIGN KEY (map_id, revision) REFERENCES map.revisions ON DELETE CASCADE
);
