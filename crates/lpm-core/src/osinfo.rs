//! §3.2 系统画像字段：`/etc/os-release` 解析
//!
//! os-release 是纯变量赋值文件，这里只做安全的键值解析（不 source、不执行）。

use std::collections::BTreeMap;

/// os-release 解析结果
#[derive(Debug, Clone, Default)]
pub struct OsRelease {
    /// `$ID` 原值（§3.2 DISTRO_ID）
    pub id: String,
    /// `$ID_LIKE`（空格分隔）
    pub id_like: Vec<String>,
    /// `$VERSION_ID`
    pub version_id: String,
    /// `$VERSION_CODENAME`
    pub version_codename: String,
    /// `$PRETTY_NAME`（拒绝文案用）
    pub pretty_name: String,
    /// `$NAME`
    pub name: String,
}

/// 解析 os-release 文本
pub fn parse_os_release(text: &str) -> OsRelease {
    let mut map: BTreeMap<String, String> = BTreeMap::new();
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let Some((k, v)) = line.split_once('=') else {
            continue;
        };
        let key = k.trim().to_string();
        let val = v.trim();
        // os-release 的值可以是带引号字符串
        let val = if val.len() >= 2
            && ((val.starts_with('"') && val.ends_with('"'))
                || (val.starts_with('\'') && val.ends_with('\'')))
        {
            val[1..val.len() - 1].to_string()
        } else {
            val.to_string()
        };
        map.insert(key, val);
    }
    OsRelease {
        id: map.get("ID").cloned().unwrap_or_default(),
        id_like: map
            .get("ID_LIKE")
            .map(|v| v.split_whitespace().map(|s| s.to_string()).collect())
            .unwrap_or_default(),
        version_id: map.get("VERSION_ID").cloned().unwrap_or_default(),
        version_codename: map.get("VERSION_CODENAME").cloned().unwrap_or_default(),
        pretty_name: map.get("PRETTY_NAME").cloned().unwrap_or_default(),
        name: map.get("NAME").cloned().unwrap_or_default(),
    }
}

/// 读取本机 os-release（`/etc/os-release` 优先，回落 `/usr/lib/os-release`）
pub fn load() -> OsRelease {
    for path in ["/etc/os-release", "/usr/lib/os-release"] {
        if let Ok(text) = std::fs::read_to_string(path) {
            return parse_os_release(&text);
        }
    }
    OsRelease::default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_quoted_and_plain_values() {
        let text = r#"
# comment
ID="arch"
NAME="Arch Linux"
PRETTY_NAME="Arch Linux"
ID_LIKE="manjaro"
VERSION_ID=""
"#;
        let os = parse_os_release(text);
        assert_eq!(os.id, "arch");
        assert_eq!(os.pretty_name, "Arch Linux");
        assert_eq!(os.id_like, vec!["manjaro".to_string()]);
        assert_eq!(os.version_id, "");
    }

    #[test]
    fn parses_unquoted_values() {
        let os = parse_os_release("ID=opensuse-tumbleweed\nVERSION_ID=20261105\n");
        assert_eq!(os.id, "opensuse-tumbleweed");
        assert_eq!(os.version_id, "20261105");
    }
}
