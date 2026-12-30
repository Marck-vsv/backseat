CREATE TABLE rooms (
    id uuid PRIMARY KEY,
    code text NOT NULL,
    created_at timestamptz NOT NULL DEFAULT now(),
    closed_at timestamptz
);

CREATE UNIQUE INDEX rooms_open_code ON rooms (code) WHERE closed_at IS NULL;
