CREATE TABLE app_releases (
    version text PRIMARY KEY,
    url text NOT NULL,
    signature text NOT NULL,
    held boolean NOT NULL DEFAULT false,
    created_at timestamptz NOT NULL DEFAULT now()
);
