//! 扩展安装/卸载：zip 包与目录两种来源，含 zip-slip 防护。

use super::{manifest, Manifest};
use std::path::{Path, PathBuf};

/// 安装：path 为 zip 文件或扩展目录。
pub fn install(
    path: &Path,
    cfg: &crate::config::Config,
) -> Result<Manifest, String> {
    install_into(&crate::util::extensions_dir(), path, cfg)
}

/// 安装到指定扩展根（测试与正式路径复用）。
pub(crate) fn install_into(
    base: &Path,
    path: &Path,
    _cfg: &crate::config::Config,
) -> Result<Manifest, String> {
    if !path.exists() {
        return Err(format!("path not found: {}", path.display()));
    }
    if path.is_dir() {
        install_from_dir(base, path)
    } else {
        install_from_zip(base, path)
    }
}

/// 卸载：删除 extensions/<id> 目录。配置清理由调用方负责。
pub fn uninstall(ext_id: &str) -> Result<(), String> {
    if !safe_ext_id(ext_id) {
        return Err(format!("invalid extension id: {ext_id}"));
    }
    uninstall_from(&crate::util::extensions_dir(), ext_id)
}

pub(crate) fn uninstall_from(base: &Path, ext_id: &str) -> Result<(), String> {
    if !safe_ext_id(ext_id) {
        return Err(format!("invalid extension id: {ext_id}"));
    }
    let dir = base.join(ext_id);
    if !dir.exists() {
        return Err(format!("extension not installed: {ext_id}"));
    }
    std::fs::remove_dir_all(&dir).map_err(|e| format!("remove extension failed: {e}"))
}

/// 清理配置中对某扩展的引用：动作 disabled/order 中以 `{id}::` 开头的项、
/// disabled_extensions 中的 id。
pub fn clean_config_references(ext_id: &str, cfg: &mut crate::config::Config) {
    let prefix = format!("{ext_id}::");
    cfg.actions.disabled.retain(|d| !d.starts_with(&prefix));
    cfg.actions.order.retain(|o| !o.starts_with(&prefix));
    cfg.actions.disabled_extensions.retain(|d| d != ext_id);
}

fn install_from_dir(base: &Path, src: &Path) -> Result<Manifest, String> {
    let manifest = manifest::load_and_validate(src)?;
    let target = base.join(&manifest.id);
    if target.exists() {
        return Err(format!(
            "already installed: {}, uninstall first",
            manifest.id
        ));
    }
    std::fs::create_dir_all(base).map_err(|e| format!("create extensions dir failed: {e}"))?;

    if let Err(e) = copy_dir(src, &target) {
        let _ = std::fs::remove_dir_all(&target);
        return Err(e);
    }
    Ok(manifest)
}

fn install_from_zip(base: &Path, zip_path: &Path) -> Result<Manifest, String> {
    std::fs::create_dir_all(base).map_err(|e| format!("create extensions dir failed: {e}"))?;
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let staging = base.join(format!(".staging-{nanos}"));
    std::fs::create_dir_all(&staging).map_err(|e| format!("create staging failed: {e}"))?;

    let result = extract_and_install(base, zip_path, &staging);
    let _ = std::fs::remove_dir_all(&staging);
    result
}

fn extract_and_install(
    base: &Path,
    zip_path: &Path,
    staging: &Path,
) -> Result<Manifest, String> {
    let file =
        std::fs::File::open(zip_path).map_err(|e| format!("open zip failed: {e}"))?;
    let mut archive = zip::ZipArchive::new(file).map_err(|e| format!("invalid zip: {e}"))?;

    let canonical_staging =
        std::fs::canonicalize(staging).map_err(|e| format!("staging unavailable: {e}"))?;

    for i in 0..archive.len() {
        let mut entry = archive
            .by_index(i)
            .map_err(|e| format!("read zip entry failed: {e}"))?;
        let name = entry.name().to_string();
        let rel = safe_zip_entry(&name)?;
        let out = staging.join(&rel);

        // 双保险：规范化后必须仍在 staging 内（防止符号链接/奇异路径）
        if let Some(parent) = out.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|e| format!("create dir failed: {e}"))?;
            let canonical_parent = std::fs::canonicalize(parent)
                .map_err(|e| format!("resolve entry path failed: {e}"))?;
            if !canonical_parent.starts_with(&canonical_staging) {
                return Err(format!("zip-slip detected: {name}"));
            }
        }

        if entry.is_dir() {
            std::fs::create_dir_all(&out).map_err(|e| format!("create dir failed: {e}"))?;
        } else {
            let mut outfile =
                std::fs::File::create(&out).map_err(|e| format!("write entry failed: {e}"))?;
            std::io::copy(&mut entry, &mut outfile)
                .map_err(|e| format!("extract entry failed: {e}"))?;
        }
    }

    let ext_root = locate_manifest_root(staging)?;
    let manifest = manifest::load_and_validate(&ext_root)?;
    let target = base.join(&manifest.id);
    if target.exists() {
        return Err(format!(
            "already installed: {}, uninstall first",
            manifest.id
        ));
    }
    std::fs::rename(&ext_root, &target).map_err(|e| format!("move extension failed: {e}"))?;
    Ok(manifest)
}

