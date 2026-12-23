#!/usr/bin/env python3
"""Windows PE32/PE32+ 静态导入表（IAT/ILT）Win7 兼容性检查脚本。

仅使用 Python 3 标准库直接解析 PE Import Directory Table，
不依赖宿主机安装 dumpbin 或 objdump，macOS / Linux / Windows 均可独立运行。

用法：
    python3 scripts/check-win7-imports.py <path-to-exe> [--strict-std]
"""

from __future__ import annotations

import argparse
import struct
import sys
from pathlib import Path
from typing import Dict, List, Optional, Tuple

IMAGE_DOS_SIGNATURE = b"MZ"
IMAGE_NT_SIGNATURE = b"PE\x00\x00"
PE32_MAGIC = 0x10B
PE32PLUS_MAGIC = 0x20B

# 应用层（whisker-platform-win 可控）Win7 硬阻塞静态导入禁令
FORBIDDEN_APP_DLLS = frozenset(
    {
        "shcore.dll",
        "api-ms-win-shcore-scaling-l1-1-1.dll",
    }
)
FORBIDDEN_APP_SYMBOLS = frozenset(
    {
        "SetProcessDpiAwarenessContext",
        "SetProcessDpiAwareness",
        "AdjustWindowRectExForDpi",
        "GetDpiForWindow",
        "GetDpiForMonitor",
    }
)

# Rust 1.94 std 与 Win8+ 运行时静态导入（--strict-std 模式额外验收）
STRICT_STD_DLLS = frozenset(
    {
        "bcryptprimitives.dll",
        "api-ms-win-core-synch-l1-2-0.dll",
        "combase.dll",
    }
)
STRICT_STD_SYMBOLS = frozenset(
    {
        "ProcessPrng",
        "GetSystemTimePreciseAsFileTime",
        "WaitOnAddress",
        "WakeByAddressSingle",
        "WakeByAddressAll",
    }
)


class PeParseError(ValueError):
    """PE 文件格式非法或损坏。"""


def rva_to_offset(
    rva: int, sections: List[Tuple[int, int, int, int]]
) -> Optional[int]:
    """将 RVA 映射为文件内偏移量。"""
    for virt_addr, virt_size, raw_ptr, raw_size in sections:
        span = max(virt_size, raw_size)
        if virt_addr <= rva < virt_addr + span:
            offset = raw_ptr + (rva - virt_addr)
            if offset < raw_ptr + raw_size:
                return offset
            return None
    return None


def read_cstr(data: bytes, offset: int) -> str:
    """从指定文件偏移读取以 NUL 结尾的 ASCII/UTF-8 字符串。"""
    if offset < 0 or offset >= len(data):
        raise PeParseError(f"字符串偏移越界: {offset:#x}")
    end = data.find(b"\x00", offset)
    if end == -1:
        raise PeParseError(f"字符串缺少终止符 NUL: {offset:#x}")
    return data[offset:end].decode("ascii", errors="replace")


def parse_pe_imports(path: Path) -> Tuple[str, Dict[str, List[str]]]:
    """解析 PE32/PE32+ 静态导入表，返回 (架构描述, {dll_name: [symbol_names]})。"""
    data = path.read_bytes()
    if len(data) < 0x40 or data[:2] != IMAGE_DOS_SIGNATURE:
        raise PeParseError("不是有效的 DOS/PE 文件（缺少 MZ 头）")

    pe_offset = struct.unpack_from("<I", data, 0x3C)[0]
    if pe_offset + 24 > len(data) or data[pe_offset : pe_offset + 4] != IMAGE_NT_SIGNATURE:
        raise PeParseError("缺少有效的 PE\\0\\0 签名")

    coff_offset = pe_offset + 4
    (
        _machine,
        num_sections,
        _timestamp,
        _sym_ptr,
        _num_syms,
        opt_header_size,
        _characteristics,
    ) = struct.unpack_from("<HHIIIHH", data, coff_offset)

    opt_offset = coff_offset + 20
    if opt_offset + opt_header_size > len(data) or opt_header_size < 2:
        raise PeParseError("Optional Header 长度非法或文件被截断")

    magic = struct.unpack_from("<H", data, opt_offset)[0]
    if magic == PE32_MAGIC:
        arch = "PE32"
        dd_offset = opt_offset + 96
        num_rva_offset = opt_offset + 92
        entry_size = 4
        ordinal_flag = 0x80000000
    elif magic == PE32PLUS_MAGIC:
        arch = "PE32+"
        dd_offset = opt_offset + 112
        num_rva_offset = opt_offset + 108
        entry_size = 8
        ordinal_flag = 0x8000000000000000
    else:
        raise PeParseError(f"未知的 Optional Header Magic: {magic:#x}")

    num_data_dirs = struct.unpack_from("<I", data, num_rva_offset)[0]
    if num_data_dirs < 2 or dd_offset + 16 > opt_offset + opt_header_size:
        return arch, {}

    # Data Directory[1] = Import Directory Table
    import_rva, _import_size = struct.unpack_from("<II", data, dd_offset + 8)
    if import_rva == 0:
        return arch, {}

    sec_offset = opt_offset + opt_header_size
    sections: List[Tuple[int, int, int, int]] = []
    for i in range(num_sections):
        entry_off = sec_offset + i * 40
        if entry_off + 40 > len(data):
            raise PeParseError("Section Header 越界")
        virt_size, virt_addr, raw_size, raw_ptr = struct.unpack_from(
            "<IIII", data, entry_off + 8
        )
        sections.append((virt_addr, virt_size, raw_ptr, raw_size))

    imp_off = rva_to_offset(import_rva, sections)
    if imp_off is None:
        raise PeParseError(f"无法将 Import Directory RVA {import_rva:#x} 映射到文件偏移")

    imports: Dict[str, List[str]] = {}
    cursor = imp_off
    while cursor + 20 <= len(data):
        orig_first_thunk, _time_stamp, _fwd_chain, name_rva, first_thunk = (
            struct.unpack_from("<IIIII", data, cursor)
        )
        cursor += 20
        if (
            orig_first_thunk == 0
            and name_rva == 0
            and first_thunk == 0
        ):
            break

        name_off = rva_to_offset(name_rva, sections)
        if name_off is None:
            raise PeParseError(f"无法解析 DLL 名称 RVA {name_rva:#x}")
        dll_name = read_cstr(data, name_off)

        thunk_rva = orig_first_thunk if orig_first_thunk != 0 else first_thunk
        symbols = imports.setdefault(dll_name, [])
        if thunk_rva == 0:
            continue

        thunk_off = rva_to_offset(thunk_rva, sections)
        if thunk_off is None:
            raise PeParseError(f"无法解析 {dll_name} 的导入表 Thunk RVA {thunk_rva:#x}")

        fmt = "<Q" if entry_size == 8 else "<I"
        while thunk_off + entry_size <= len(data):
            val = struct.unpack_from(fmt, data, thunk_off)[0]
            thunk_off += entry_size
            if val == 0:
                break
            if val & ordinal_flag:
                ordinal = val & 0xFFFF
                symbols.append(f"#{ordinal}")
            else:
                hint_name_rva = val & 0x7FFFFFFF
                hn_off = rva_to_offset(hint_name_rva, sections)
                if hn_off is None or hn_off + 2 >= len(data):
                    raise PeParseError(
                        f"无法解析 {dll_name} 的符号名 RVA {hint_name_rva:#x}"
                    )
                sym_name = read_cstr(data, hn_off + 2)
                symbols.append(sym_name)

    return arch, imports


