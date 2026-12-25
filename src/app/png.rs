//! PNG output for debug dumps and generated media.
//!
//! Thin wrapper over the `image` crate (the workspace already pulls it in via
//! eframe's clipboard support).

/// Convert shm Argb8888 bytes (B, G, R, A on little-endian) to RGBA8.
pub fn from_shm(bgra: &[u8]) -> Vec<u8> {
    bgra.chunks_exact(4)
        .flat_map(|p| [p[2], p[1], p[0], p[3]])
        .collect()
}

/// Write an RGBA8 image as a PNG file.
pub fn write(path: &str, w: usize, h: usize, rgba: &[u8]) -> std::io::Result<()> {
    let width = u32::try_from(w).map_err(|_| {
        std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "image width does not fit u32",
        )
    })?;
    let height = u32::try_from(h).map_err(|_| {
        std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "image height does not fit u32",
        )
    })?;
    let expected = w
        .checked_mul(h)
        .and_then(|n| n.checked_mul(4))
        .ok_or_else(|| {
            std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                "image dimensions overflow",
            )
        })?;
    if rgba.len() != expected {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            format!(
                "expected {expected} RGBA bytes for {w}x{h}, got {}",
                rgba.len()
            ),
        ));
    }
    image::save_buffer_with_format(
        path,
        rgba,
        width,
        height,
        image::ExtendedColorType::Rgba8,
        image::ImageFormat::Png,
    )
    .map_err(|e| match e {
        image::ImageError::IoError(e) => e,
        e => std::io::Error::other(e),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn from_shm_swaps_blue_and_red() {
        let shm = [0x10u8, 0x20, 0x30, 0xFF];
        assert_eq!(from_shm(&shm), vec![0x30, 0x20, 0x10, 0xFF]);
    }

    #[test]
    fn write_round_trips_rgba_png() {
        let rgba: Vec<u8> = vec![
            255, 0, 0, 255, 0, 255, 0, 255, 0, 0, 255, 255, 10, 20, 30, 128,
        ];
        let path =
            std::env::temp_dir().join(format!("carlson-png-test-{}.png", std::process::id()));
        write(path.to_str().unwrap(), 2, 2, &rgba).unwrap();
        let img = image::open(&path).unwrap().to_rgba8();
        assert_eq!(img.dimensions(), (2, 2));
        assert_eq!(img.into_raw(), rgba);
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn write_rejects_a_mismatched_buffer() {
        let path = std::env::temp_dir().join(format!("carlson-png-bad-{}.png", std::process::id()));
        let err = write(path.to_str().unwrap(), 2, 2, &[0u8; 4]).unwrap_err();
        assert_eq!(err.kind(), std::io::ErrorKind::InvalidInput);
        assert!(!path.exists(), "no file should be created on invalid input");
    }
}
