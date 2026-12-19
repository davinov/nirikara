//! Each button that only shows an icon needs a name for screen readers. A
//! tooltip is not enough: GTK reads it as the description, so Orca says
//! "button". This test reads the sources and fails on an icon button that is
//! not given a name a few lines after it is built.

use std::path::{Path, PathBuf};

/// How far after the button a name may come.
const LINES: usize = 20;

fn sources(dir: &Path, out: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(dir).unwrap().flatten() {
        let path = entry.path();
        if path.is_dir() {
            sources(&path, out);
        } else if path.extension().is_some_and(|e| e == "rs") {
            out.push(path);
        }
    }
}

#[test]
fn icon_buttons_have_a_name() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut files = Vec::new();
    for dir in ["crates", "plugins"] {
        sources(&root.join(dir), &mut files);
    }
    let mut missing = Vec::new();
    for file in files {
        let text = std::fs::read_to_string(&file).unwrap();
        let lines: Vec<&str> = text.lines().collect();
        for (i, line) in lines.iter().enumerate() {
            let Some(rest) = line.trim_start().strip_prefix("let ") else { continue };
            let Some((var, value)) = rest.split_once(" = ") else { continue };
            let is_button = ["gtk::Button::", "gtk::ToggleButton::", "gtk::MenuButton::"].iter().any(|b| value.starts_with(b));
            if !is_button {
                continue;
            }
            // The builder, up to the end of the statement.
            let end = (i..lines.len()).find(|&j| lines[j].trim_end().ends_with(';')).unwrap_or(i);
            let built = lines[i..=end].join("\n");
            if !built.contains("icon_name(") || built.contains(".label(") || built.contains(".child(") {
                continue;
            }
            let after = lines[end + 1..lines.len().min(end + 1 + LINES)].join("\n");
            let named = after.contains(&format!("name(&{var},"))
                || after.contains(&format!("{var}.update_property(&[gtk::accessible::Property::Label("));
            if !named {
                missing.push(format!("{}:{}: {var}", file.strip_prefix(&root).unwrap_or(&file).display(), i + 1));
            }
        }
    }
    assert!(missing.is_empty(), "icon buttons without a name for screen readers:\n{}", missing.join("\n"));
}
