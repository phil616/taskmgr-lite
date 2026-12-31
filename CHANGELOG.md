# 更新记录

## v1.0.0

Taskmgr Lite 首次独立发布。应用使用 Rust 和 GPUI 构建，在本机的 SQLite 文件中保存工作区，无需登录或运行服务器。

- 用项目整理 Markdown 待办，查看进度，给多条待办关联同一个倒计时或正计时。
- 记录时间、计数和数值目标，在仪表盘查看到期提醒。可选系统通知和 SMTP 邮件。
- 管理 X.509 证书与 OpenPGP 公钥，创建到期倒计时，导入或导出 JSON 备份。

### 下载与运行

| 系统 | 单文件下载 | 含说明和许可证的压缩包 |
| --- | --- | --- |
| Windows x64 | 双击 `taskmgr-lite-1.0.0-windows-x64.exe` | 解压 `taskmgr-lite-1.0.0-windows-x64.zip`，运行 `TaskmgrLite.exe` |
| Linux x64 | 给 `taskmgr-lite-1.0.0-linux-x64` 添加执行权限后运行 | 解压 `taskmgr-lite-1.0.0-linux-x64.tar.gz`，运行 `./bin/taskmgr-lite` |

Linux 版在 Ubuntu 24.04 上构建，支持 X11 和 Wayland。下载单文件后可在终端执行以下命令。

```sh
chmod +x taskmgr-lite-1.0.0-linux-x64
./taskmgr-lite-1.0.0-linux-x64
```

`SHA256SUMS` 列出了四个下载文件的 SHA-256。Linux 可在下载目录执行 `sha256sum -c --ignore-missing SHA256SUMS`，Windows 可在 PowerShell 中用 `Get-FileHash` 核对。

**从旧版迁移**　Taskmgr Lite 使用独立的数据目录。请先关闭旧版，再用 `--db` 打开原 GPUI 数据库的副本，或从设置页导入 JSON 备份。详见[数据与迁移](https://github.com/phil616/taskmgr-lite/blob/v1.0.0/README.md#数据与迁移)。
