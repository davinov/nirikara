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

/// Every login, from every vault.
pub async fn logins() -> Result<Vec<Login>, Error> {
    let vaults = json(&run(&["vault", "list", "--output", "json"]).await?)?;
    let mut all = Vec::new();
    for vault in list(&vaults, "vaults") {
        let Some(share) = find(vault, "share_id") else { continue };
        // Without --show-secrets, pass-cli lists only titles: no username and no URLs.
        // It also prints the passwords; we drop them here, and fetch the one we type later.
        let args = ["item", "list", "--share-id", share, "--filter-type", "login", "--output", "json", "--show-secrets"];
        let items = json(&run(&args).await?)?;
        all.extend(list(&items, "items").iter().filter_map(|i| login(i, share)));
    }
    Ok(all)
}

/// The login's password. It never goes through a file or the command line.
pub async fn password(login: &Login) -> Result<String, Error> {
    let out = run(&["item", "view", &format!("pass://{}/{}/password", login.share, login.id)]).await?;
    Ok(out.strip_suffix('\n').unwrap_or(&out).to_string())
}

/// The array at the top, or under `key`.
fn list<'a>(v: &'a Value, key: &str) -> &'a [Value] {
    v.as_array().or_else(|| v.get(key)?.as_array()).map_or(&[], Vec::as_slice)
}

/// The first non-empty text under `key`, at any depth: pass-cli's JSON nests
/// the login's fields, and does not document where.
fn find<'a>(v: &'a Value, key: &str) -> Option<&'a str> {
    match v {
        Value::Object(map) => map
            .get(key)
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .or_else(|| map.values().find_map(|v| find(v, key))),
        Value::Array(a) => a.iter().find_map(|v| find(v, key)),
        _ => None,
    }
}

/// The first array of texts under `key`, at any depth.
fn texts(v: &Value, key: &str) -> Vec<String> {
    match v {
        Value::Object(map) => match map.get(key).and_then(Value::as_array) {
            Some(a) => a.iter().filter_map(|u| u.as_str().map(Into::into)).collect(),
            None => map.values().map(|v| texts(v, key)).find(|t| !t.is_empty()).unwrap_or_default(),
        },
        Value::Array(a) => a.iter().map(|v| texts(v, key)).find(|t| !t.is_empty()).unwrap_or_default(),
        _ => Vec::new(),
    }
}

fn login(item: &Value, share: &str) -> Option<Login> {
    Some(Login {
        id: find(item, "id").or_else(|| find(item, "item_id"))?.into(),
        share: find(item, "share_id").unwrap_or(share).into(),
        title: find(item, "title")?.into(),
        // Proton Pass has both: some logins only have an email.
        username: find(item, "username").or_else(|| find(item, "email")).unwrap_or_default().into(),
        urls: texts(item, "urls"),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_a_nested_login() {
        let items = serde_json::json!({ "items": [
            { "id": "i1", "content": { "title": "GitHub", "content": { "Login": {
                "username": "", "email": "me@example.com", "urls": ["https://github.com/login"] } } } },
            { "title": "no id" },
        ] });
        let found: Vec<Login> = list(&items, "items").iter().filter_map(|i| login(i, "s1")).collect();
        assert_eq!(found.len(), 1);
        let l = &found[0];
        assert_eq!((l.id.as_str(), l.share.as_str(), l.title.as_str()), ("i1", "s1", "GitHub"));
        assert_eq!(l.username, "me@example.com");
        assert_eq!(l.urls, ["https://github.com/login"]);
    }

    /// The shape of pass-cli's `Item`, with `--show-secrets`.
    #[test]
    fn reads_a_full_item() {
        let items = serde_json::json!({ "items": [{
            "id": "i1", "share_id": "s2", "vault_id": "v1", "state": "Active", "flags": [],
            "create_time": "2026-01-01T00:00:00", "modify_time": "2026-01-01T00:00:00",
            "content": { "title": "Proton", "note": "", "extra_fields": [],
                "content": { "Login": { "email": "ada@proton.me", "username": "", "password": "secret",
                    "urls": ["https://account.proton.me"], "totp_uri": "", "passkeys": [] } } },
        }], "folders": [] });
        let found: Vec<Login> = list(&items, "items").iter().filter_map(|i| login(i, "s1")).collect();
        let l = &found[0];
        assert_eq!((l.id.as_str(), l.share.as_str(), l.title.as_str()), ("i1", "s2", "Proton"));
        assert_eq!(l.username, "ada@proton.me");
        assert_eq!(l.urls, ["https://account.proton.me"]);
    }

    #[test]
    fn reads_vaults_as_a_list_or_a_table() {
        let a = serde_json::json!([{ "share_id": "s1" }]);
        let b = serde_json::json!({ "vaults": [{ "share_id": "s1" }] });
        assert_eq!(find(&list(&a, "vaults")[0], "share_id"), Some("s1"));
        assert_eq!(find(&list(&b, "vaults")[0], "share_id"), Some("s1"));
    }
}
