//! 纯标准库 8 位 PNG 编解码器（支持 RFC 1951 DEFLATE 解压、PNG 滤波还原与无损存储块编码）。

const PNG_SIG: [u8; 8] = [137, 80, 78, 71, 13, 10, 26, 10];
const CL_ORDER: [usize; 19] = [
    16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15,
];
const LEN_BASE: [u16; 29] = [
    3, 4, 5, 6, 7, 8, 9, 10, 11, 13, 15, 17, 19, 23, 27, 31, 35, 43, 51, 59, 67, 83, 99, 115, 131,
    163, 195, 227, 258,
];
const LEN_EXTRA: [u8; 29] = [
    0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 2, 2, 2, 2, 3, 3, 3, 3, 4, 4, 4, 4, 5, 5, 5, 5, 0,
];
const DIST_BASE: [u16; 30] = [
    1, 2, 3, 4, 5, 7, 9, 13, 17, 25, 33, 49, 65, 97, 129, 193, 257, 385, 513, 769, 1025, 1537,
    2049, 3073, 4097, 6145, 8193, 12289, 16385, 24577,
];
const DIST_EXTRA: [u8; 30] = [
    0, 0, 0, 0, 1, 1, 2, 2, 3, 3, 4, 4, 5, 5, 6, 6, 7, 7, 8, 8, 9, 9, 10, 10, 11, 11, 12, 12, 13,
    13,
];

/// 非预乘 8 位 RGBA 图像。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct RgbaImage {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

impl RgbaImage {
    pub fn empty(width: u32, height: u32) -> Self {
        let len = (width as usize)
            .checked_mul(height as usize)
            .and_then(|n| n.checked_mul(4))
            .expect("图像尺寸溢出");
        Self {
            width,
            height,
            rgba: vec![0; len],
        }
    }
}

