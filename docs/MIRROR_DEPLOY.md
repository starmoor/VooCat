# VooCat 香港镜像下载站部署指南

本文档说明如何在香港服务器部署纯静态 VooCat 镜像下载站，并接入 GitHub Actions 自动同步，使无法直连 GitHub 的用户也能下载与自动更新。

## 1. 工作原理

- **静态托管**：镜像站仅托管 `index.html`、`latest.json` 与 `releases/*.zip(.sha256)`，无需后端进程。
- **自动双源回退**：当 GitHub 仓库变量 `VOOCAT_MIRROR_URL` 已配置时，Release 构建会自动把 `VOOCAT_UPDATE_URL=<VOOCAT_MIRROR_URL>/latest.json` 编入 `voocat.exe`；客户端检查更新时优先访问镜像源，若镜像不可达则自动回退到官方 GitHub Releases。
- **原子发布**：GitHub Actions 先同步 `releases/` 下的安装包与 `.sha256`，再通过 `mv *.tmp` 原子替换 `latest.json` 与 `index.html`，避免客户端读到半截文件。

## 2. 服务器端初始化（二选一：Caddy 或 Nginx）

1. 在香港服务器创建静态根目录（示例为 `/var/www/voocat`）：
   ```sh
   sudo mkdir -p /var/www/voocat/releases
   sudo chown -R <deploy_user>:<deploy_user> /var/www/voocat
   ```
2. 任选一套配置模板部署 HTTPS：
   - **Caddy（推荐，自动 HTTPS）**：复制 `deploy/mirror/Caddyfile`，替换域名后重载 Caddy。
   - **Nginx**：复制 `deploy/mirror/nginx.conf`，替换域名与证书路径后 `nginx -t && systemctl reload nginx`。
3. 为 GitHub Actions 创建专用 SSH 密钥对，将公钥加入 `<deploy_user>` 的 `~/.ssh/authorized_keys`。

## 3. 配置 GitHub 仓库 Variables 与 Secrets

在仓库 `Settings → Secrets and variables → Actions` 中添加：

- **Variables（明文变量）**：
  - `VOOCAT_MIRROR_URL`：镜像公开访问前缀，不含末尾斜杠（例如 `https://<你的域名>` 或 `https://<你的域名>/voocat`）
  - `HK_SSH_PORT`（可选）：SSH 端口，未设时默认 `22`
- **Secrets（机密变量）**：
  - `HK_SSH_HOST`：香港服务器域名或 IP
  - `HK_SSH_USER`：部署用 SSH 用户名
  - `HK_SSH_KEY`：专用私钥（OpenSSH PEM 格式）
  - `HK_WEB_ROOT`：服务器静态目录绝对路径（例如 `/var/www/voocat`）

未配置上述变量/密钥时，`.github/workflows/release.yml` 会自动跳过镜像同步步骤，不影响正常 GitHub Release 发布。

## 4. 本地手动生成与补传已有版本

如需先为已有版本（如 `v0.2.0-beta.1`）生成镜像目录并手动同步，可直接运行：

```sh
python3 scripts/build-mirror-site.py \
  --version 0.2.0-beta.1 \
  --zip dist/voocat-0.2.0-beta.1-windows-x86_64.zip \
  --base-url "https://<你的域名>" \
  --out-dir /tmp/voocat-mirror
```

随后先将 `/tmp/voocat-mirror/releases/` 同步到服务器，再将 `latest.json` 与 `index.html` 原子替换到根目录即可。
