use alloc::format;
use alloc::string::String;

use libartan::read_file_vec;

pub fn is_same_or_descendant(src: &str, target_dir: &str) -> bool {
    let s = src.trim_end_matches('/');
    let t = target_dir.trim_end_matches('/');
    if s.is_empty() || t.is_empty() {
        return false;
    }
    if t.eq_ignore_ascii_case(s) {
        return true;
    }
    if t.len() > s.len() && t.as_bytes().get(s.len()) == Some(&b'/') {
        return t[..s.len()].eq_ignore_ascii_case(s);
    }
    false
}

pub fn load_icon_size_mode(username: &str) -> u8 {
    let path = format!("/Artan/Users/{}/Data/desktop_icon_size.cfg", username);
    if let Some(bytes) = read_file_vec(&path) {
        if let Ok(txt) = core::str::from_utf8(&bytes) {
            let low = txt.trim().to_ascii_lowercase();
            if low.contains("small") || low == "0" {
                return 0;
            } else if low.contains("large") || low == "2" {
                return 2;
            }
        }
    }
    1
}

pub fn icons_cfg_path_for(username: &str) -> String {
    format!("/Artan/Users/{}/Data/desktop_icons.cfg", username)
}
