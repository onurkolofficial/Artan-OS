//! # Notepad VFS File Storage Service (`src/data/file_store.rs`)

use alloc::string::String;

use libartan::{read_file_vec, sync, write_file};

pub struct LoadedFile {
    pub text: String,
    pub byte_len: usize,
}

pub fn read_utf8_file(path: &str) -> Option<LoadedFile> {
    let bytes = read_file_vec(path)?;
    let byte_len = bytes.len();
    let text = match core::str::from_utf8(&bytes) {
        Ok(s) => String::from(s),
        Err(_) => String::from("[Binary or non-UTF-8 file]"),
    };
    Some(LoadedFile { text, byte_len })
}

pub fn write_text_file(path: &str, content: &str) -> bool {
    if write_file(path, content.as_bytes()).is_some() {
        let _ = sync();
        true
    } else {
        false
    }
}

pub fn parent_dir(path: Option<&str>) -> &str {
    path.and_then(|p| p.rfind('/').map(|i| if i == 0 { "/" } else { &p[..i] }))
        .unwrap_or("/Artan/Users")
}

pub fn split_dir_and_name(path: Option<&str>) -> (&str, &str) {
    match path {
        Some(p) => match p.rfind('/') {
            Some(0) => ("/", &p[1..]),
            Some(i) => (&p[..i], &p[i + 1..]),
            None => ("/Artan/Users", p),
        },
        None => ("/Artan/Users", "note.txt"),
    }
}

pub fn file_name(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}
