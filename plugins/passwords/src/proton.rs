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

/// The whole login, from `item view`: `{"item": {"content": {"content": {"Login":
/// {"username", "email", "password", "totp_uri", …}}, "extra_fields": [{"name",
/// "content": {"Text" | "Hidden" | "Totp": …}}]}}}`. It holds the secrets: read
/// it only for the login the user picked.
async fn item(login: &Login) -> Result<Value, Error> {
    json(&run(&["item", "view", &format!("pass://{}/{}", login.share, login.id), "--output", "json"]).await?)
}

/// The login's username, else its email (Proton Pass has both), and its
/// password. They never go through a file or a command line.
pub async fn secrets(login: &Login) -> Result<(String, String), Error> {
    let item = item(login).await?;
    let l = &item["item"]["content"]["content"]["Login"];
    let text = |k: &str| l[k].as_str().unwrap_or_default().to_string();
    let username = Some(text("username")).filter(|u| !u.is_empty()).unwrap_or_else(|| text("email"));
    Ok((username, text("password")))
}

/// The login's fields that have a value, to copy: (name, value). One-time
/// codes are the current ones.
pub async fn fields(login: &Login) -> Result<Vec<(String, String)>, Error> {
    let item = item(login).await?;
    let codes = match has_codes(&item) {
        // `{"totp": "123456", "<custom field>": "654321"}`
        true => json(&run(&["item", "totp", "--share-id", &login.share, "--item-id", &login.id, "--output", "json"]).await?)?,
        false => Value::Null,
    };
    Ok(copyable(&item, &codes))
}

fn extra(item: &Value) -> &[Value] {
    item["item"]["content"]["extra_fields"].as_array().map_or(&[], Vec::as_slice)
}

fn has_codes(item: &Value) -> bool {
    let login = item["item"]["content"]["content"]["Login"]["totp_uri"].as_str().is_some_and(|t| !t.is_empty());
    login || extra(item).iter().any(|f| f["content"].get("Totp").is_some())
}

fn copyable(item: &Value, codes: &Value) -> Vec<(String, String)> {
    let l = &item["item"]["content"]["content"]["Login"];
    let mut out: Vec<(String, String)> = [("username", "Username"), ("email", "Email"), ("password", "Password")]
        .into_iter()
        .filter_map(|(k, name)| Some((name.to_string(), l[k].as_str().filter(|v| !v.is_empty())?.to_string())))
        .collect();
    if let Some(code) = codes["totp"].as_str() {
        out.push(("One-Time Code".into(), code.into()));
    }
    for f in extra(item) {
        let Some(name) = f["name"].as_str() else { continue };
        let c = &f["content"];
        let value = match c.get("Totp") {
            Some(_) => codes[name].as_str(),
            None => c["Text"].as_str().or(c["Hidden"].as_str()),
        };
        if let Some(v) = value.filter(|v| !v.is_empty()) {
            out.push((name.into(), v.into()));
        }
    }
    out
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

    /// The shape of pass-cli's `item view` and `item totp`, with fake values.
    #[test]
    fn lists_the_fields_to_copy() {
        let item = serde_json::json!({ "item": { "id": "i1", "content": { "title": "GitHub", "note": "",
            "content": { "Login": { "email": "ada@example.com", "username": "", "password": "pw", "totp_uri": "otpauth://x", "urls": [] } },
            "extra_fields": [
                { "name": "PIN", "content": { "Hidden": "1234" } },
                { "name": "Empty", "content": { "Text": "" } },
                { "name": "Bank code", "content": { "Totp": "otpauth://y" } },
            ] } } });
        assert!(has_codes(&item));
        let codes = serde_json::json!({ "totp": "111111", "Bank code": "222222" });
        let names: Vec<String> = copyable(&item, &codes).into_iter().map(|(n, v)| format!("{n}={v}")).collect();
        assert_eq!(names, ["Email=ada@example.com", "Password=pw", "One-Time Code=111111", "PIN=1234", "Bank code=222222"]);
    }
}
