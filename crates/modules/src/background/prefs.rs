//! Background tab: generative or image mode; the image, how it fits, and the color behind it.

use adw::prelude::*;
use gtk::{gdk, gio, glib};
use nirikara_config::{Config, Fit, Mode};
use nirikara_core::prefs::{Edit, group, set, switch_row};
use std::rc::Rc;

const FITS: [(Fit, &str); 4] =
    [(Fit::Zoom, "Zoom"), (Fit::Fit, "Fit"), (Fit::Stretch, "Stretch"), (Fit::Center, "Center")];
/// Where the file chooser opens: the system wallpapers, when there are any.
const WALLPAPERS: &str = "/usr/share/backgrounds";

pub fn page(c: &Config, e: &Edit) -> adw::PreferencesPage {
    let bg = &c.background;
    let page = adw::PreferencesPage::new();

    let image = adw::ActionRow::builder().title("Image").build();
    // An image, not a picture: a picture asks for the wallpaper's full size.
    let thumb = gtk::Image::builder().pixel_size(56).valign(gtk::Align::Center).build();
    image.add_prefix(&thumb);
    let clear = gtk::Button::builder()
        .icon_name("edit-clear-symbolic")
        .tooltip_text("No image: the color only")
        .valign(gtk::Align::Center)
        .css_classes(["flat"])
        .build();
    nirikara_core::widgets::name(&clear, "No Image");
    let choose = gtk::Button::builder().label("Choose…").valign(gtk::Align::Center).build();
    image.add_suffix(&clear);
    image.add_suffix(&choose);
    let show = {
        let (image, thumb, clear) = (image.clone(), thumb.clone(), clear.clone());
        Rc::new(move |path: &str| {
            let name = std::path::Path::new(path).file_name().map(|n| n.to_string_lossy().to_string());
            image.set_subtitle(&glib::markup_escape_text(name.as_deref().unwrap_or("None: the color only")));
            thumb.set_visible(!path.is_empty());
            clear.set_visible(!path.is_empty());
            thumb.clear();
            if path.is_empty() {
                return;
            }
            // Wallpapers are big: decode off the main thread.
            let (thumb, file) = (thumb.clone(), gio::File::for_path(path));
            nirikara_core::spawn(async move {
                if let Ok(Ok(t)) = gio::spawn_blocking(move || gdk::Texture::from_file(&file)).await {
                    thumb.set_paintable(Some(&t));
                }
            });
        })
    };
    show(&bg.image);
    let on_image = Rc::new(set(e, |c, path: String| c.background.image = path));
    let (s, on) = (show.clone(), on_image.clone());
    clear.connect_clicked(move |_| {
        on(String::new());
        s("");
    });
    choose.connect_clicked(move |button| {
        let filter = gtk::FileFilter::new();
        filter.set_name(Some("Images"));
        filter.add_mime_type("image/*");
        let filters = gio::ListStore::new::<gtk::FileFilter>();
        filters.append(&filter);
        let dialog = gtk::FileDialog::builder().title("Choose a Background").filters(&filters).build();
        if std::path::Path::new(WALLPAPERS).is_dir() {
            dialog.set_initial_folder(Some(&gio::File::for_path(WALLPAPERS)));
        }
        let (s, on) = (show.clone(), on_image.clone());
        let parent = button.root().and_downcast::<gtk::Window>();
        dialog.open(parent.as_ref(), gio::Cancellable::NONE, move |result| {
            if let Some(path) = result.ok().and_then(|f| f.path()) {
                let path = path.to_string_lossy().to_string();
                on(path.clone());
                s(&path);
            }
        });
    });

    let names: Vec<&str> = FITS.iter().map(|(_, n)| *n).collect();
    let fit = adw::ComboRow::builder()
        .title("Fit")
        .model(&gtk::StringList::new(&names))
        .selected(FITS.iter().position(|(f, _)| *f == bg.fit).unwrap_or(0) as u32)
        .build();
    let on_fit = set(e, |c, f: Fit| c.background.fit = f);
    fit.connect_selected_notify(move |r| on_fit(FITS[r.selected() as usize].0));

    let color = adw::ActionRow::builder().title("Color").subtitle("Shown when there is no image, or around it").build();
    let button = gtk::ColorDialogButton::builder()
        .dialog(&gtk::ColorDialog::builder().with_alpha(false).build())
        .rgba(&gdk::RGBA::parse(bg.color.as_str()).unwrap_or(gdk::RGBA::BLACK))
        .valign(gtk::Align::Center)
        .build();
    color.add_suffix(&button);
    let on_color = set(e, |c, hex: String| c.background.color = hex);
    button.connect_rgba_notify(move |b| on_color(hex(&b.rgba())));

    let modes = [(Mode::Image, "Image"), (Mode::Generative, "Generative")];
    let mode = adw::ComboRow::builder()
        .title("Kind")
        .model(&gtk::StringList::new(&modes.map(|(_, n)| n)))
        .selected(modes.iter().position(|(m, _)| *m == bg.mode).unwrap_or(0) as u32)
        .build();
    let blur = switch_row("Blur in Overview", bg.overview_blur, set(e, |c, on: bool| c.background.overview_blur = on));
    blur.set_subtitle("Behind the workspaces, like GNOME");
    page.add(&group(
        "Background",
        Some("Drawn behind the windows and in the overview"),
        &[mode.upcast_ref(), blur.upcast_ref()],
    ));
    let images = group("Image", None, &[image.upcast_ref(), fit.upcast_ref(), color.upcast_ref()]);
    let generated = super::generative_prefs::group(&bg.generative, e);
    page.add(&images);
    page.add(&generated);
    // Only the chosen kind's settings show.
    let show = move |m: Mode| {
        images.set_visible(m == Mode::Image);
        generated.set_visible(m == Mode::Generative);
    };
    show(bg.mode);
    let on_mode = set(e, |c, m: Mode| c.background.mode = m);
    mode.connect_selected_notify(move |r| {
        let m = modes[r.selected() as usize].0;
        show(m);
        on_mode(m);
    });
    page
}

/// `#rrggbb`, the form the config stores.
pub(super) fn hex(c: &gdk::RGBA) -> String {
    let b = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
    format!("#{:02x}{:02x}{:02x}", b(c.red()), b(c.green()), b(c.blue()))
}

#[cfg(test)]
mod tests {
    #[test]
    fn hex_roundtrips() {
        let c = gtk::gdk::RGBA::parse("#ff7800").unwrap();
        assert_eq!(super::hex(&c), "#ff7800");
    }
}