/// 校验 zip entry 名并转成相对路径；绝对路径与 `..` 一律按 zip-slip 拒绝。
fn safe_zip_entry(name: &str) -> Result<PathBuf, String> {
    let normalized = name.replace('\\', "/");
    if normalized.is_empty() {
        return Err("zip-slip detected: empty entry name".into());
    }
    if normalized.starts_with('/') {
        return Err(format!("zip-slip detected: absolute path {name}"));
    }
    let bytes = normalized.as_bytes();
    if bytes.len() >= 2 && bytes[1] == b':' && bytes[0].is_ascii_alphabetic() {
        return Err(format!("zip-slip detected: absolute path {name}"));
    }
    let mut rel = PathBuf::new();
    for seg in normalized.split('/') {
        if seg.is_empty() || seg == "." {
            continue;
        }
        if seg == ".." {
            return Err(format!("zip-slip detected: {name}"));
        }
        rel.push(seg);
    }
    if rel.as_os_str().is_empty() {
        return Err(format!("zip-slip detected: invalid entry {name}"));
    }
    Ok(rel)
}

/// 在 staging 中定位扩展根：manifest.json 在根或唯一一级子目录。
fn locate_manifest_root(staging: &Path) -> Result<PathBuf, String> {
    if staging.join("manifest.json").is_file() {
        return Ok(staging.to_path_buf());
    }
    let mut candidates: Vec<PathBuf> = Vec::new();
    if let Ok(read) = std::fs::read_dir(staging) {
        for entry in read.filter_map(|e| e.ok()) {
            let p = entry.path();
            if p.is_dir() && p.join("manifest.json").is_file() {
                candidates.push(p);
            }
        }
    }
    match candidates.len() {
        1 => Ok(candidates.remove(0)),
        0 => Err("manifest.json missing in zip".into()),
        _ => Err("multiple extensions found in zip".into()),
    }
}

/// 递归复制目录（不跟随符号链接，遇到目录继续展开）。
fn copy_dir(src: &Path, dst: &Path) -> Result<(), String> {
    std::fs::create_dir_all(dst).map_err(|e| format!("create dir failed: {e}"))?;
    let read = std::fs::read_dir(src).map_err(|e| format!("read dir failed: {e}"))?;
    for entry in read.filter_map(|e| e.ok()) {
        let from = entry.path();
        let to = dst.join(entry.file_name());
        let meta = entry
            .metadata()
            .map_err(|e| format!("read metadata failed: {e}"))?;
        if meta.is_dir() {
            copy_dir(&from, &to)?;
        } else if meta.is_file() {
            std::fs::copy(&from, &to).map_err(|e| format!("copy file failed: {e}"))?;
        }
    }
    Ok(())
}

/// 扩展 id 只允许 manifest 规则内的字符，且不得成为路径片段（无分隔符、无 `..`）。
fn safe_ext_id(id: &str) -> bool {
    let len = id.chars().count();
    if !(3..=64).contains(&len) {
        return false;
    }
    let mut chars = id.chars();
    match chars.next() {
        Some(c) if c.is_ascii_lowercase() || c.is_ascii_digit() => {}
        _ => return false,
    }
    id.chars()
        .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '.' || c == '-')
}

#[cfg(test)]
mod tests {
    use super::*;

