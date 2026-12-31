//! Looks for a newer version of the app and installs it. The API says which one, and only what
//! our key signed is installed.

use std::sync::Mutex;
use std::time::Duration;

use serde::Serialize;
use tauri::{AppHandle, Manager, State};
use tauri_plugin_updater::{Error, Update, UpdaterExt};

use crate::Current;

/// The same address that `src/server.ts` uses.
const SERVER: &str = match option_env!("VITE_SERVER") {
    Some(server) => server,
    None => "http://127.0.0.1:5173",
};
const SEARCH_TIMEOUT: Duration = Duration::from_secs(15);
const DOWNLOAD_TIMEOUT: Duration = Duration::from_secs(600);

/// Codes that the interface translates.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Problem {
    Unreachable,
    /// Someone is transmitting, and the installer closes the app.
    Transmitting,
    /// Not signed by us, or Windows did not open it.
    Refused,
}

impl From<Error> for Problem {
    fn from(error: Error) -> Self {
        match error {
            Error::Reqwest(_) | Error::Network(_) | Error::ReleaseNotFound => Self::Unreachable,
            _ => Self::Refused,
        }
    }
}

/// Ready to install.
#[derive(Default)]
pub struct Downloaded(Mutex<Option<(Update, Vec<u8>)>>);

async fn newer(app: &AppHandle) -> Result<Option<Update>, Problem> {
    let endpoint = format!("{SERVER}/api/updates/{{{{current_version}}}}");
    let endpoint = endpoint.parse().map_err(|_| Problem::Unreachable)?;
    let updater = app
        .updater_builder()
        .timeout(SEARCH_TIMEOUT)
        .endpoints(vec![endpoint])?
        .build()?;
    Ok(updater.check().await?)
}

/// Says the version to install, if there is one.
#[tauri::command]
pub async fn find_update(app: AppHandle) -> Result<Option<String>, Problem> {
    Ok(newer(&app).await?.map(|update| update.version))
}

/// Asks again which version it is, because the one found earlier may have been held since then.
/// Says if there was something to download.
#[tauri::command]
pub async fn download_update(app: AppHandle) -> Result<bool, Problem> {
    if app.state::<Current>().is_transmitting() {
        return Err(Problem::Transmitting);
    }
    let Some(mut update) = newer(&app).await? else {
        return Ok(false);
    };
    update.timeout = Some(DOWNLOAD_TIMEOUT);
    let installer = update.download(|_, _| {}, || {}).await?;
    let downloaded = app.state::<Downloaded>();
    *downloaded
        .0
        .lock()
        .expect("no panic while holding the lock") = Some((update, installer));
    Ok(true)
}

/// Closes the app when it works. The installer opens the new version.
#[tauri::command]
pub async fn install_update(
    current: State<'_, Current>,
    downloaded: State<'_, Downloaded>,
) -> Result<(), Problem> {
    let ready = downloaded
        .0
        .lock()
        .expect("no panic while holding the lock")
        .take();
    let (update, installer) = ready.ok_or(Problem::Refused)?;
    // Kept until the end, so that no transmission starts meanwhile.
    let _no_starts = current
        .starts
        .try_write()
        .map_err(|_| Problem::Transmitting)?;
    if current.is_transmitting() {
        return Err(Problem::Transmitting);
    }
    Ok(update.install(installer)?)
}
