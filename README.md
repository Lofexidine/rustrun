# RustRun

使用纯 **Rust + Win32 / Direct2D / DirectWrite** 重写的轻量级、低内存 Windows 快速启动器（对标 PowerToys Run）。

## 核心特性

- **极速唤起与低内存常驻**：零 WebView2 / Electron / 重量级运行时，Release 单文件约 **1.5 MB**；后台隐藏常驻 WorkingSet 可压至 **< 1 MB**（Private Memory 约 **6–7 MB**）。
- **Alt+Space 全局呼出**：居中弹出在当前鼠标所在显示器，支持 Win11 圆角与 Mica/亚克力背景、自动跟随系统深浅色主题、完整原生中文输入法（IME）兼容。
- **纯 Rust Everything IPC 集成**：无需外置 `Everything64.dll`，通过 Win32 `WM_COPYDATA` 直接对接 Everything 1.4 / 1.5a；支持**全局异步防抖混排**与 **`f ` / `ev ` 前缀独占搜索**双模式。
- **全功能拼音与首字母搜索**：本地索引（应用、绿色软件、打开窗口、系统命令、Windows 设置、快捷网址）均支持**全拼、首字母、多音字、中英混合与驼峰匹配**，并结合 Frecency 频次衰减置顶常用项。
- **绿色免安装软件发现**：融合开始菜单、桌面、UWP、App Paths、Scoop/Winget、用户自定义绿色目录与 Everything 辅助发现，自动读取 PE 中文元数据（`ProductName` / `FileDescription`）并过滤卸载器/更新器/崩溃上报等噪音程序。
- **高覆盖内置插件**：
  - 应用与绿色软件启动（含管理员提权、打开目录、复制路径）
  - Everything 文件搜索（`f ` / `ev ` 或全局混排）
  - 科学计算器（`=` 前缀或自动识别算式）
  - 中英文单位换算（长度、重量、温度、存储、速度、时间、面积、体积）
  - 系统电源与维护命令（锁屏、睡眠、休眠、关机、重启、注销、清空回收站、重启资源管理器，危险操作需二次回车确认）
  - 窗口切换 Window Walker（`w ` 前缀或全局拼音匹配，`Ctrl+W` 关闭）
  - Shell 命令（`>` 前缀，支持 `Ctrl+Shift+Enter` 管理员运行）
  - Windows `ms-settings:` 系统设置跳转（58 个高频入口，支持拼音）
  - 网页搜索引擎（`g ` / `b ` / `bd ` / `gh ` / `bl `）、自定义快捷网址与直达 URL
- **原生图形设置窗口 + 便携优先配置**：按需创建、关闭即销毁的原生 Win32 `ComCtl32 v6` 4 标签设置窗口；在 `rustrun.exe` 同目录放置 `portable` 文件或 `config.toml` 即可启用纯绿色便携模式。

## 常用快捷键

| 快捷键 | 功能 |
| :--- | :--- |
| `Alt + Space` | 呼出 / 隐藏启动器（可在设置中自定义） |
| `Up` / `Down` 或 `Tab` | 切换候选结果 |
| `Enter` | 执行选中项主动作 |
| `Ctrl + Shift + Enter` | 以管理员身份运行（应用 / Shell） |
| `Ctrl + O` | 在资源管理器中打开所在目录 |
| `Ctrl + C` | 复制路径或计算/换算结果 |
| `Ctrl + W` | 关闭选中的打开窗口（Window Walker） |
| `Esc` / 失焦 | 隐藏窗口并释放瞬态渲染资源 |

## 构建与测试

需要 Windows 平台及 Rust 工具链（MSVC 或 GNU）：

```powershell
# 运行全部单元测试与原生 UI 测试
cargo test -- --include-ignored --test-threads=1

# 构建 Release 单文件可执行程序
cargo build --release

# 单独测量同步搜索耗时（微秒）
cargo test --release --locked search_baseline -- --ignored --nocapture
```

基准使用 1000 个合成应用，每组预热后采样 101 次。第一轮关闭窗口搜索，输出固定输入的结果摘要供同一工具链下做回归对比。第二轮关闭应用搜索，保留实时窗口枚举。两轮都启用其他默认本地插件，均不包含 UI 绘制、图标或 Everything 回包时间。

产物位于 `target\release\rustrun.exe`。

构建时会通过 `git describe --tags --match v[0-9]*` 读取当前 tag 作为版本号，写入 exe 的 `VERSIONINFO` 资源，并显示在托盘提示、托盘菜单与设置窗口标题中；也可用环境变量 `RUST_RUN_VERSION_OVERRIDE` 手动指定版本。无匹配 tag 时使用 package 版本与提交哈希；不包含工作区 dirty 标记，避免增量编译时版本失效。

## License

本项目基于 [MIT License](LICENSE) 开源。
