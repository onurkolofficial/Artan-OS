use alloc::vec::Vec;

use libartan::{install_app, read_file_vec};

pub fn read_package_bytes(path: &str) -> Option<Vec<u8>> {
    read_file_vec(path)
}

pub fn install_package(pkg_path: &str, create_shortcut: bool) -> bool {
    install_app(pkg_path, create_shortcut)
}
