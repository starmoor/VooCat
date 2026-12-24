#!/usr/bin/env python3
"""生成 VooCat 静态镜像下载站产物：latest.json、.sha256、releases/<zip> 与 index.html。"""

from __future__ import annotations

import argparse
import hashlib
import html
import json
import re
import shutil
from datetime import datetime, timezone
from pathlib import Path


def sha256_file(path: Path) -> str:
    h = hashlib.sha256()
    with path.open("rb") as f:
        for chunk in iter(lambda: f.read(1024 * 1024), b""):
            h.update(chunk)
    return h.hexdigest()


def extract_changelog_section(changelog_path: Path, version: str) -> str:
    if not changelog_path.is_file():
        return ""
    text = changelog_path.read_text(encoding="utf-8")
    pattern = re.compile(
        rf"^##\s+\[v?{re.escape(version)}\][^\n]*\n(.*?)(?=^##\s+\[|\Z)",
        re.MULTILINE | re.DOTALL,
    )
    m = pattern.search(text)
    if not m:
        return ""
    return m.group(1).strip()


def format_size(size_bytes: int) -> str:
    if size_bytes >= 1024 * 1024:
        return f"{size_bytes / (1024 * 1024):.2f} MB"
    if size_bytes >= 1024:
        return f"{size_bytes / 1024:.1f} KB"
    return f"{size_bytes} B"


def render_notes_html(notes: str) -> str:
    if not notes.strip():
        return "<p>本次版本包含体验优化与问题修复。</p>"
    out: list[str] = []
    in_list = False
    for raw in notes.splitlines():
        line = raw.strip()
        if not line:
            continue
        if line.startswith("### "):
            if in_list:
                out.append("</ul>")
                in_list = False
            out.append(f"<h3>{html.escape(line[4:].strip())}</h3>")
        elif line.startswith("- "):
            if not in_list:
                out.append("<ul>")
                in_list = True
            body = html.escape(line[2:].strip())
            body = re.sub(r"\*\*(.+?)\*\*", r"<strong>\1</strong>", body)
            body = re.sub(r"`([^`]+)`", r"<code>\1</code>", body)
            out.append(f"<li>{body}</li>")
        else:
            if in_list:
                out.append("</ul>")
                in_list = False
            out.append(f"<p>{html.escape(line)}</p>")
    if in_list:
        out.append("</ul>")
    return "\n".join(out)


def render_index_html(
    *,
    version: str,
    zip_name: str,
    download_url: str,
    sha256_url: str,
    manifest_url: str,
    github_url: str,
    sha256: str,
    size_bytes: int,
    notes: str,
    built_at: str,
) -> str:
    v_esc = html.escape(version)
    zip_esc = html.escape(zip_name)
    dl_esc = html.escape(download_url)
    sha_url_esc = html.escape(sha256_url)
    manifest_esc = html.escape(manifest_url)
    gh_btn = (
        f'<a class="btn-ghost" href="{html.escape(github_url)}" target="_blank" rel="noopener">GitHub Release</a>'
        if github_url
        else ""
    )
    sha_esc = html.escape(sha256)
    size_esc = html.escape(format_size(size_bytes))
    built_esc = html.escape(built_at)
    notes_html = render_notes_html(notes)
    badge = "Pre-release" if "-" in version else "Stable"
    return f"""<!doctype html>
<html lang="zh-CN">
<head>
  <meta charset="utf-8">
  <meta name="viewport" content="width=device-width, initial-scale=1">
  <title>VooCat v{v_esc} — 镜像下载站</title>
  <style>
    :root {{
      --bg: #f6f5f2;
      --card: #ffffff;
      --text: #1c1b18;
      --muted: #66625a;
      --border: #e5e1d8;
      --accent: #d96b27;
      --accent-hover: #be5819;
      --code-bg: #f1eee8;
    }}
    @media (prefers-color-scheme: dark) {{
      :root {{
        --bg: #141416;
        --card: #1d1e22;
        --text: #f2efe9;
        --muted: #a4a097;
        --border: #2e3038;
        --accent: #eb8242;
        --accent-hover: #f3955a;
        --code-bg: #262830;
      }}
    }}
    * {{ box-sizing: border-box; }}
    body {{
      margin: 0;
      font-family: -apple-system, BlinkMacSystemFont, "Segoe UI", "PingFang SC", "Microsoft YaHei", sans-serif;
      background: var(--bg);
      color: var(--text);
      line-height: 1.65;
      padding: 32px 16px 64px;
    }}
    .wrap {{ max-width: 760px; margin: 0 auto; }}
    .card {{
      background: var(--card);
      border: 1px solid var(--border);
      border-radius: 16px;
      padding: 28px;
      margin-bottom: 18px;
    }}
    .header {{ display: flex; align-items: center; gap: 12px; flex-wrap: wrap; }}
    h1 {{ margin: 0; font-size: 28px; letter-spacing: -0.02em; }}
    .badge {{
      font-size: 12px;
      padding: 3px 10px;
      border-radius: 999px;
      background: var(--code-bg);
      color: var(--muted);
      border: 1px solid var(--border);
    }}
    .sub {{ color: var(--muted); margin: 8px 0 20px; }}
    .actions {{ display: flex; gap: 12px; flex-wrap: wrap; align-items: center; }}
    .btn {{
      display: inline-block;
      background: var(--accent);
      color: #fff;
      text-decoration: none;
      font-weight: 600;
      padding: 11px 20px;
      border-radius: 10px;
    }}
    .btn:hover {{ background: var(--accent-hover); }}
    .btn-ghost {{
      display: inline-block;
      color: var(--text);
      text-decoration: none;
      padding: 10px 16px;
      border-radius: 10px;
      border: 1px solid var(--border);
    }}
    .meta {{
      margin-top: 18px;
      font-size: 13px;
      color: var(--muted);
      display: grid;
      gap: 6px;
    }}
    code {{
      background: var(--code-bg);
      padding: 2px 6px;
      border-radius: 6px;
      font-family: ui-monospace, SFMono-Regular, Menlo, Consolas, monospace;
      font-size: 12.5px;
      word-break: break-all;
    }}
    h2 {{ margin: 0 0 12px; font-size: 18px; }}
    h3 {{ margin: 16px 0 8px; font-size: 15px; }}
    ul {{ margin: 0; padding-left: 20px; }}
    li {{ margin: 6px 0; }}
    .footer {{ text-align: center; font-size: 12.5px; color: var(--muted); margin-top: 24px; }}
  </style>
</head>
<body>
  <div class="wrap">
    <section class="card">
      <div class="header">
        <h1>VooCat v{v_esc}</h1>
        <span class="badge">{badge} · Windows x86_64 便携版</span>
      </div>
      <p class="sub">常驻桌面的活猫伙伴 · 香港镜像直连下载，无需访问 GitHub，单文件绿色运行。</p>
      <div class="actions">
        <a class="btn" href="{dl_esc}">下载 {zip_esc}（{size_esc}）</a>
        <a class="btn-ghost" href="{sha_url_esc}">SHA-256 校验文件</a>
        {gh_btn}
      </div>
      <div class="meta">
        <div>SHA-256：<code>{sha_esc}</code></div>
        <div>应用内自动更新源：<code>{manifest_esc}</code>（设置 → 软件更新 → 自定义更新链接）</div>
        <div>同步时间：{built_esc}</div>
      </div>
    </section>
    <section class="card">
      <h2>版本更新说明</h2>
      {notes_html}
    </section>
    <div class="footer">VooCat Mirror · 由 GitHub Actions 自动构建并同步</div>
  </div>
</body>
</html>
"""


