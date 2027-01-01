# Taskmgr Lite

用 Rust、GPUI 和 SQLite 构建的本地桌面任务管理器。把 Markdown 待办、项目进度、计时器和证书到期提醒放在同一个工作区。所有数据保存在本机，无需注册或启动服务器。

[下载最新版本](https://github.com/phil616/taskmgr-lite/releases/latest) · [更新记录](CHANGELOG.md) · [反馈问题](https://github.com/phil616/taskmgr-lite/issues/new/choose)

![Taskmgr Lite 仪表盘，展示示例项目、待办清单和到期提醒](docs/dashboard.png)

## 下载与启动

在 [GitHub Releases](https://github.com/phil616/taskmgr-lite/releases) 选择对应平台的单文件或压缩包。两种下载方式提供相同的可执行程序，压缩包还包含说明和许可证。首次启动会创建一个空工作区，上图为示例数据。

| 系统 | 单文件 | 压缩包 |
| --- | --- | --- |
| Windows x64 | 双击文件名以 `-windows-x64.exe` 结尾的程序 | 解压 ZIP 后运行 `TaskmgrLite.exe` |
| Linux x64 | 下载以 `-linux-x64` 结尾的文件，加上执行权限后运行 | 解压 tar.gz 后运行 `./bin/taskmgr-lite`，可选安装桌面入口及图标 |

Linux 发布版在 Ubuntu 24.04 上构建。使用 X11 或 Wayland 桌面环境，并安装图形驱动和中文字体。在 Ubuntu 上如缺少运行库，可安装 `libxcb1 libxkbcommon0 libxkbcommon-x11-0 fonts-noto-cjk`。下载单文件后，在下载目录执行以下命令。

~~~sh
chmod +x ./taskmgr-lite-*-linux-x64
./taskmgr-lite-*-linux-x64
~~~

每次发布附带 `SHA256SUMS`。下载校验清单和所需文件后，Linux 可执行 `sha256sum -c --ignore-missing SHA256SUMS`。Windows 可在 PowerShell 中执行 `Get-FileHash .\taskmgr-lite-*-windows-x64.exe`，与清单中的值比较。

## 从源码运行

先安装 [rustup](https://rustup.rs/)，再准备对应平台的构建工具。仓库的 `rust-toolchain.toml` 和 `Cargo.lock` 固定工具链及依赖版本。SQLite 随程序编译。

~~~sh
cargo run --release --locked
~~~

- **Linux** 支持 X11 和 Wayland。需有可用的图形驱动和中文字体。Ubuntu 24.04 可使用下方命令安装构建依赖。桌面环境通常已提供系统文件选择器，在缺少桌面门户时也可以手工填写路径。
- **Windows** 推荐安装 Visual Studio 的「使用 C++ 的桌面开发」工作负载及 Windows SDK，使用 MSVC 工具链构建。GPUI 需要 SDK 中的 `fxc.exe` 编译 Direct3D 着色器，运行时需要 DirectWrite 和 Direct Manipulation。
- **macOS** 安装 Xcode 命令行工具。应用使用 Metal。构建原生应用包的方法见文末。

~~~sh
sudo apt-get update
sudo apt-get install -y build-essential pkg-config libfontconfig1-dev libfreetype6-dev \
  libxcb1-dev libxkbcommon-dev libxkbcommon-x11-dev libwayland-dev fonts-noto-cjk
~~~

## 数据与迁移

设置页可以复制数据库路径，或在系统文件管理器中定位文件。默认位置如下。

| 系统 | 数据库 |
| --- | --- |
| Linux | `$XDG_DATA_HOME/taskmgr-lite/taskmgr.sqlite3`，未设置时为 `~/.local/share/taskmgr-lite/taskmgr.sqlite3` |
| Windows | `%LOCALAPPDATA%\taskmgr-lite\taskmgr.sqlite3` |
| macOS | `~/Library/Application Support/taskmgr-lite/taskmgr.sqlite3` |

可用 `--db` 指定另一个文件，父目录会自动创建。不同文件对应独立工作区。

~~~sh
cargo run --release --locked -- --db ./data/my-tasks.sqlite3
~~~

SQLite 使用回滚日志模式，写入或崩溃恢复期间可能出现临时日志。正常关闭后，复制一个数据库文件即可保留整个工作区，包括收件邮箱、缩放和窗口大小。运行中如需备份，请在应用里导出 JSON。数据库和备份均未加密，请保存在可信的位置。

多个窗口可以打开同一个工作区。计数操作会按顺序写入。若正在编辑的待办、单元或项目已在另一窗口更改，应用会提示冲突，请关闭表单、刷新并重新编辑。

**从原 Taskmgr 的 GPUI 版迁移**　Taskmgr Lite 使用独立的数据目录和应用标识。关闭旧应用后，将原 `taskmgr/taskmgr.sqlite3` 复制到新目录，或用 `--db` 指定该副本。若新目录已有工作区，可改用 JSON 合并导入。首次打开 GPUI 2.0 数据库会自动升级结构，请保留原文件以便回退。

**从 JSON 备份迁移**

1. 在旧版的设置页导出 JSON 备份。保留原始备份，以便核对。
2. 在新应用的「设置 → 本地数据」中选择导入方式，然后点击「导入备份」。首次启动也可从仪表盘直接选择「导入备份」，默认使用合并模式。
3. 核对文件名和各类记录数量。合并导入会更新相同 ID 的记录，保留其他本地记录。覆盖恢复会替换当前工作区的全部业务数据。
4. 确认导入。应用会在后台写入，任一写入失败会回滚整个事务。旧版中指向已删除单元的日志、通知和失效的附件关联会跳过并提示数量。

支持旧版 `ops-task-manager-backup` 和 `ops-task-manager-export` 格式，兼容带 BOM 的 UTF-8、UTF-16 LE 和 UTF-16 BE。JSON 包含项目、单元、数值变更、通知、证书及原件和关联。含待办的备份使用 schema 4，`data.todo_items` 保存待办、完成时间和关联。没有待办时仍导出 schema 3。导入旧备份时，合并模式会保留本地待办，覆盖模式会清空它们。更早版本按分组保存的 `todos` 不会自动转换成项目待办。

界面偏好、邮箱和认证相关数据不会随 JSON 迁移。导入时会重新解析证书并校对指纹。程序不会主动访问旧版服务或改写旧服务的数据库。

## 待办事项

从仪表盘或侧栏进入「待办事项」，点击「新建待办」。只需填写单行纯文本标题，最多 128 个字符。描述可写最多 10000 个字符的 Markdown，编辑时点击「预览」即可核对效果。保存后点击列表中的标题，可查看[渲染后的描述和计时详情](docs/todo-detail.png)。

![待办列表按截止时间排列，显示所属项目、关联单元、剩余时间、持续时长及已完成事项](docs/todos.png)

每条待办可以不分配项目，也可以归入一个项目。项目详情支持直接新建和批量移入已有待办，不限制数量。「查看全部」会打开筛选后的分页列表。选择「未分配项目」可以集中整理尚未归类的事项。

| 计时方式 | 保存后的效果 |
| --- | --- |
| 不计时 | 只保存待办。已有计时关联会解除，原单元保留。 |
| 关联已有 | 搜索并选择时间倒计时或时间正计时单元，多条待办可共用一个单元。 |
| 设置截止 | 选择截止时间，同时创建同名的时间倒计时，显示剩余时间或超期时长。 |
| 记录时长 | 设置开始时间，同时创建同名的时间正计时，显示持续时长。 |

新建的计时单元会沿用待办当时的项目。之后，待办和计时单元可以分别调整项目归属。在时间单元详情中也可以新建或批量关联待办。删除项目或计时单元只会解除对应关联，待办会保留。

勾选待办即可完成，再次点击可重新打开。完成后按完成时刻计算用时或是否按时完成，重新打开后按当前时间计算。修改计时单元的起止时间会同步影响关联待办。**完成待办不会停止共享计时器或关闭单元提醒**，如需调整提醒，请打开对应单元。

待办可按标题、描述和项目查找。未完成事项按截止时间从早到晚排列，已完成事项按完成时间倒序排列。「今天截止」和「已超期」只统计未完成待办，同一条待办可以同时满足两项条件。日期按北京时间计算。

## 工作区

- **仪表盘** 汇总活跃单元、七天内到期、已超期和未读通知。点击统计卡可查看对应的筛选结果。右侧可以快速创建单元，查看项目进度。
- **计时单元** 支持时间倒计时、时间正计时、数值目标和累计计数。可按标题、描述、标签、项目、状态、优先级和类型查找，按创建时间、更新时间、优先级和截止时间排序，并切换卡片或列表。
- **时间与数值** 时间按北京时间输入与显示，可使用日历。时间留空时可先管理任务，之后补齐。暂停、完成或归档会停止提醒，绝对起止时间保持不变。数值按十进制保存，支持小数步长、允许超出目标、直接设值和备注。详情页显示每次变更前后的数值和时间。
- **项目** 支持 Markdown 介绍、颜色、图标、排序和进度统计。进度条优先显示待办完成比例，尚无待办时显示单元完成比例。每个单元最多属于一个项目，支持批量移入。删除项目会保留待办、单元和证书文件。
- **证书** 导入 PEM、DER 格式的 X.509 证书或证书链，以及 ASCII 或二进制的 OpenPGP 公钥。单文件上限 4 MiB，拒绝私钥。可按文件名、身份、域名和指纹查找，另存原件，或把同一附件关联到多个项目和单元。
- **证书到期** 详情列出身份、签发者、算法、指纹及有效期。倒计时默认提前 30、7、1 天提醒，重复点击会打开已有单元。证书关联了项目时，倒计时归入最早关联的项目。解除关联会保留原件，删除原件会保留已有倒计时。应用只展示证书元数据，未验证 X.509 信任链或联网查询吊销状态。OpenPGP 有效期取自主公钥自签名。
- **通知中心** 可按已读状态和提醒级别筛选，打开对应单元、标为已读或删除。支持在设置中开启系统通知。

### 提醒与可选邮件

应用会在启动时、运行期间每分钟以及修改单元后检查阈值，也可以点击「立即检查」。按北京时间，同一单元的同一级别每天至多生成一次提醒。关闭应用后不会运行后台服务，下次启动按当时的状态检查。到期倒计时即使没有提前提醒天数，超期后也会提醒。

默认仅使用本地通知中心。要启用邮件，请在启动进程的环境中设置以下变量，进入设置保存收件邮箱后可发送测试邮件。邮件包含单元名称、类型、触发时间和适用的截止时间或阈值，提供 HTML 和纯文本两种正文。清空邮箱并保存可关闭。应用不会加载旧版的 `.env`，也不会把 SMTP 凭据写入数据库或备份。

| 环境变量 | 用途 |
| --- | --- |
| `TASK_MANAGER_SMTP_HOST` | 邮件服务器 |
| `TASK_MANAGER_SMTP_FROM` | 发件地址 |
| `TASK_MANAGER_SMTP_PORT` | 默认 587，465 采用隐式 TLS，其他端口采用 STARTTLS |
| `TASK_MANAGER_SMTP_USERNAME`、`TASK_MANAGER_SMTP_PASSWORD` | 邮件服务器要求验证时提供 |

应用没有 HTTP 接口、MCP 服务或驻留进程。Markdown 中的外部图片不会自动下载。主动点击网页链接会在系统浏览器中打开。

### 快捷键

| 按键 | 操作 |
| --- | --- |
| Ctrl + N | 在待办列表和详情新建待办，在项目列表新建项目，在其他页面新建单元 |
| Ctrl + Shift + N | 从任意页面新建待办，在项目或时间单元详情中自动带入相应关联 |
| Ctrl + F | 聚焦搜索 |
| Ctrl + Enter / Esc | 提交或关闭对话框 |
| Alt + ← / Alt + Home | 返回或进入仪表盘 |
| Ctrl + R / Ctrl + , | 刷新或进入设置 |
| Ctrl + 滚轮、Ctrl + 加号或减号 | 缩放界面，范围 50% 至 200% |
| Ctrl + 0 | 恢复 100% |

macOS 也可使用 Command 代替 Ctrl。窄窗口会将侧栏缩为图标，空间更小时使用左上角菜单。

## 开发与验证

`src/ui` 包含 GPUI 窗口、组件和表单。`src/db` 管理 SQLite 结构、事务和备份。`src/model.rs`、`src/time.rs`、`src/reminders.rs`、`src/mail.rs` 和 `src/certificates.rs` 分别处理业务数据、时间、提醒、可选邮件和公钥文件。运行应用不需要 Go、Node.js、Python、WebView 或数据库服务。

~~~sh
cargo fmt --all -- --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
cargo build --release --locked
~~~

测试使用内存库或临时目录，包含 GPUI 界面操作、待办关联和计时、旧版数据库升级、JSON 备份、事务回滚、并发计数、跨日提醒和证书文件校验。打包脚本读取已编译的程序，按当前平台选择其中一条命令执行，归档写入 `dist/`。Windows 可使用 Git Bash。

~~~sh
bash scripts/package.sh linux-x64
bash scripts/package.sh windows-x64
bash scripts/package.sh macos-arm64
bash scripts/package.sh macos-x64
~~~

若从 Linux 交叉构建 `x86_64-pc-windows-gnu`，还需安装 MinGW-w64。仓库使用 Rust 自带的 LLD 链接此目标。发布构建需要将 `GPUI_SHADERS_DIR` 指向用相同版本 `gpui_renderer_d3d11` 和 Windows SDK 编译出的 `.cso` 文件目录。打包时使用 `bash scripts/package.sh windows-x64 target/x86_64-pc-windows-gnu/release`。建议在原生 Windows 上运行，Wine 可能缺少所需的系统接口。

Linux 压缩包包含可执行文件及可选的桌面入口和图标，目录布局对应 `~/.local/`。macOS 包使用本地临时签名，未经过 Apple 公证。

### 发布新版本

[Desktop](https://github.com/phil616/taskmgr-lite/actions/workflows/desktop.yml) 自动检查 `main`、合并请求和合并队列中的 Linux x64 和 Windows x64 构建。如需测试 Apple 芯片版，在 [macOS 工作流](https://github.com/phil616/taskmgr-lite/actions/workflows/macos.yml) 中手动选择 **Run workflow**，构建完成后可从该次运行下载应用包。

发布前同步更新 `Cargo.toml`、`Cargo.lock` 和 [CHANGELOG.md](CHANGELOG.md)，以 `## v主版本.次版本.修订号` 作为更新记录标题。

在测试通过的提交上创建并推送同名版本标签。[Release](https://github.com/phil616/taskmgr-lite/actions/workflows/release.yml) 会核对标签，原生构建 Windows x64 和 Linux x64 版本，生成构建来源证明，再核对 GitHub 草稿中的附件和 SHA-256，最后公开发布。若已有同名草稿，先检查标签和附件，工作流会拒绝覆盖。

Taskmgr Lite 从原 Taskmgr 的 `GPUI` 分支（提交 `649c85c`）独立维护。

项目采用 [MIT 许可证](LICENSE)。内置图标的许可见 [Lucide 与 Feather 许可声明](assets/LICENSE-LUCIDE)。
