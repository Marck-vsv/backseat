//! Which version of the app each one installs. They live in the database, so that holding a bad
//! one does not restart the API, which would take everyone out of their rooms.

use backseat_api_types::Update;
use semver::Version;
use sqlx::PgPool;

use crate::decode;

pub const USAGE: &str = "usage: backseat-api release [add [--hold] VERSION URL SIGNATURE | hold VERSION | resume VERSION]";

/// The newest one that is not held, if it is newer than `current`.
pub async fn newer_than(pool: &PgPool, current: &Version) -> sqlx::Result<Option<Update>> {
    let releases: Vec<(String, String, String)> =
        sqlx::query_as("SELECT version, url, signature FROM app_releases WHERE NOT held")
            .fetch_all(pool)
            .await?;
    let newest = releases
        .into_iter()
        .filter_map(|release| Some((Version::parse(&release.0).ok()?, release)))
        .filter(|(version, _)| version > current)
        .max_by(|(one, _), (other, _)| one.cmp(other));
    Ok(newest.map(|(_, (version, url, signature))| Update {
        version,
        url,
        signature,
    }))
}

/// Runs `backseat-api release` and returns the list as it ends up.
pub async fn manage(pool: &PgPool, arguments: &[&str]) -> Result<String, String> {
    match arguments {
        [] => {}
        ["add", "--hold", version, url, signature] => {
            add(pool, version, url, signature.trim(), true).await?
        }
        ["add", version, url, signature] => {
            add(pool, version, url, signature.trim(), false).await?
        }
        ["hold", version] => set_held(pool, version, true).await?,
        ["resume", version] => set_held(pool, version, false).await?,
        _ => return Err(USAGE.into()),
    }
    list(pool).await.map_err(|e| e.to_string())
}

async fn add(
    pool: &PgPool,
    version: &str,
    url: &str,
    signature: &str,
    held: bool,
) -> Result<(), String> {
    Version::parse(version).map_err(|e| format!("{version} is not a version: {e}"))?;
    // The app refuses the update when they differ, so it is better to know here.
    if signed_version(signature).as_deref() != Some(version) {
        return Err(format!("the signature is not of version {version}"));
    }
    sqlx::query(
        "INSERT INTO app_releases (version, url, signature, held) VALUES ($1, $2, $3, $4)
         ON CONFLICT (version) DO UPDATE
         SET url = $2, signature = $3, held = app_releases.held OR $4",
    )
    .bind(version)
    .bind(url)
    .bind(signature)
    .bind(held)
    .execute(pool)
    .await
    .map(drop)
    .map_err(|e| e.to_string())
}

async fn set_held(pool: &PgPool, version: &str, held: bool) -> Result<(), String> {
    let result = sqlx::query("UPDATE app_releases SET held = $2 WHERE version = $1")
        .bind(version)
        .bind(held)
        .execute(pool)
        .await
        .map_err(|e| e.to_string())?;
    match result.rows_affected() {
        0 => Err(format!("there is no version {version}")),
        _ => Ok(()),
    }
}

async fn list(pool: &PgPool) -> sqlx::Result<String> {
    let releases: Vec<(String, bool, String)> =
        sqlx::query_as("SELECT version, held, url FROM app_releases ORDER BY created_at DESC")
            .fetch_all(pool)
            .await?;
    let lines = releases.iter().map(|(version, held, url)| {
        let state = if *held { "held" } else { "offered" };
        format!("{version}\t{state}\t{url}")
    });
    Ok(lines.collect::<Vec<_>>().join("\n"))
}

/// Tauri writes it in the comment that the signature covers.
fn signed_version(signature: &str) -> Option<String> {
    let text = String::from_utf8(decode(signature)?).ok()?;
    let comment = text
        .lines()
        .find_map(|line| line.strip_prefix("trusted comment: "))?;
    let version = comment
        .split('\t')
        .find_map(|field| field.strip_prefix("version:"))?;
    Some(version.into())
}
