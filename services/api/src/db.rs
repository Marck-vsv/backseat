use sqlx::PgPool;
use uuid::Uuid;

pub async fn open_rooms(pool: &PgPool) -> sqlx::Result<Vec<(Uuid, String)>> {
    sqlx::query_as("SELECT id, code FROM rooms WHERE closed_at IS NULL")
        .fetch_all(pool)
        .await
}

/// Returns false if an open room already has this code.
pub async fn create_room(pool: &PgPool, id: Uuid, code: &str) -> sqlx::Result<bool> {
    sqlx::query("INSERT INTO rooms (id, code) VALUES ($1, $2) ON CONFLICT DO NOTHING")
        .bind(id)
        .bind(code)
        .execute(pool)
        .await
        .map(|result| result.rows_affected() == 1)
}

pub async fn close_rooms(pool: &PgPool, ids: &[Uuid]) -> sqlx::Result<()> {
    sqlx::query("UPDATE rooms SET closed_at = now() WHERE id = ANY($1)")
        .bind(ids)
        .execute(pool)
        .await
        .map(drop)
}
