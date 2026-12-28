use libartan::CaptureStatusDesc;

pub fn status_sig(st: &CaptureStatusDesc) -> (u32, u32, u32, u32, u32) {
    (
        st.recording,
        st.selecting_region,
        st.frame_count,
        st.elapsed_ms / 250,
        st.last_path_len,
    )
}
