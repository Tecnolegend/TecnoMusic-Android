//! TecnoMusic's own icon set (24 px grid, 2 px round strokes). Shared with the
//! HTML design preview; keep the path data in sync.

use dioxus::prelude::*;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Icon {
    Home,
    Search,
    Library,
    Download,
    Play,
    Pause,
    Next,
    Prev,
    Down,
}

impl Icon {
    fn body(self) -> &'static str {
        match self {
            Icon::Home => {
                r#"<path d="M4 10.4 12 4l8 6.4V19a1.5 1.5 0 0 1-1.5 1.5H15v-5.5H9v5.5H5.5A1.5 1.5 0 0 1 4 19z"/>"#
            }
            Icon::Search => r#"<circle cx="11" cy="11" r="6.5"/><path d="m16 16 4.5 4.5"/>"#,
            Icon::Library => {
                r#"<rect x="3.5" y="8" width="12.5" height="12.5" rx="2.5"/><path d="M8 4.5h9.5A3 3 0 0 1 20.5 7.5V17"/>"#
            }
            Icon::Download => r#"<path d="M12 4v11m-4.5-4.5L12 15l4.5-4.5M5 19.5h14"/>"#,
            Icon::Play => {
                r#"<path fill="currentColor" stroke="none" d="M8 5.6v12.8a1.1 1.1 0 0 0 1.7.93l10-6.4a1.1 1.1 0 0 0 0-1.86l-10-6.4A1.1 1.1 0 0 0 8 5.6z"/>"#
            }
            Icon::Pause => {
                r#"<rect fill="currentColor" stroke="none" x="6" y="5" width="4.2" height="14" rx="1.4"/><rect fill="currentColor" stroke="none" x="13.8" y="5" width="4.2" height="14" rx="1.4"/>"#
            }
            Icon::Next => {
                r#"<path fill="currentColor" stroke="none" d="M5 6.3v11.4a1 1 0 0 0 1.55.83l8.4-5.7a1 1 0 0 0 0-1.66l-8.4-5.7A1 1 0 0 0 5 6.3z"/><rect fill="currentColor" stroke="none" x="16.5" y="5.5" width="2.8" height="13" rx="1.4"/>"#
            }
            Icon::Prev => {
                r#"<path fill="currentColor" stroke="none" d="M19 6.3v11.4a1 1 0 0 1-1.55.83l-8.4-5.7a1 1 0 0 1 0-1.66l8.4-5.7A1 1 0 0 1 19 6.3z"/><rect fill="currentColor" stroke="none" x="4.7" y="5.5" width="2.8" height="13" rx="1.4"/>"#
            }
            Icon::Down => r#"<path d="m6 9.5 6 6 6-6"/>"#,
        }
    }
}

#[component]
pub fn Ico(icon: Icon) -> Element {
    let svg = format!(
        r#"<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">{}</svg>"#,
        icon.body()
    );
    rsx! { span { class: "icon", dangerous_inner_html: svg } }
}
