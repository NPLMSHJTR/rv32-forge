//! Zero-dependency pure-Rust PNG encoder for exporting the 64x64 MMIO framebuffer.

const PNG_SIGNATURE: [u8; 8] = [137, 80, 78, 71, 13, 10, 26, 10];

fn crc32(data: &[u8]) -> u32 {
    let mut crc: u32 = 0xFFFF_FFFF;
    for &byte in data {
        crc ^= u32::from(byte);
        for _ in 0..8 {
            let mask = (crc & 1).wrapping_neg();
            crc = (crc >> 1) ^ (0xEDB8_8320 & mask);
        }
    }
    !crc
}

fn adler32(data: &[u8]) -> u32 {
    const MOD_ADLER: u32 = 65_521;
    let mut a: u32 = 1;
    let mut b: u32 = 0;
    for &byte in data {
        a = (a + u32::from(byte)) % MOD_ADLER;
        b = (b + a) % MOD_ADLER;
    }
    (b << 16) | a
}

fn push_chunk(out: &mut Vec<u8>, chunk_type: &[u8; 4], payload: &[u8]) {
    out.extend_from_slice(&(payload.len() as u32).to_be_bytes());
    let start = out.len();
    out.extend_from_slice(chunk_type);
    out.extend_from_slice(payload);
    let crc = crc32(&out[start..]);
    out.extend_from_slice(&crc.to_be_bytes());
}

/// Encode `RGBA8` framebuffer into a standard PNG byte vector (optional integer nearest upscale).
pub fn encode_rgba_png(
    width: u32,
    height: u32,
    rgba: &[u8],
    scale: u32,
) -> Result<Vec<u8>, &'static str> {
    if width == 0 || height == 0 || scale == 0 {
        return Err("dimensions and scale must be positive");
    }
    let w = width as usize;
    let h = height as usize;
    let s = scale as usize;
    if rgba.len() != w * h * 4 {
        return Err("RGBA buffer length mismatch");
    }

    let out_w = w * s;
    let out_h = h * s;
    let mut raw = Vec::with_capacity((out_w * 4 + 1) * out_h);
    let mut row_buf = Vec::with_capacity(out_w * 4 + 1);
    for y in 0..h {
        row_buf.clear();
        row_buf.push(0);
        for x in 0..w {
            let p = (y * w + x) * 4;
            let px = &rgba[p..p + 4];
            for _ in 0..s {
                row_buf.extend_from_slice(px);
            }
        }
        for _ in 0..s {
            raw.extend_from_slice(&row_buf);
        }
    }

    let mut zlib = Vec::with_capacity(raw.len() + (raw.len() / 65_535 + 1) * 5 + 6);
    zlib.push(0x78);
    zlib.push(0x01);
    let mut offset = 0;
    while offset < raw.len() {
        let len = (raw.len() - offset).min(65_535);
        zlib.push(u8::from(offset + len == raw.len()));
        let len16 = len as u16;
        zlib.extend_from_slice(&len16.to_le_bytes());
        zlib.extend_from_slice(&(!len16).to_le_bytes());
        zlib.extend_from_slice(&raw[offset..offset + len]);
        offset += len;
    }
    zlib.extend_from_slice(&adler32(&raw).to_be_bytes());

    let mut png = Vec::with_capacity(zlib.len() + 64);
    png.extend_from_slice(&PNG_SIGNATURE);
    let mut ihdr = [0u8; 13];
    ihdr[0..4].copy_from_slice(&(out_w as u32).to_be_bytes());
    ihdr[4..8].copy_from_slice(&(out_h as u32).to_be_bytes());
    ihdr[8] = 8;
    ihdr[9] = 6;
    push_chunk(&mut png, b"IHDR", &ihdr);
    push_chunk(&mut png, b"IDAT", &zlib);
    push_chunk(&mut png, b"IEND", &[]);
    Ok(png)
}
