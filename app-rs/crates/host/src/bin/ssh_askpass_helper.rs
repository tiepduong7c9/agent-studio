//! The askpass helper for `host`'s own SSH tests (the app is its own helper:
//! `agent-studio-gpui` started by ssh with the askpass environment).
fn main() {
    std::process::exit(host::askpass::client_main());
}
