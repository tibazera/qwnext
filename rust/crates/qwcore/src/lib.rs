//! The client without a window: protocol, network, files, demos and movement, as the C++ `qwcore` library.
//! Each migration stage adds its own module here. The rules they share are in `docs/modulos/rust.md`.

/// The version of the client, as `project()` in `CMakeLists.txt`.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

pub mod client;
pub mod csqc;
pub mod demo;
pub mod fs;
pub mod net;
pub mod proto;
pub mod ui;
pub mod world;

#[cfg(test)]
mod tests {
    #[test]
    fn version_is_the_one_of_the_cpp_client() {
        let cmake = include_str!("../../../../CMakeLists.txt");
        let version = cmake
            .split_once("project(qwnext VERSION ")
            .and_then(|(_, rest)| rest.split_whitespace().next())
            .expect("project(qwnext VERSION ...) in CMakeLists.txt");
        assert_eq!(super::VERSION, version);
    }
}
