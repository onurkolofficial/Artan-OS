use libartan::{camera_set_config, camera_status, CameraStatus};

pub fn query_status() -> Option<CameraStatus> {
    camera_status()
}

pub fn apply_config(res_idx: u32, mirror: bool, filter: u32) {
    let _ = camera_set_config(res_idx, mirror, filter);
}
