//! RFC 1951 Huffman 树构建、解码以及固定与动态码表读取。

use super::BitReader;

const CL_ORDER: [usize; 19] = [
    16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15,
];

pub(super) struct HuffTree {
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

    pub(super) fn decode(&self, reader: &mut BitReader<'_>) -> Result<u16, String> {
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

pub(super) fn fixed_trees() -> (HuffTree, HuffTree) {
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

pub(super) fn read_dynamic_trees(
    reader: &mut BitReader<'_>,
) -> Result<(HuffTree, HuffTree), String> {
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
