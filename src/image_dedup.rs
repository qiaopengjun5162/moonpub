//! 正文图片按内容去重：同一张图在一次推送里只上传一次。
//!
//! 参考 tyrchen/wechat-pub-rs 的 BLAKE3 content-hash dedup。这里刻意只做
//! **单次推送内**的去重：微信 `/media/uploadimg` 返回的 CDN URL 长期有效，
//! 但跨推送持久化一份 URL↔hash 表会引入「URL 失效 / 素材被删」的陈旧缓存问题，
//! 收益（一条推送里重复图本来就少）不抵风险。
//!
//! 去重键是**原始字节**的 BLAKE3，不是路径：同一张图写成 `a.png` 与
//! `./assets/a.png`、或两份内容相同的不同文件名，都只传一次。旧代码按
//! `src` 字符串去重，路径写法不同就会重复上传。

use std::collections::HashMap;
use std::path::Path;

/// 一次推送内的上传去重表。key = 原始字节的 BLAKE3 hex，value = CDN URL。
#[derive(Default)]
pub struct UploadDedup {
    by_hash: HashMap<String, String>,
}

impl UploadDedup {
    pub fn new() -> Self {
        Self::default()
    }

    /// 命中已上传的相同内容就返回缓存 URL；否则调用 `upload` 一次并记住结果。
    ///
    /// `upload` 只在未命中时执行。哈希失败（文件读不了）照旧交给调用方处理，
    /// 不在这里吞错。
    pub fn upload_bytes(
        &mut self,
        data: &[u8],
        upload: impl FnOnce() -> Result<String, crate::error::AppError>,
    ) -> Result<(String, bool), crate::error::AppError> {
        let hash = blake3::hash(data).to_hex().to_string();
        if let Some(url) = self.by_hash.get(&hash) {
            return Ok((url.clone(), true));
        }
        let url = upload()?;
        self.by_hash.insert(hash, url.clone());
        Ok((url, false))
    }

    /// 从磁盘读文件并按内容去重。读文件失败直接返回 Io 错误。
    pub fn upload_file(
        &mut self,
        path: &Path,
        upload: impl FnOnce() -> Result<String, crate::error::AppError>,
    ) -> Result<(String, bool), crate::error::AppError> {
        let data = std::fs::read(path).map_err(|source| crate::error::AppError::Io {
            path: path.to_path_buf(),
            source,
        })?;
        self.upload_bytes(&data, upload)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn identical_bytes_upload_once() {
        let mut dedup = UploadDedup::new();
        let mut calls = 0;
        for _ in 0..3 {
            let (url, hit) = dedup
                .upload_bytes(b"same bytes", || {
                    calls += 1;
                    Ok(format!("url-{calls}"))
                })
                .unwrap();
            assert_eq!(url, "url-1");
            assert!(!hit || calls == 1);
        }
        assert_eq!(calls, 1, "three identical payloads must upload once");
    }

    #[test]
    fn different_bytes_upload_separately() {
        let mut dedup = UploadDedup::new();
        let mut calls = 0;
        for payload in [b"a".as_slice(), b"b".as_slice(), b"a".as_slice()] {
            let (_, _) = dedup
                .upload_bytes(payload, || {
                    calls += 1;
                    Ok(format!("url-{calls}"))
                })
                .unwrap();
        }
        assert_eq!(calls, 2);
    }

    #[test]
    fn upload_failure_is_not_cached() {
        let mut dedup = UploadDedup::new();
        let mut calls = 0;
        let first = dedup.upload_bytes(b"x", || {
            calls += 1;
            Err(crate::error::AppError::PushFailed {
                message: "temporary".to_owned(),
                ip_hint: None,
            })
        });
        assert!(first.is_err());
        let second = dedup.upload_bytes(b"x", || {
            calls += 1;
            Ok("ok".to_owned())
        });
        assert_eq!(second.unwrap().0, "ok");
        assert_eq!(calls, 2, "failed uploads must not poison the cache");
    }
}
