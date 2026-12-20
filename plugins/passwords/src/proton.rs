//! Proton Pass, through its command line tool `pass-cli`. You log in once with
//! `pass-cli login`; the session stays until `pass-cli logout`.

use super::{Error, Login};
use gtk::{gio, glib};
use serde_json::Value;

const CLI: &str = "pass-cli";

/// Runs `pass-cli` with `args`, and returns what it prints.
async fn run(args: &[&str]) -> Result<String, Error> {
    if glib::find_program_in_path(CLI).is_none() {
        return Err(Error::Missing(CLI));
    }
    let argv: Vec<&std::ffi::OsStr> = std::iter::once(CLI).chain(args.iter().copied()).map(AsRef::as_ref).collect();
    let flags = gio::SubprocessFlags::STDOUT_PIPE | gio::SubprocessFlags::STDERR_PIPE;
    let proc = gio::Subprocess::newv(&argv, flags).map_err(|e| Error::Failed(e.to_string()))?;
    let (out, err) = proc.communicate_utf8_future(None).await.map_err(|e| Error::Failed(e.to_string()))?;
    if proc.is_successful() {
        return Ok(out.map(Into::into).unwrap_or_default());
    }
    let err = err.map(String::from).unwrap_or_default();
    // shortcut: pass-cli has no exit code for "logged out", so we look at its message; use one if it gets one.
    let lower = err.to_lowercase();
    if lower.contains("authenticated") || lower.contains("login") {
        return Err(Error::LoggedOut);
    }
    Err(Error::Failed(err.lines().last().unwrap_or("pass-cli failed").trim().to_string()))
}

fn json(text: &str) -> Result<Value, Error> {
    serde_json::from_str(text).map_err(|e| Error::Failed(format!("pass-cli: {e}")))
}

/// Every login, from every vault. `item list` gives only ids and titles: no
/// usernames and no secrets.
pub async fn logins() -> Result<Vec<Login>, Error> {
    let vaults = json(&run(&["vault", "list", "--output", "json"]).await?)?;
    // Each vault takes seconds: read them all at once.
    let reads: Vec<_> = shares(&vaults)
        .into_iter()
        .map(|share| {
            let share = share.to_string();
            glib::spawn_future_local(async move {
                let args = ["item", "list", "--share-id", &share, "--filter-type", "login", "--filter-state", "active", "--output", "json"];
                Ok::<_, Error>(items(&json(&run(&args).await?)?))
            })
        })
        .collect();
    let mut all = Vec::new();
    for read in reads {
        all.extend(read.await.map_err(|e| Error::Failed(e.to_string()))??);
    }
    Ok(all)
}

/// One field of a login. pass-cli prints the bare value, and says an empty
/// field "does not exist".
async fn field(login: &Login, name: &str) -> Result<String, Error> {
    match run(&["item", "view", &format!("pass://{}/{}/{name}", login.share, login.id)]).await {
        Ok(out) => Ok(out.strip_suffix('\n').unwrap_or(&out).to_string()),
        Err(Error::Failed(why)) if why.contains("does not exist") => Ok(String::new()),
        Err(e) => Err(e),
    }
}

/// The login's username, else its email (Proton Pass has both), and its
/// password. They never go through a file or a command line.
pub async fn secrets(login: &Login) -> Result<(String, String), Error> {
    let password = field(login, "password").await?;
    let mut username = field(login, "username").await?;
    if username.is_empty() {
        username = field(login, "email").await?;
    }
    Ok((username, password))
}

/// The vaults' share ids, from `vault list`: `{"vaults": [{"name", "share_id"}]}`.
fn shares(v: &Value) -> Vec<&str> {
    let vaults = v["vaults"].as_array().map_or(&[][..], Vec::as_slice);
    vaults.iter().filter_map(|v| v["share_id"].as_str()).collect()
}

/// The logins, from `item list`: `{"items": [{"id", "share_id", "title", …}]}`.
fn items(v: &Value) -> Vec<Login> {
    let items = v["items"].as_array().map_or(&[][..], Vec::as_slice);
    items
        .iter()
        .filter_map(|i| {
            Some(Login { id: i["id"].as_str()?.into(), share: i["share_id"].as_str()?.into(), title: i["title"].as_str()?.into() })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Trimmed from pass-cli 1.x's `vault list` and `item list` (see their `VaultList` and `ItemSummary`).
    #[test]
    fn reads_vaults_and_logins() {
        let vaults = serde_json::json!({ "vaults": [{ "name": "Personal", "share_id": "s1" }, { "name": "no id" }] });
        assert_eq!(shares(&vaults), ["s1"]);
        let list = serde_json::json!({ "items": [
            { "id": "i1", "share_id": "s1", "vault_id": "v1", "state": "Active", "flags": [], "title": "GitHub", "item_type": "login" },
            { "title": "no id" },
        ], "folders": [] });
        let found = items(&list);
        assert_eq!(found.len(), 1);
        assert_eq!((found[0].id.as_str(), found[0].share.as_str(), found[0].title.as_str()), ("i1", "s1", "GitHub"));
    }
}