/// 解码非隔行 8 位 PNG（灰度 / RGB / 灰+透明 / RGBA）为 `RgbaImage`。
pub(super) fn decode_png(data: &[u8]) -> Result<RgbaImage, String> {
    if data.len() < 8 || data[..8] != PNG_SIG {
        return Err("不是有效的 PNG 文件头".into());
    }
    let mut pos = 8usize;
    let mut header: Option<(u32, u32, u8)> = None;
    let mut idat = Vec::new();
    let mut saw_iend = false;

    while pos + 12 <= data.len() {
        let len =
            u32::from_be_bytes([data[pos], data[pos + 1], data[pos + 2], data[pos + 3]]) as usize;
        let kind = &data[pos + 4..pos + 8];
        let body_start = pos + 8;
        let body_end = body_start
            .checked_add(len)
            .ok_or_else(|| "PNG chunk 长度溢出".to_string())?;
        if body_end + 4 > data.len() {
            return Err("PNG 数据截断".into());
        }
        let body = &data[body_start..body_end];
        let expected_crc = u32::from_be_bytes([
            data[body_end],
            data[body_end + 1],
            data[body_end + 2],
            data[body_end + 3],
        ]);
        if crc32(&data[pos + 4..body_end]) != expected_crc {
            return Err("PNG chunk CRC 校验失败".into());
        }
        match kind {
            b"IHDR" => {
                if body.len() != 13 {
                    return Err("IHDR 长度非法".into());
                }
                let w = u32::from_be_bytes([body[0], body[1], body[2], body[3]]);
                let h = u32::from_be_bytes([body[4], body[5], body[6], body[7]]);
                let bit_depth = body[8];
                let color_type = body[9];
                let compression = body[10];
                let filter = body[11];
                let interlace = body[12];
                if w == 0 || h == 0 {
                    return Err("PNG 尺寸为 0".into());
                }
                if bit_depth != 8 || compression != 0 || filter != 0 || interlace != 0 {
                    return Err(format!(
                        "不支持的 PNG 格式（depth={bit_depth}, comp={compression}, filter={filter}, interlace={interlace}）"
                    ));
                }
                if !matches!(color_type, 0 | 2 | 4 | 6) {
                    return Err(format!("不支持的 PNG 色彩类型：{color_type}"));
                }
                header = Some((w, h, color_type));
            }
            b"IDAT" => idat.extend_from_slice(body),
            b"IEND" => {
                saw_iend = true;
                break;
            }
            _ => {}
        }
        pos = body_end + 4;
    }

    let (width, height, color_type) = header.ok_or_else(|| "PNG 缺少 IHDR".to_string())?;
    if !saw_iend {
        return Err("PNG 缺少 IEND".into());
    }
    let bpp = match color_type {
        0 => 1usize,
        2 => 3,
        4 => 2,
        6 => 4,
        _ => unreachable!(),
    };
    let raw = inflate_zlib(&idat)?;
    let row_bytes = (width as usize)
        .checked_mul(bpp)
        .ok_or_else(|| "PNG 行宽溢出".to_string())?;
    let expected = (row_bytes + 1)
        .checked_mul(height as usize)
        .ok_or_else(|| "PNG 像素缓冲溢出".to_string())?;
    if raw.len() != expected {
        return Err(format!(
            "PNG 解压字节数不匹配：期望 {expected}，实际 {}",
            raw.len()
        ));
    }

    let mut prev = vec![0u8; row_bytes];
    let mut curr = vec![0u8; row_bytes];
    let mut rgba = Vec::with_capacity((width as usize) * (height as usize) * 4);
    for y in 0..height as usize {
        let base = y * (row_bytes + 1);
        let filter = raw[base];
        let src = &raw[base + 1..base + 1 + row_bytes];
        unfilter_row(filter, src, &prev, &mut curr, bpp)?;
        match color_type {
            0 => {
                for &g in &curr {
                    rgba.extend_from_slice(&[g, g, g, 255]);
                }
            }
            2 => {
                for px in curr.chunks_exact(3) {
                    rgba.extend_from_slice(&[px[0], px[1], px[2], 255]);
                }
            }
            4 => {
                for px in curr.chunks_exact(2) {
                    rgba.extend_from_slice(&[px[0], px[0], px[0], px[1]]);
                }
            }
            6 => rgba.extend_from_slice(&curr),
            _ => unreachable!(),
        }
        std::mem::swap(&mut prev, &mut curr);
    }
    Ok(RgbaImage {
        width,
        height,
        rgba,
    })
}

/// 将 `RgbaImage` 编码为无损 8 位 RGBA PNG（采用 zlib 存储块，零外部依赖）。
pub(super) fn encode_png(img: &RgbaImage) -> Result<Vec<u8>, String> {
    let expected = (img.width as usize)
        .checked_mul(img.height as usize)
        .and_then(|n| n.checked_mul(4))
        .ok_or_else(|| "PNG 编码尺寸溢出".to_string())?;
    if img.width == 0 || img.height == 0 || img.rgba.len() != expected {
        return Err("PNG 编码输入尺寸与 RGBA 长度不一致".into());
    }
    let row_bytes = (img.width as usize) * 4;
    let mut raw = Vec::with_capacity((row_bytes + 1) * img.height as usize);
    for row in img.rgba.chunks_exact(row_bytes) {
        raw.push(0); // Filter: None
        raw.extend_from_slice(row);
    }

    let mut zlib = Vec::with_capacity(raw.len() + (raw.len() / 65535 + 1) * 5 + 6);
    zlib.extend_from_slice(&[0x78, 0x01]);
    let mut offset = 0usize;
    while offset < raw.len() {
        let take = (raw.len() - offset).min(65535);
        let is_last = offset + take == raw.len();
        zlib.push(u8::from(is_last));
        let len = take as u16;
        zlib.extend_from_slice(&len.to_le_bytes());
        zlib.extend_from_slice(&(!len).to_le_bytes());
        zlib.extend_from_slice(&raw[offset..offset + take]);
        offset += take;
    }
    zlib.extend_from_slice(&adler32(&raw).to_be_bytes());

    let mut out = Vec::with_capacity(8 + 25 + zlib.len() + 24);
    out.extend_from_slice(&PNG_SIG);
    let mut ihdr = [0u8; 13];
    ihdr[0..4].copy_from_slice(&img.width.to_be_bytes());
    ihdr[4..8].copy_from_slice(&img.height.to_be_bytes());
    ihdr[8] = 8; // bit depth
    ihdr[9] = 6; // RGBA
    write_chunk(&mut out, b"IHDR", &ihdr);
    write_chunk(&mut out, b"IDAT", &zlib);
    write_chunk(&mut out, b"IEND", &[]);
    Ok(out)
}