def main() -> int:
    parser = argparse.ArgumentParser(description="Build VooCat static mirror site")
    parser.add_argument("--version", required=True, help="Version without leading v, e.g. 0.2.0-beta.1")
    parser.add_argument("--zip", required=True, type=Path, help="Path to voocat-<ver>-windows-x86_64.zip")
    parser.add_argument("--base-url", required=True, help="Public mirror base URL without trailing slash")
    parser.add_argument("--out-dir", required=True, type=Path, help="Output directory for mirror files")
    parser.add_argument("--changelog", type=Path, default=Path("CHANGELOG.md"), help="Path to CHANGELOG.md")
    parser.add_argument("--github-url", default="", help="Optional GitHub Release URL")
    args = parser.parse_args()

    version = args.version.strip().lstrip("vV")
    base_url = args.base_url.strip().rstrip("/")
    zip_src: Path = args.zip.resolve()
    if not zip_src.is_file():
        raise SystemExit(f"zip not found: {zip_src}")

    out_dir: Path = args.out_dir.resolve()
    releases_dir = out_dir / "releases"
    releases_dir.mkdir(parents=True, exist_ok=True)

    zip_name = zip_src.name
    zip_dst = releases_dir / zip_name
    if zip_src != zip_dst:
        shutil.copy2(zip_src, zip_dst)

    digest = sha256_file(zip_dst)
    size_bytes = zip_dst.stat().st_size
    sha_name = f"{zip_name}.sha256"
    (releases_dir / sha_name).write_text(f"{digest}  {zip_name}\n", encoding="utf-8")

    notes = extract_changelog_section(args.changelog, version)
    download_url = f"{base_url}/releases/{zip_name}"
    sha256_url = f"{base_url}/releases/{sha_name}"
    manifest_url = f"{base_url}/latest.json"
    page_url = f"{base_url}/"
    github_url = args.github_url.strip()

    manifest = {
        "version": version,
        "notes": notes,
        "download_url": download_url,
        "sha256": digest,
        "sha256_url": sha256_url,
        "size": size_bytes,
        "page_url": page_url,
    }
    (out_dir / "latest.json").write_text(
        json.dumps(manifest, ensure_ascii=False, indent=2) + "\n",
        encoding="utf-8",
    )

    built_at = datetime.now(timezone.utc).strftime("%Y-%m-%d %H:%M UTC")
    index_html = render_index_html(
        version=version,
        zip_name=zip_name,
        download_url=download_url,
        sha256_url=sha256_url,
        manifest_url=manifest_url,
        github_url=github_url,
        sha256=digest,
        size_bytes=size_bytes,
        notes=notes,
        built_at=built_at,
    )
    (out_dir / "index.html").write_text(index_html, encoding="utf-8")
    print(f"Mirror site built in {out_dir} (v{version}, {format_size(size_bytes)}, sha256={digest[:12]}...)")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
