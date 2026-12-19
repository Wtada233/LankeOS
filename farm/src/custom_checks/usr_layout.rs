//! usr-layoutchk — 包内 `/usr` 顶层布局检查。
//!
//! LankeOS 遵循 usr-merge/FHS：`/usr` 下只允许标准目录（或指向标准目标的符号链接），
//! 不允许把实体文件直接塞在 `/usr/` 根，也不允许 `/usr/build-scripts`、`/usr/cmake`、
//! `/usr/plugin` 这类上游临时目录泄漏到发布包。
//!
//! 判定对象是 `content/usr/` 的直接子项：
//! - 非目录、非符号链接的实体文件 → 报；
//! - 名字不在标准集合内的目录或符号链接 → 报。
//! 更深层（如 `/usr/bin/foo`、`/usr/lib/foo.so`）不在此检則范围。

use super::{walk_all, ChkOpts, Finding, Report, Severity};
use crate::error::FarmError;
use crate::tr;
use std::path::Path;

/// 本检則 analysis 结构版本。
const SCHEMA: u32 = 1;

/// `/usr` 顶层标准条目（usr-merge/FHS；LankeOS 明确排除 /usr/local）。
const STANDARD_USR_ENTRIES: &[&str] = &[
    "bin", "lib", "lib64", "libexec", "include", "share", "src", "sbin",
];

fn kind_of(ft: &std::fs::FileType) -> &'static str {
    if ft.is_symlink() {
        "symlink"
    } else if ft.is_dir() {
        "dir"
    } else {
        "file"
    }
}

fn analyze(extract: &Path) -> Result<serde_json::Value, FarmError> {
    let usr = extract.join("content/usr");
    let mut entries: Vec<serde_json::Value> = Vec::new();
    if let Ok(rd) = std::fs::read_dir(&usr) {
        for e in rd.flatten() {
            let Ok(ft) = e.file_type() else { continue };
            let name = e.file_name().to_string_lossy().into_owned();
            entries.push(serde_json::json!({ "name": name, "kind": kind_of(&ft) }));
        }
    }
    entries.sort_by(|a, b| {
        a["name"]
            .as_str()
            .unwrap_or("")
            .cmp(b["name"].as_str().unwrap_or(""))
    });
    Ok(serde_json::json!({ "entries": entries }))
}

fn findings(a: &serde_json::Value) -> Vec<Finding> {
    let mut out = Vec::new();
    let Some(entries) = a["entries"].as_array() else {
        return out;
    };
    for e in entries {
        let (Some(name), Some(kind)) = (e["name"].as_str(), e["kind"].as_str()) else {
            continue;
        };
        if kind == "file" {
            out.push(Finding {
                file: format!("usr/{name}"),
                what: tr!("chk.usr-layout.file").to_string(),
                severity: Severity::Critical,
            });
        } else if !STANDARD_USR_ENTRIES.contains(&name) {
            out.push(Finding {
                file: format!("usr/{name}"),
                what: tr!("chk.usr-layout.entry").to_string(),
                severity: Severity::Critical,
            });
        }
    }
    out
}

pub fn run(opts: &ChkOpts) -> Result<Report, FarmError> {
    let walk = walk_all(opts, SCHEMA, |ext, _pkg| analyze(ext))?;
    Ok(super::collect_findings(opts, walk, |_pkg, a| findings(a)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(name: &str) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("farm-usrlayout-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn flags_root_files_and_nonstandard_entries() {
        let t = tmp("bad");
        let usr = t.join("content/usr");
        std::fs::create_dir_all(usr.join("bin")).unwrap();
        std::fs::create_dir_all(usr.join("build-scripts")).unwrap();
        std::fs::write(usr.join("pxrConfig.cmake"), b"x").unwrap();
        std::os::unix::fs::symlink("lib", usr.join("lib64")).unwrap();
        std::os::unix::fs::symlink("usr/bin", usr.join("odd-link")).unwrap();
        let a = analyze(&t).unwrap();
        let got: Vec<(String, Severity)> = findings(&a)
            .into_iter()
            .map(|f| (f.file, f.severity))
            .collect();
        assert!(got.contains(&("usr/build-scripts".into(), Severity::Critical)));
        assert!(got.contains(&("usr/pxrConfig.cmake".into(), Severity::Critical)));
        assert!(got.contains(&("usr/odd-link".into(), Severity::Critical)));
        assert!(!got.iter().any(|(p, _)| p == "usr/bin"));
        assert!(!got.iter().any(|(p, _)| p == "usr/lib64"));
        let _ = std::fs::remove_dir_all(&t);
    }

    #[test]
    fn accepts_standard_usr_layout() {
        let t = tmp("ok");
        let usr = t.join("content/usr");
        for d in ["bin", "lib", "include", "share", "src", "libexec"] {
            std::fs::create_dir_all(usr.join(d)).unwrap();
        }
        std::os::unix::fs::symlink("bin", usr.join("sbin")).unwrap();
        std::os::unix::fs::symlink("lib", usr.join("lib64")).unwrap();
        let a = analyze(&t).unwrap();
        assert!(findings(&a).is_empty());
        let _ = std::fs::remove_dir_all(&t);
    }
}
