use alloc::string::String;

use libartan::{exec_shell, query_hw};

pub fn query_category(cat: u64) -> String {
    query_hw(cat)
}

pub fn query_services_raw() -> String {
    exec_shell("service list")
}
