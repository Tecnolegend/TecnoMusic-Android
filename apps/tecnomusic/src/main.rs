//! TecnoMusic app entry point. All UI lives in `tecno-ui`, all logic in
//! `tecno-core`; this crate only picks the platform renderer.

fn main() {
    dioxus::launch(tecno_ui::App);
}
