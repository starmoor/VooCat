//! 轻量 ZIP 解包器：使用工作区 `flate2` 从发布压缩包中安全提取目标 `voocat.exe` 字节。

use std::io::Read as _;

use flate2::read::DeflateDecoder;

const EOCD_SIG: [u8; 4] = [0x50, 0x4b, 0x05, 0x06];
const CD_SIG: [u8; 4] = [0x50, 0x4b, 0x01, 0x02];
const LOCAL_SIG: [u8; 4] = [0x50, 0x4b, 0x03, 0x04];
/// 单个解压后的可执行文件上限（128 MiB），防止恶意 zip 炸弹耗尽内存。
const MAX_EXTRACTED_BYTES: usize = 128 * 1024 * 1024;

fn u16_le(buf: &[u8], off: usize) -> Option<u16> {
    let bytes: [u8; 2] = buf.get(off..off + 2)?.try_into().ok()?;
    Some(u16::from_le_bytes(bytes))
}

fn u32_le(buf: &[u8], off: usize) -> Option<u32> {
    let bytes: [u8; 4] = buf.get(off..off + 4)?.try_into().ok()?;
    Some(u32::from_le_bytes(bytes))
}

/// 从 ZIP 压缩包字节流中查找并提取 `voocat.exe`（支持嵌套目录如 `voocat-0.2.0-windows-x86_64/voocat.exe`）。
pub(crate) fn extract_voocat_exe(zip_bytes: &[u8]) -> Result<Vec<u8>, String> {
    if zip_bytes.len() < 22 {
        return Err("更新压缩包过小或已损坏".to_string());
    }
    let search_start = zip_bytes.len().saturating_sub(22 + 65_535);
    let eocd_pos = (search_start..=zip_bytes.len() - 22)
        .rev()
        .find(|&pos| zip_bytes.get(pos..pos + 4) == Some(&EOCD_SIG))
        .ok_or_else(|| "更新压缩包缺少 ZIP 目录尾".to_string())?;

    let entry_count = u16_le(zip_bytes, eocd_pos + 10).ok_or("ZIP 条目数损坏")? as usize;
    let cd_size = u32_le(zip_bytes, eocd_pos + 12).ok_or("ZIP 目录大小损坏")? as usize;
    let cd_off = u32_le(zip_bytes, eocd_pos + 16).ok_or("ZIP 目录偏移损坏")? as usize;
    let cd_end = cd_off
        .checked_add(cd_size)
        .filter(|&e| e <= zip_bytes.len())
        .ok_or_else(|| "ZIP 中央目录越界".to_string())?;

    let mut cursor = cd_off;
    for _ in 0..entry_count {
        if cursor + 46 > cd_end || zip_bytes.get(cursor..cursor + 4) != Some(&CD_SIG) {
            return Err("ZIP 中央目录记录损坏".to_string());
        }
        let method = u16_le(zip_bytes, cursor + 10).ok_or("ZIP 压缩方式损坏")?;
        let comp_size = u32_le(zip_bytes, cursor + 20).ok_or("ZIP 压缩大小损坏")? as usize;
        let uncomp_size = u32_le(zip_bytes, cursor + 24).ok_or("ZIP 原大小损坏")? as usize;
        let name_len = u16_le(zip_bytes, cursor + 28).ok_or("ZIP 文件名长度损坏")? as usize;
        let extra_len = u16_le(zip_bytes, cursor + 30).ok_or("ZIP 扩展长度损坏")? as usize;
        let comment_len = u16_le(zip_bytes, cursor + 32).ok_or("ZIP 注释长度损坏")? as usize;
        let local_off = u32_le(zip_bytes, cursor + 42).ok_or("ZIP 本地头偏移损坏")? as usize;

        let name_start = cursor + 46;
        let name_end = name_start + name_len;
        let name_bytes = zip_bytes
            .get(name_start..name_end)
            .ok_or("ZIP 文件名越界")?;
        let name = String::from_utf8_lossy(name_bytes);
        cursor = name_end
            .checked_add(extra_len)
            .and_then(|v| v.checked_add(comment_len))
            .ok_or("ZIP 目录游标溢出")?;

        if is_target_exe_entry(&name) {
            if uncomp_size > MAX_EXTRACTED_BYTES {
                return Err(format!(
                    "压缩包内 voocat.exe 体积过大（{} MB）",
                    uncomp_size / (1024 * 1024)
                ));
            }
            return read_local_entry(zip_bytes, local_off, method, comp_size, uncomp_size);
        }
    }

    Err("更新压缩包中未找到 voocat.exe".to_string())
}

pub(super) fn is_target_exe_entry(name: &str) -> bool {
    if name.contains("..")
        || name.starts_with('/')
        || name.starts_with('\\')
        || name.contains(':')
        || name.chars().any(char::is_control)
    {
        return false;
    }
    let file_name = name.rsplit(['/', '\\']).next().unwrap_or("");
    file_name.eq_ignore_ascii_case("voocat.exe")
}

fn read_local_entry(
    zip_bytes: &[u8],
    local_off: usize,
    method: u16,
    comp_size: usize,
    uncomp_size: usize,
) -> Result<Vec<u8>, String> {
    if local_off + 30 > zip_bytes.len()
        || zip_bytes.get(local_off..local_off + 4) != Some(&LOCAL_SIG)
    {
        return Err("ZIP 本地文件头损坏".to_string());
    }
    let name_len = u16_le(zip_bytes, local_off + 26).ok_or("ZIP 本地文件名长度损坏")? as usize;
    let extra_len = u16_le(zip_bytes, local_off + 28).ok_or("ZIP 本地扩展长度损坏")? as usize;
    let data_start = local_off
        .checked_add(30)
        .and_then(|v| v.checked_add(name_len))
        .and_then(|v| v.checked_add(extra_len))
        .ok_or("ZIP 数据偏移溢出")?;
    let data_end = data_start
        .checked_add(comp_size)
        .filter(|&e| e <= zip_bytes.len())
        .ok_or("ZIP 条目数据越界")?;
    let payload = &zip_bytes[data_start..data_end];

    match method {
        0 => {
            if comp_size > MAX_EXTRACTED_BYTES {
                return Err("压缩包内 voocat.exe 超出安全体积上限".to_string());
            }
            Ok(payload.to_vec())
        }
        8 => {
            let mut decoder = DeflateDecoder::new(payload);
            let mut out = Vec::with_capacity(uncomp_size.min(MAX_EXTRACTED_BYTES));
            let mut limited = decoder.by_ref().take((MAX_EXTRACTED_BYTES + 1) as u64);
            limited
                .read_to_end(&mut out)
                .map_err(|e| format!("解压 voocat.exe 失败：{e}"))?;
            if out.len() > MAX_EXTRACTED_BYTES {
                return Err("解压后的 voocat.exe 超出安全体积上限".to_string());
            }
            Ok(out)
        }
        other => Err(format!("不支持的 ZIP 压缩方式：{other}")),
    }
}
