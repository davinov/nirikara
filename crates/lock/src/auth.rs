//! The password check, through PAM.

use gtk::{gio, glib};
use pam_client::conv_mock::Conversation;
use pam_client::{Context, Flag};

/// Our PAM service (see contrib/pam.d). Without it, the check uses `login`,
/// like swaylock's own file does.
const SERVICE: &str = "niri-gtk-shell-lock";

/// Checks the user's password. PAM blocks (and waits on purpose after a
/// failure), so it runs in a thread.
pub async fn check(password: String) -> Result<(), String> {
    gio::spawn_blocking(move || pam(password)).await.unwrap_or_else(|_| Err("the check crashed".into()))
}

fn pam(password: String) -> Result<(), String> {
    let user = glib::user_name().into_string().map_err(|_| "user name is not UTF-8")?;
    let service = if std::path::Path::new("/etc/pam.d").join(SERVICE).exists() { SERVICE } else { "login" };
    let mut ctx = Context::new(service, Some(&user), Conversation::with_credentials(user.as_str(), password))
        .map_err(|e| e.to_string())?;
    // Only authenticate, like swaylock: an account check could keep a valid user locked out.
    ctx.authenticate(Flag::NONE).map_err(|e| e.to_string())
}