fn write_chunk(out: &mut Vec<u8>, kind: &[u8; 4], body: &[u8]) {
    out.extend_from_slice(&(body.len() as u32).to_be_bytes());
    let start = out.len();
    out.extend_from_slice(kind);
    out.extend_from_slice(body);
    let crc = crc32(&out[start..]);
    out.extend_from_slice(&crc.to_be_bytes());
}

fn unfilter_row(
    filter: u8,
    src: &[u8],
    prev: &[u8],
    dst: &mut [u8],
    bpp: usize,
) -> Result<(), String> {
    match filter {
        0 => dst.copy_from_slice(src),
        1 => {
            for i in 0..src.len() {
                let left = if i >= bpp { dst[i - bpp] } else { 0 };
                dst[i] = src[i].wrapping_add(left);
            }
        }
        2 => {
            for i in 0..src.len() {
                dst[i] = src[i].wrapping_add(prev[i]);
            }
        }
        3 => {
            for i in 0..src.len() {
                let left = if i >= bpp { dst[i - bpp] as u16 } else { 0 };
                let up = prev[i] as u16;
                dst[i] = src[i].wrapping_add(((left + up) / 2) as u8);
            }
        }
        4 => {
            for i in 0..src.len() {
                let a = if i >= bpp { dst[i - bpp] } else { 0 };
                let b = prev[i];
                let c = if i >= bpp { prev[i - bpp] } else { 0 };
                dst[i] = src[i].wrapping_add(paeth(a, b, c));
            }
        }
        other => return Err(format!("未知 PNG 滤波类型：{other}")),
    }
    Ok(())
}

fn paeth(a: u8, b: u8, c: u8) -> u8 {
    let (a, b, c) = (a as i32, b as i32, c as i32);
    let p = a + b - c;
    let pa = (p - a).abs();
    let pb = (p - b).abs();
    let pc = (p - c).abs();
    if pa <= pb && pa <= pc {
        a as u8
    } else if pb <= pc {
        b as u8
    } else {
        c as u8
    }
}

fn inflate_zlib(data: &[u8]) -> Result<Vec<u8>, String> {
    if data.len() < 6 {
        return Err("zlib 数据过短".into());
    }
    let (cmf, flg) = (data[0], data[1]);
    if (cmf & 0x0f) != 8 || !((u16::from(cmf) << 8) | u16::from(flg)).is_multiple_of(31) {
        return Err("无效的 zlib 头".into());
    }
    if (flg & 0x20) != 0 {
        return Err("不支持带预设字典的 zlib 流".into());
    }
    let mut reader = BitReader::new(&data[2..data.len() - 4]);
    let mut out = Vec::new();
    loop {
        let bfinal = reader.read_bits(1)?;
        let btype = reader.read_bits(2)?;
        match btype {
            0 => {
                reader.align_byte();
                let len = reader.read_u16_le()? as usize;
                let nlen = reader.read_u16_le()? as usize;
                if (len ^ 0xffff) != nlen {
                    return Err("DEFLATE 存储块长度校验失败".into());
                }
                let slice = reader.read_bytes(len)?;
                out.extend_from_slice(slice);
            }
            1 => {
                let (lit, dist) = fixed_trees();
                decode_huffman_block(&mut reader, &lit, &dist, &mut out)?;
            }
            2 => {
                let (lit, dist) = read_dynamic_trees(&mut reader)?;
                decode_huffman_block(&mut reader, &lit, &dist, &mut out)?;
            }
            _ => return Err("无效的 DEFLATE 块类型 3".into()),
        }
        if bfinal == 1 {
            break;
        }
    }
    let expected = u32::from_be_bytes([
        data[data.len() - 4],
        data[data.len() - 3],
        data[data.len() - 2],
        data[data.len() - 1],
    ]);
    if adler32(&out) != expected {
        return Err("zlib Adler32 校验失败".into());
    }
    Ok(out)
}