    const MANIFEST: &str = r#"{
        "popx_version": 1,
        "id": "com.popx.sample",
        "name": "Sample",
        "version": "1.0.0",
        "author": "popx",
        "description": "demo",
        "actions": [
            { "id": "ddg", "title": "Search", "icon": "assets/icon.svg", "type": "url",
              "template": "https://duckduckgo.com/?q={selection}" }
        ]
    }"#;

    fn temp_dir(tag: &str) -> PathBuf {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!(
            "popx-install-{tag}-{}-{nanos}",
            std::process::id()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// 造一个合法扩展目录（manifest + assets/icon.svg）。
    fn sample_ext(tag: &str) -> PathBuf {
        let dir = temp_dir(tag);
        std::fs::write(dir.join("manifest.json"), MANIFEST).unwrap();
        std::fs::create_dir_all(dir.join("assets")).unwrap();
        std::fs::write(dir.join("assets/icon.svg"), "<svg/>").unwrap();
        dir
    }

    fn write_zip(path: &Path, entries: &[(&str, &str)]) {
        use std::io::Write;
        let file = std::fs::File::create(path).unwrap();
        let mut zw = zip::ZipWriter::new(file);
        let opts = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Deflated);
        for (name, content) in entries {
            zw.start_file(*name, opts).unwrap();
            zw.write_all(content.as_bytes()).unwrap();
        }
        zw.finish().unwrap();
    }

    #[test]
    fn install_from_directory() {
        let base = temp_dir("dir-base");
        let src = sample_ext("dir-src");
        let cfg = crate::config::Config::default();

        let m = install_into(&base, &src, &cfg).expect("install from dir");
        assert_eq!(m.id, "com.popx.sample");

        let target = base.join("com.popx.sample");
        assert!(target.join("manifest.json").is_file());
        assert!(target.join("assets/icon.svg").is_file());
        let loaded = manifest::load_and_validate(&target).unwrap();
        assert_eq!(loaded.id, "com.popx.sample");

        let _ = std::fs::remove_dir_all(&base);
        let _ = std::fs::remove_dir_all(&src);
    }

    #[test]
    fn install_zip_ok() {
        let base = temp_dir("zip-base");
        let zip_dir = temp_dir("zip-file");
        let zip_path = zip_dir.join("ext.zip");
        write_zip(
            &zip_path,
            &[
                ("manifest.json", MANIFEST),
                ("assets/icon.svg", "<svg/>"),
            ],
        );
        let cfg = crate::config::Config::default();

        let m = install_into(&base, &zip_path, &cfg).expect("install zip");
        assert_eq!(m.id, "com.popx.sample");
        assert!(base.join("com.popx.sample/manifest.json").is_file());
        assert!(base.join("com.popx.sample/assets/icon.svg").is_file());

        // staging 不残留
        let leftovers: Vec<_> = std::fs::read_dir(&base)
            .unwrap()
            .filter_map(|e| e.ok())
            .filter(|e| e.file_name().to_string_lossy().starts_with(".staging"))
            .collect();
        assert!(leftovers.is_empty(), "staging dirs left behind");

        let _ = std::fs::remove_dir_all(&base);
        let _ = std::fs::remove_dir_all(&zip_dir);
    }

    #[test]
    fn zip_slip_rejected() {
        let base = temp_dir("slip-base");
        let zip_dir = temp_dir("slip-file");
        let zip_path = zip_dir.join("evil.zip");
        write_zip(
            &zip_path,
            &[("manifest.json", MANIFEST), ("../evil.txt", "pwned")],
        );
        let cfg = crate::config::Config::default();

        let err = install_into(&base, &zip_path, &cfg).unwrap_err();
        assert!(err.contains("zip-slip"), "unexpected error: {err}");
        assert!(!base.join("com.popx.sample").exists());

        let _ = std::fs::remove_dir_all(&base);
        let _ = std::fs::remove_dir_all(&zip_dir);
    }

    #[test]
    fn zip_slip_absolute_path_rejected() {
        let base = temp_dir("abs-base");
        let zip_dir = temp_dir("abs-file");
        let zip_path = zip_dir.join("evil.zip");
        write_zip(
            &zip_path,
            &[("manifest.json", MANIFEST), ("C:/evil.txt", "pwned")],
        );
        let cfg = crate::config::Config::default();

        let err = install_into(&base, &zip_path, &cfg).unwrap_err();
        assert!(err.contains("zip-slip"), "unexpected error: {err}");

        let _ = std::fs::remove_dir_all(&base);
        let _ = std::fs::remove_dir_all(&zip_dir);
    }

    #[test]
    fn duplicate_id_rejected() {
        let base = temp_dir("dup-base");
        let src = sample_ext("dup-src");
        let cfg = crate::config::Config::default();

        install_into(&base, &src, &cfg).expect("first install");
        let err = install_into(&base, &src, &cfg).unwrap_err();
        assert!(err.contains("already installed"), "unexpected error: {err}");

        let _ = std::fs::remove_dir_all(&base);
        let _ = std::fs::remove_dir_all(&src);
    }

    #[test]
    fn uninstall_rejects_path_traversal() {
        let base = temp_dir("uninstall");
        let err = uninstall_from(&base, "../evil").unwrap_err();
        assert!(err.contains("invalid"), "unexpected error: {err}");
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn clean_config_references_works() {
        let mut cfg = crate::config::Config::default();
        cfg.actions.disabled = vec![
            "com.popx.sample::a".into(),
            "com.popx.sample::b".into(),
            "com.other.ext::c".into(),
        ];
        cfg.actions.order = vec![
            "com.popx.sample::a".into(),
            "com.other.ext::c".into(),
        ];
        cfg.actions.disabled_extensions = vec!["com.popx.sample".into()];

        clean_config_references("com.popx.sample", &mut cfg);

        assert_eq!(cfg.actions.disabled, vec!["com.other.ext::c".to_string()]);
        assert_eq!(cfg.actions.order, vec!["com.other.ext::c".to_string()]);
        assert!(cfg.actions.disabled_extensions.is_empty());
    }
}
