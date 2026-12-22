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
    Back,
    Shuffle,
    Repeat,
    RepeatOne,
    Heart,
    HeartFill,
    Queue,
    Lyrics,
    More,
    Gear,
    Sort,
    Plus,
    DlOk,
    Phone,
    Close,
    Trash,
    Globe,
    Eq,
    Folder,
    Check,
    Car,
    Radio,
    Timer,
    Sparkle,
    Info,
    Ban,
    Chart,
    Mark,
    MarkFill,
    Loop,
    Dots,
    Mic,
    Wave,
    Pen,
}

impl Icon {
    fn body(self) -> &'static str {
        match self {
            Icon::Mark => r#"<path d="M7 4.5h10v15l-5-3.8-5 3.8z"/>"#,
            Icon::MarkFill => r#"<path fill="currentColor" d="M7 4.5h10v15l-5-3.8-5 3.8z"/>"#,
            Icon::Loop => {
                r#"<path d="M5 5v14M19 5v14M9 12h6M12.5 9.5 15 12l-2.5 2.5M11.5 14.5 9 12l2.5-2.5"/>"#
            }
            Icon::Dots => {
                r#"<g fill="currentColor" stroke="none"><circle cx="6" cy="17" r="1.8"/><circle cx="10.5" cy="11.5" r="2.4"/><circle cx="17.5" cy="7" r="2.8"/><circle cx="17" cy="16" r="1.6"/><circle cx="6" cy="6.5" r="1.4"/></g>"#
            }
            Icon::Mic => {
                r#"<rect x="9" y="3.5" width="6" height="11" rx="3"/><path d="M5.5 11.5a6.5 6.5 0 0 0 13 0M12 18v2.5"/>"#
            }
            Icon::Wave => r#"<path d="M4 10v4M8 7v10M12 4v16M16 8v8M20 10.5v3"/>"#,
            Icon::Pen => r#"<path d="m5 19 .8-3.8L16.2 4.8l3 3L8.8 18.2zM14 7l3 3"/>"#,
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
            Icon::Back => r#"<path d="M15 5.5 8.5 12l6.5 6.5"/>"#,
            Icon::Shuffle => {
                r#"<path d="M4 7h3.2c1.6 0 3 .8 3.9 2.1l2.8 4.3c.9 1.3 2.3 2.1 3.9 2.1H20M17.5 13 20 15.5 17.5 18M4 15.5h3.2c1 0 1.9-.3 2.6-.9M13.9 9.4c.7-.6 1.6-.9 2.6-.9H20M17.5 6 20 8.5 17.5 11"/>"#
            }
            Icon::Repeat => {
                r#"<path d="M5 11V9.5A3 3 0 0 1 8 6.5h11M16 3.5l3 3-3 3M19 13v1.5a3 3 0 0 1-3 3H5M8 20.5l-3-3 3-3"/>"#
            }
            Icon::RepeatOne => {
                r#"<path d="M5 11V9.5A3 3 0 0 1 8 6.5h11M16 3.5l3 3-3 3M19 13v1.5a3 3 0 0 1-3 3H5M8 20.5l-3-3 3-3"/><path d="M11.2 10.8 12.6 10v4.5" stroke-width="1.7"/>"#
            }
            Icon::Heart => {
                r#"<path d="M12 19.5s-7.5-4.6-7.5-10A4.2 4.2 0 0 1 12 7a4.2 4.2 0 0 1 7.5 2.5c0 5.4-7.5 10-7.5 10z"/>"#
            }
            Icon::HeartFill => {
                r#"<path fill="currentColor" d="M12 19.5s-7.5-4.6-7.5-10A4.2 4.2 0 0 1 12 7a4.2 4.2 0 0 1 7.5 2.5c0 5.4-7.5 10-7.5 10z"/>"#
            }
            Icon::Queue => {
                r#"<path d="M4 6.5h11M4 11.5h11M4 16.5h6"/><path d="M17.5 18.5V10l3-1"/><circle cx="15.8" cy="18.5" r="1.8"/>"#
            }
            Icon::Lyrics => {
                r#"<path d="M5.5 5.5h13a1.5 1.5 0 0 1 1.5 1.5v8.5a1.5 1.5 0 0 1-1.5 1.5H11l-4.5 3v-3h-1A1.5 1.5 0 0 1 4 15.5V7a1.5 1.5 0 0 1 1.5-1.5zM8 9.5h8M8 13h5"/>"#
            }
            Icon::More => {
                r#"<circle fill="currentColor" stroke="none" cx="6" cy="12" r="1.7"/><circle fill="currentColor" stroke="none" cx="12" cy="12" r="1.7"/><circle fill="currentColor" stroke="none" cx="18" cy="12" r="1.7"/>"#
            }
            Icon::Gear => {
                r#"<path d="M4 7h9M17 7h3M4 17h3M11 17h9"/><circle cx="15" cy="7" r="2.2"/><circle cx="9" cy="17" r="2.2"/>"#
            }
            Icon::Sort => r#"<path d="M5 7h14M7.5 12h9M10 17h4"/>"#,
            Icon::Plus => r#"<path d="M12 5v14M5 12h14"/>"#,
            Icon::DlOk => {
                r##"<circle fill="currentColor" stroke="none" cx="12" cy="12" r="9"/><path stroke="#050506" stroke-width="2.4" d="M12 7.5v7m-3-3 3 3 3-3"/>"##
            }
            Icon::Phone => {
                r#"<rect x="7" y="3.5" width="10" height="17" rx="2.5"/><path d="M11 17.5h2"/>"#
            }
            Icon::Close => r#"<path d="M6.5 6.5l11 11M17.5 6.5l-11 11"/>"#,
            Icon::Trash => {
                r#"<path d="M5 7h14M10 7V5h4v2M7 7l.8 12a1.5 1.5 0 0 0 1.5 1.4h5.4a1.5 1.5 0 0 0 1.5-1.4L17 7"/>"#
            }
            Icon::Globe => {
                r#"<circle cx="12" cy="12" r="8.5"/><path d="M3.5 12h17M12 3.5c2.5 2.5 3.5 5.5 3.5 8.5s-1 6-3.5 8.5c-2.5-2.5-3.5-5.5-3.5-8.5s1-6 3.5-8.5z"/>"#
            }
            Icon::Eq => {
                r#"<path d="M6 20v-6M6 10V4M12 20v-9M12 7V4M18 20v-4M18 12V4M4 14h4M10 7h4M16 12h4"/>"#
            }
            Icon::Folder => {
                r#"<path d="M3.5 7.5A1.5 1.5 0 0 1 5 6h4l2 2h8a1.5 1.5 0 0 1 1.5 1.5v8A1.5 1.5 0 0 1 19 19H5a1.5 1.5 0 0 1-1.5-1.5z"/>"#
            }
            Icon::Check => r#"<path d="m5 12.5 4.5 4.5L19 7.5"/>"#,
            Icon::Car => {
                r#"<path d="M4 16v-4l2-5h12l2 5v4M4 16h16M4 16v2.5M20 16v2.5M4 12h16"/><circle cx="7.5" cy="14.2" r=".6"/><circle cx="16.5" cy="14.2" r=".6"/>"#
            }
            Icon::Radio => {
                r#"<circle cx="12" cy="12" r="2"/><path d="M8.2 8.2a5.4 5.4 0 0 0 0 7.6M15.8 8.2a5.4 5.4 0 0 1 0 7.6M5.4 5.4a9.3 9.3 0 0 0 0 13.2M18.6 5.4a9.3 9.3 0 0 1 0 13.2"/>"#
            }
            Icon::Timer => {
                r#"<circle cx="12" cy="13" r="7.5"/><path d="M12 9v4l2.5 2.5M9.5 3h5"/>"#
            }
            Icon::Sparkle => {
                r#"<path d="M12 3.5l1.9 5.2 5.1 1.8-5.1 1.9-1.9 5.1-1.9-5.1L5 10.5l5.1-1.8zM18.5 15.5l.8 2 2 .8-2 .7-.8 2-.7-2-2-.7 2-.8z"/>"#
            }
            Icon::Info => r#"<circle cx="12" cy="12" r="8.5"/><path d="M12 11v5.5M12 7.8v.1"/>"#,
            Icon::Ban => r#"<circle cx="12" cy="12" r="8.5"/><path d="M6 6l12 12"/>"#,
            Icon::Chart => r#"<path d="M5 19.5V11M10 19.5V5M15 19.5v-6M20 19.5V8.5"/>"#,
        }
    }
}

/// An inline SVG icon that inherits `currentColor`.
#[component]
pub fn Ico(icon: Icon) -> Element {
    let svg = format!(
        r#"<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">{}</svg>"#,
        icon.body()
    );
    rsx! { span { class: "ico", dangerous_inner_html: svg } }
}
