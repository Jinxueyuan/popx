# popx

Windows 划词增强工具（类 SnipDo / PopClip）：在任意应用中选中文本，选区附近即刻弹出快捷操作条。

## 功能

- **划词出条**：拖选 / 双击 / 三击 / Shift+点击 / 长按 0.5s（粘贴场景）/ Ctrl+Shift+P 唤起
- **内置动作**：复制、剪切、粘贴、打开链接、打开文件夹、发送邮件、Google 搜索、大小写转换（insertion 原地替换）
- **原生 AI**：翻译 / 润色 / 解释 / 总结，每个动作可独立绑定 API 提供商与模型；结果浮窗支持复制 / 替换原文 / 重试
- **扩展系统**：manifest.json 定义动作（URL 模板 / 外部命令 / insertion），支持 zip / 目录安装与热刷新
- **上下文动态按钮**：粘贴仅剪贴板有文本时显示；URL / 邮箱 / 文件路径按选区类型显隐
- **键盘控制**：弹条可见时字母直按执行、←→ 高亮、回车执行、Esc 关闭
- **工程化**：托盘常驻、开机自启、应用排除、诊断面板、中英双语、亮暗主题、三种弹条布局

## 开发

```bash
npm install
npm run tauri dev      # 开发模式（Vite 热更新）
npm run tauri build    # 发布构建（NSIS 安装包）
cd src-tauri && cargo test   # 单元测试
```

Rust 环境：MSVC 工具链（rustup-msvc + VS Build Tools）。

## 发布/打包

```bash
npm run tauri build            # release 构建（产物：src-tauri/target/release/popx.exe）
npm run package:portable       # 便携包：dist-portable/ + popx-<版本>-portable.zip（含示例扩展）
```

NSIS/MSI 安装包需从 GitHub 下载 WiX/NSIS 工具链；若网络不可达，使用便携包（解压即用，免安装）。

## 数据目录

| 路径 | 内容 |
|---|---|
| %APPDATA%\\popx\\config.json | 配置（不含 API key） |
| %APPDATA%\\popx\\extensions\\ | 已安装扩展 |
| %LOCALAPPDATA%\\popx\\logs\\ | 每日滚动日志 |

API key 存 **Windows 凭据管理器**（popx/provider/<id>），不写入配置文件。

## AI 配置

设置 → AI：添加 Provider（OpenAI 兼容端点，如 OpenAI / DeepSeek / 智谱 / Kimi / Ollama），填写 base URL、
API key（可选，本地模型可空）、模型列表；四个动作分别选择 provider、模型与目标语言。

## 扩展开发

参考 examples/sample-extension/：

- manifest.json：popx_version=1、id、name、version、author、actions[]
- assets/：图标（相对路径）
- scripts/：命令脚本

动作类型：url（模板含 {selection}）、command（外部程序，支持 stdin/超时/输出模式）、insertion（命令输出直接替换原选区）。
安装：设置 → 扩展 → 安装 zip / 从文件夹 / 拖入 zip。

## 已知边界

- **管理员权限窗口**：受 Windows UIPI 限制，非管理员的 popx 无法对管理员窗口采集/模拟输入，按设计跳过（诊断面板显示 Elevated）；需在管理员窗口使用请以管理员身份运行 popx。
- **剪贴板回退副作用**：UIA 不可用时回退模拟 Ctrl+C，Win+V 历史会短暂出现选中文本（随后恢复原剪贴板）；可在设置中关闭回退（never）。
- **终端**：控制台窗口默认禁用 Ctrl+C 回退（防误杀进程）。
- **杀软提示**：全局钩子 + 模拟输入对未签名新程序可能触发 SmartScreen 提示。

## 技术栈

Rust + Tauri 2 · Windows 低级钩子（WH_MOUSE_LL/WH_KEYBOARD_LL）· UI Automation 文本采集 + 剪贴板回退 ·
Vite 多入口前端（popup / ai-panel / settings）· reqwest（OpenAI 兼容 AI）