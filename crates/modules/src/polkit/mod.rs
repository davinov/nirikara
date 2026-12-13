//! Authentication agent (polkit): the password prompt when an app asks for admin
//! rights. It shows in the island, modal: the other screens are dimmed, and a click
//! outside does nothing. polkit's own helper checks the password, through PAM, so
//! fingerprint or security keys work when PAM has them.

mod agent;
mod page;
mod session;

use agent::{Agent, PAGE};
use niri_shell_core::{Module, Registry, Shell, css};
use std::rc::Rc;

pub const MODULE: Module = Module { id: "polkit", title: "Authentication Agent", icon: "dialog-password-symbolic", description: "Asks for your password in the island when an app needs admin rights.", start, prefs: |_| {} };

fn start(shell: &Rc<Shell>, reg: &mut Registry) {
    reg.css(css!("polkit/style.css"));
    let agent = Agent::new(shell);
    if niri_shell_core::is_fake() {
        let a = agent.clone();
        reg.gallery_story("Authentication", move |_| a.fake_request());
    } else {
        let weak = Rc::downgrade(&agent);
        niri_shell_core::spawn(async move {
            if let Err(e) = agent::register(weak).await {
                // Most often another agent already runs in this session.
                eprintln!("polkit: cannot register the agent: {e}");
            }
        });
    }
    reg.modal_page(PAGE, move |_| page::build(&agent));
}