struct BitReader<'a> {
    data: &'a [u8],
    byte_pos: usize,
    bit_buf: u32,
    bit_cnt: u8,
}

impl<'a> BitReader<'a> {
    fn new(data: &'a [u8]) -> Self {
        Self {
            data,
            byte_pos: 0,
            bit_buf: 0,
            bit_cnt: 0,
        }
    }

    fn read_bits(&mut self, n: u8) -> Result<u32, String> {
        while self.bit_cnt < n {
            let b = *self
                .data
                .get(self.byte_pos)
                .ok_or_else(|| "DEFLATE 比特流意外结束".to_string())?;
            self.byte_pos += 1;
            self.bit_buf |= u32::from(b) << self.bit_cnt;
            self.bit_cnt += 8;
        }
        let mask = if n == 32 { u32::MAX } else { (1u32 << n) - 1 };
        let val = self.bit_buf & mask;
        self.bit_buf >>= n;
        self.bit_cnt -= n;
        Ok(val)
    }

    fn align_byte(&mut self) {
        let drop = self.bit_cnt % 8;
        self.bit_buf >>= drop;
        self.bit_cnt -= drop;
    }

    fn read_u16_le(&mut self) -> Result<u16, String> {
        let lo = self.read_bits(8)? as u16;
        let hi = self.read_bits(8)? as u16;
        Ok(lo | (hi << 8))
    }

    fn read_bytes(&mut self, len: usize) -> Result<&'a [u8], String> {
        let buffered = (self.bit_cnt / 8) as usize;
        self.byte_pos = self.byte_pos.saturating_sub(buffered);
        self.bit_buf = 0;
        self.bit_cnt = 0;
        let end = self
            .byte_pos
            .checked_add(len)
            .ok_or_else(|| "DEFLATE 存储块长度溢出".to_string())?;
        let slice = self
            .data
            .get(self.byte_pos..end)
            .ok_or_else(|| "DEFLATE 存储块截断".to_string())?;
        self.byte_pos = end;
        Ok(slice)
    }
}

struct HuffTree {
    counts: [u16; 16],
    symbols: Vec<u16>,
}

impl HuffTree {
    fn from_lengths(lengths: &[u8]) -> Result<Self, String> {
        let mut counts = [0u16; 16];
        for &l in lengths {
            if l as usize >= counts.len() {
                return Err("Huffman 码长超出 15 位上限".into());
            }
            if l > 0 {
                counts[l as usize] += 1;
            }
        }
        let mut offsets = [0usize; 16];
        let mut total = 0usize;
        for bits in 1..16 {
            offsets[bits] = total;
            total += counts[bits] as usize;
        }
        let mut symbols = vec![0u16; total];
        for (sym, &l) in lengths.iter().enumerate() {
            if l > 0 {
                symbols[offsets[l as usize]] = sym as u16;
                offsets[l as usize] += 1;
            }
        }
        Ok(Self { counts, symbols })
    }

    fn decode(&self, reader: &mut BitReader<'_>) -> Result<u16, String> {
        let mut code = 0i32;
        let mut first = 0i32;
        let mut index = 0i32;
        for bits in 1..16 {
            code |= reader.read_bits(1)? as i32;
            let count = self.counts[bits] as i32;
            if code - count < first {
                return self
                    .symbols
                    .get((index + (code - first)) as usize)
                    .copied()
                    .ok_or_else(|| "Huffman 符号索引越界".to_string());
            }
            index += count;
            first = (first + count) << 1;
            code <<= 1;
        }
        Err("无效的 Huffman 编码".into())
    }
}

