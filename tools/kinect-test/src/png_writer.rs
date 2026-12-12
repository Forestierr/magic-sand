//! Encodeur PNG minimaliste en Rust pur (zéro dépendance externe).
//! Supporte RGB 8 bits (`write_rgb8_png`) et Niveaux de gris 16 bits (`write_gray16_png`).

use std::fs::File;
use std::io::{self, BufWriter, Write};
use std::path::Path;

const PNG_SIGNATURE: [u8; 8] = [137, 80, 78, 71, 13, 10, 26, 10];

/// Écrit une image RGB 8 bits (`width * height * 3` octets) au format PNG.
pub fn write_rgb8_png(path: &Path, width: u32, height: u32, rgb: &[u8]) -> io::Result<()> {
    let expected = (width as usize) * (height as usize) * 3;
    if rgb.len() != expected {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("Taille RGB invalide : reçu {}, attendu {expected}", rgb.len()),
        ));
    }

    let row_bytes = (width as usize) * 3;
    let mut raw = Vec::with_capacity((row_bytes + 1) * (height as usize));
    for row in rgb.chunks_exact(row_bytes) {
        raw.push(0); // Filtre PNG = None
        raw.extend_from_slice(row);
    }

    write_png_file(path, width, height, 8, 2, &raw)
}

/// Écrit une image en niveaux de gris 16 bits (`width * height` valeurs `u16`) au format PNG.
/// Les valeurs sont encodées en big-endian (standard PNG).
pub fn write_gray16_png(path: &Path, width: u32, height: u32, pixels: &[u16]) -> io::Result<()> {
    let expected = (width as usize) * (height as usize);
    if pixels.len() != expected {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!(
                "Taille Gray16 invalide : reçu {}, attendu {expected}",
                pixels.len()
            ),
        ));
    }

    let row_pixels = width as usize;
    let mut raw = Vec::with_capacity((row_pixels * 2 + 1) * (height as usize));
    for row in pixels.chunks_exact(row_pixels) {
        raw.push(0); // Filtre PNG = None
        for &p in row {
            raw.extend_from_slice(&p.to_be_bytes());
        }
    }

    write_png_file(path, width, height, 16, 0, &raw)
}

fn write_png_file(
    path: &Path,
    width: u32,
    height: u32,
    bit_depth: u8,
    color_type: u8,
    raw_scanlines: &[u8],
) -> io::Result<()> {
    let file = File::create(path)?;
    let mut w = BufWriter::new(file);

    w.write_all(&PNG_SIGNATURE)?;

    // Chunk IHDR
    let mut ihdr = Vec::with_capacity(13);
    ihdr.extend_from_slice(&width.to_be_bytes());
    ihdr.extend_from_slice(&height.to_be_bytes());
    ihdr.push(bit_depth);
    ihdr.push(color_type);
    ihdr.push(0); // Compression DEFLATE
    ihdr.push(0); // Méthode de filtrage standard
    ihdr.push(0); // Pas d'entrelacement
    write_chunk(&mut w, b"IHDR", &ihdr)?;

    // Chunk IDAT (flux zlib avec blocs DEFLATE stockés non compressés : 100 % standard et instantané)
    let idat = zlib_store(raw_scanlines);
    write_chunk(&mut w, b"IDAT", &idat)?;

    // Chunk IEND
    write_chunk(&mut w, b"IEND", &[])?;
    w.flush()
}

fn write_chunk<W: Write>(w: &mut W, chunk_type: &[u8; 4], data: &[u8]) -> io::Result<()> {
    let len = data.len() as u32;
    w.write_all(&len.to_be_bytes())?;
    w.write_all(chunk_type)?;
    w.write_all(data)?;
    let crc = crc32(chunk_type, data);
    w.write_all(&crc.to_be_bytes())
}

fn zlib_store(data: &[u8]) -> Vec<u8> {
    // En-tête zlib : CMF=0x78 (DEFLATE, 32K), FLG=0x01 (check bits valides)
    let num_blocks = (data.len() + 65534) / 65535;
    let mut out = Vec::with_capacity(2 + data.len() + num_blocks * 5 + 4);
    out.push(0x78);
    out.push(0x01);

    let mut offset = 0;
    while offset < data.len() {
        let remaining = data.len() - offset;
        let block_len = remaining.min(65535);
        let is_final = offset + block_len >= data.len();

        out.push(if is_final { 0x01 } else { 0x00 });
        let len_u16 = block_len as u16;
        let nlen_u16 = !len_u16;
        out.extend_from_slice(&len_u16.to_le_bytes());
        out.extend_from_slice(&nlen_u16.to_le_bytes());
        out.extend_from_slice(&data[offset..offset + block_len]);
        offset += block_len;
    }

    let adler = adler32(data);
    out.extend_from_slice(&adler.to_be_bytes());
    out
}

fn adler32(data: &[u8]) -> u32 {
    const MOD_ADLER: u32 = 65521;
    let mut s1: u32 = 1;
    let mut s2: u32 = 0;
    for &b in data {
        s1 = (s1 + b as u32) % MOD_ADLER;
        s2 = (s2 + s1) % MOD_ADLER;
    }
    (s2 << 16) | s1
}

fn crc32(chunk_type: &[u8; 4], data: &[u8]) -> u32 {
    let mut crc: u32 = 0xFFFF_FFFF;
    for &b in chunk_type.iter().chain(data.iter()) {
        crc ^= b as u32;
        for _ in 0..8 {
            if (crc & 1) != 0 {
                crc = (crc >> 1) ^ 0xEDB8_8320;
            } else {
                crc >>= 1;
            }
        }
    }
    !crc
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writes_valid_png_signature_for_rgb_and_gray16() {
        let tmp = std::env::temp_dir();
        let rgb_path = tmp.join("magic_sand_test_rgb.png");
        let gray_path = tmp.join("magic_sand_test_gray16.png");

        write_rgb8_png(&rgb_path, 2, 2, &[255, 0, 0, 0, 255, 0, 0, 0, 255, 255, 255, 255])
            .expect("write rgb8");
        write_gray16_png(&gray_path, 2, 2, &[0, 500, 1000, 2000]).expect("write gray16");

        let rgb_bytes = std::fs::read(&rgb_path).unwrap();
        let gray_bytes = std::fs::read(&gray_path).unwrap();
        assert_eq!(&rgb_bytes[..8], &PNG_SIGNATURE);
        assert_eq!(&gray_bytes[..8], &PNG_SIGNATURE);

        let _ = std::fs::remove_file(rgb_path);
        let _ = std::fs::remove_file(gray_path);
    }
}
