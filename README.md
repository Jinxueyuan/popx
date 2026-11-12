# popx

Windows 划词增强工具（类 SnipDo / PopClip）：在任意应用中选中文本，即在选区附近弹出快捷操作条（复制/粘贴/搜索/翻译/润色等），支持扩展与原生 AI。

## 开发

    npm install
    npm run tauri dev

## 技术栈

- Rust + Tauri 2
- 三窗口架构：popup（弹条）/ ai-panel（AI 结果浮窗）/ settings（设置）