fn fixed_trees() -> (HuffTree, HuffTree) {
    let mut lit = [0u8; 288];
    lit[..144].fill(8);
    lit[144..256].fill(9);
    lit[256..280].fill(7);
    lit[280..288].fill(8);
    let dist = [5u8; 32];
    (
        HuffTree::from_lengths(&lit).expect("固定字面树合法"),
        HuffTree::from_lengths(&dist).expect("固定距离树合法"),
    )
}

fn read_dynamic_trees(reader: &mut BitReader<'_>) -> Result<(HuffTree, HuffTree), String> {
    let hlit = reader.read_bits(5)? as usize + 257;
    let hdist = reader.read_bits(5)? as usize + 1;
    let hclen = reader.read_bits(4)? as usize + 4;
    let mut cl_lens = [0u8; 19];
    for &idx in &CL_ORDER[..hclen] {
        cl_lens[idx] = reader.read_bits(3)? as u8;
    }
    let cl_tree = HuffTree::from_lengths(&cl_lens)?;
    let total = hlit + hdist;
    let mut lens = Vec::with_capacity(total);
    while lens.len() < total {
        match cl_tree.decode(reader)? {
            sym @ 0..=15 => lens.push(sym as u8),
            16 => {
                let prev = *lens
                    .last()
                    .ok_or_else(|| "动态 Huffman 码长重复缺少前值".to_string())?;
                let rep = reader.read_bits(2)? as usize + 3;
                lens.resize((lens.len() + rep).min(total), prev);
            }
            17 => {
                let rep = reader.read_bits(3)? as usize + 3;
                lens.resize((lens.len() + rep).min(total), 0);
            }
            18 => {
                let rep = reader.read_bits(7)? as usize + 11;
                lens.resize((lens.len() + rep).min(total), 0);
            }
            _ => return Err("非法的码长符号".into()),
        }
    }
    Ok((
        HuffTree::from_lengths(&lens[..hlit])?,
        HuffTree::from_lengths(&lens[hlit..])?,
    ))
}

fn decode_huffman_block(
    reader: &mut BitReader<'_>,
    lit_tree: &HuffTree,
    dist_tree: &HuffTree,
    out: &mut Vec<u8>,
) -> Result<(), String> {
    loop {
        let sym = lit_tree.decode(reader)?;
        match sym {
            0..=255 => out.push(sym as u8),
            256 => break,
            257..=285 => {
                let li = (sym - 257) as usize;
                let len = LEN_BASE[li] as usize + reader.read_bits(LEN_EXTRA[li])? as usize;
                let di = dist_tree.decode(reader)? as usize;
                if di >= DIST_BASE.len() {
                    return Err("无效的 DEFLATE 距离符号".into());
                }
                let dist = DIST_BASE[di] as usize + reader.read_bits(DIST_EXTRA[di])? as usize;
                if dist == 0 || dist > out.len() {
                    return Err("DEFLATE 回溯距离越界".into());
                }
                for _ in 0..len {
                    let b = out[out.len() - dist];
                    out.push(b);
                }
            }
            _ => return Err(format!("无效的 DEFLATE 字面量符号：{sym}")),
        }
    }
    Ok(())
}

fn crc32(bytes: &[u8]) -> u32 {
    let mut crc = 0xffff_ffffu32;
    for &b in bytes {
        crc ^= u32::from(b);
        for _ in 0..8 {
            crc = if (crc & 1) != 0 {
                (crc >> 1) ^ 0xedb8_8320
            } else {
                crc >> 1
            };
        }
    }
    !crc
}

fn adler32(bytes: &[u8]) -> u32 {
    const MOD: u32 = 65521;
    let (mut a, mut b) = (1u32, 0u32);
    for &byte in bytes {
        a = (a + u32::from(byte)) % MOD;
        b = (b + a) % MOD;
    }
    (b << 16) | a
}
