//! Ikon aplikasi Ruztpi (lihat DESIGN.md di oldraspi-desktop). Disematkan, jadi tanpa pustaka gambar.

/// Ikon 16x16 dan 32x32 dalam tata letak `_NET_WM_ICON`: lebar, tinggi, piksel ARGB.
pub fn net_wm_icon() -> Vec<u32> {
    let images: [(u32, &[u8]); 2] =
        [(16, include_bytes!("../assets/icon-16.argb")), (32, include_bytes!("../assets/icon-32.argb"))];
    let mut out = Vec::with_capacity(2 + 16 * 16 + 2 + 32 * 32);
    for (size, bytes) in images {
        out.extend([size, size]);
        out.extend(bytes.chunks_exact(4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]])));
    }
    out
}

#[cfg(test)]
mod tests {
    #[test]
    fn icon_has_both_sizes() {
        assert_eq!(super::net_wm_icon().len(), 2 + 256 + 2 + 1024);
    }
}