def inspect_imports(
    imports: Dict[str, List[str]], strict_std: bool
) -> Tuple[List[str], List[str]]:
    """按默认规则（应用层）与 --strict-std（Rust std 层）分别检出违规静态导入。"""
    app_hits: List[str] = []
    std_hits: List[str] = []

    for dll_name, symbols in sorted(imports.items(), key=lambda kv: kv[0].lower()):
        dll_lower = dll_name.lower()
        if dll_lower in FORBIDDEN_APP_DLLS:
            app_hits.append(f"DLL:{dll_name}")
        if strict_std and dll_lower in STRICT_STD_DLLS:
            std_hits.append(f"DLL:{dll_name}")

        for sym in symbols:
            if sym in FORBIDDEN_APP_SYMBOLS:
                app_hits.append(f"{dll_name}!{sym}")
            elif strict_std and sym in STRICT_STD_SYMBOLS:
                std_hits.append(f"{dll_name}!{sym}")

    return app_hits, std_hits


def main(argv: List[str]) -> int:
    parser = argparse.ArgumentParser(
        description="检查 Windows PE32/PE32+ 可执行文件的 Win7 静态导入表兼容性。"
    )
    parser.add_argument("exe", type=Path, help="待检查的 .exe 或 .dll 路径")
    parser.add_argument(
        "--strict-std",
        action="store_true",
        help="额外检查 Rust 1.94 std 引入的 Win8/10+ 静态导入符号（用于 Win7 Thunk 链接验收）",
    )
    args = parser.parse_args(argv)

    if not args.exe.is_file():
        print(f"错误：找不到目标文件：{args.exe}", file=sys.stderr)
        return 2

    try:
        arch, imports = parse_pe_imports(args.exe)
    except (OSError, PeParseError) as exc:
        print(f"错误：解析 PE 导入表失败：{exc}", file=sys.stderr)
        return 2

    total_syms = sum(len(v) for v in imports.values())
    print(f"目标：{args.exe}（{arch}，共导入 {len(imports)} 个 DLL，{total_syms} 个符号）")
    print("静态导入 DLL 清单：")
    for dll_name, symbols in sorted(imports.items(), key=lambda kv: kv[0].lower()):
        print(f"  - {dll_name} ({len(symbols)} symbols)")

    app_hits, std_hits = inspect_imports(imports, strict_std=args.strict_std)

    print("\n[应用层 Win7 阻塞项检查（默认模式）]")
    if app_hits:
        for hit in app_hits:
            print(f"  FAIL  {hit}")
    else:
        print("  PASS  未命中任何禁止的应用层 Win7 阻塞 DLL/符号。")

    if args.strict_std:
        print("\n[Rust std Win8/10+ 符号检查（--strict-std）]")
        if std_hits:
            for hit in std_hits:
                print(f"  FAIL  {hit}")
        else:
            print("  PASS  未命中任何 Rust std Win8/10+ 静态导入符号。")

    failed = bool(app_hits) or (args.strict_std and bool(std_hits))
    if failed:
        print(
            f"\n结果：未通过（应用层命中 {len(app_hits)} 项"
            + (f"，std 层命中 {len(std_hits)} 项" if args.strict_std else "")
            + "）"
        )
        return 1

    print("\n结果：通过")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
