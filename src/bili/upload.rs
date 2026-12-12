//! upos 分片上传（视频文件 → B 站对象存储）。
//!
//! 链路来自 biliup（`crates/biliup/src/uploader/line.rs` + `line/upos.rs`），
//! 每一步的端点与参数名都对着它的实现核过，不是凭记忆写的：
//!
//! 1. `GET member.bilibili.com/preupload?...` 申请上传桶（`endpoint` / `upos_uri`
//!    / `auth` / `biz_id` / `chunk_size`），**要 Cookie**；
//! 2. `POST {object}?uploads&output=json` 申请 `upload_id`，**只要 `X-Upos-Auth`**；
//! 3. 逐片 `PUT {object}?uploadId=..&chunks=..&total=..&chunk=..&size=..
//!    &partNumber=..&start=..&end=..`，同样只要 `X-Upos-Auth`；
//! 4. `POST {object}?name=..&uploadId=..&biz_id=..&output=json&profile=ugcupos/bup`
//!    带 `{"parts":[{"partNumber":n,"eTag":"etag"}]}` 收尾，要求 `OK == 1`。
//!
//! # 两条纪律
//!
//! - **Cookie 不发给 upos。** 那是 CDN，不是创作中心；`SESSDATA` 交给它等于把
//!   账号凭据扩散到一个不该拿到它的域。写通道在 [`BiliClient`] 上就是分开的。
//! - **串行上传，不并发。** 并发只是快一点，代价是把风控触发概率乘以并发数，
//!   而这条链路一旦被拦，丢的是整个账号的投稿能力。

use std::fs::File;
use std::io::Read;
use std::path::Path;
use std::time::Duration;

use serde_json::Value;

use crate::error::AppError;
use crate::http_client::Timeouts;

use super::client::BiliClient;
use super::wbi::encode_component;

/// 上传线路：B 站自建 DSA（biliup 的默认线路）。
///
/// 写成常量而不是可选线路列表：多线路要靠 `probe_url` 测速选优，那套逻辑
/// 目前没有对应需求，而「多一个可选项」在这里等于多一条没验证过的路径。
const LINE_QUERY: &str = "zone=cs&upcdn=bldsa&probe_version=20221109";

const PREUPLOAD_URL: &str = "https://member.bilibili.com/preupload";

/// 分片读写的超时。
///
/// 比常规 30 秒宽：10 MiB 的分片在慢上行上单次写就可能超过半分钟。超时按
/// 「每次读写」计，不是整个请求，所以 240 秒不会让一个卡死的连接挂太久。
pub(crate) const UPLOAD_TIMEOUTS: Timeouts = Timeouts {
    connect: Duration::from_secs(30),
    read: Duration::from_secs(240),
    write: Duration::from_secs(240),
};

/// preupload 返回的上传桶。
#[derive(Debug, Clone)]
pub(crate) struct Bucket {
    chunk_size: usize,
    auth: String,
    endpoint: String,
    biz_id: u64,
    upos_uri: String,
}

impl Bucket {
    pub(crate) fn from_json(value: &Value) -> Result<Self, AppError> {
        let text = |name: &str| -> Result<String, AppError> {
            value
                .get(name)
                .and_then(Value::as_str)
                .map(str::to_owned)
                .ok_or_else(|| AppError::BiliApi {
                    code: 0,
                    message: format!(
                        "preupload response has no `{name}` — the endpoint shape changed"
                    ),
                    voucher: false,
                })
        };
        let number = |name: &str| -> Result<u64, AppError> {
            value
                .get(name)
                .and_then(Value::as_u64)
                .ok_or_else(|| AppError::BiliApi {
                    code: 0,
                    message: format!(
                        "preupload response has no numeric `{name}` — the endpoint shape changed"
                    ),
                    voucher: false,
                })
        };

        let chunk_size = number("chunk_size")? as usize;
        if chunk_size == 0 {
            return Err(AppError::BiliApi {
                code: 0,
                message: "preupload returned chunk_size=0; cannot split the file".to_owned(),
                voucher: false,
            });
        }

        Ok(Self {
            chunk_size,
            auth: text("auth")?,
            endpoint: text("endpoint")?,
            biz_id: number("biz_id")?,
            upos_uri: text("upos_uri")?,
        })
    }

    pub(crate) fn chunk_size(&self) -> usize {
        self.chunk_size
    }

    /// 对象地址：`https:{endpoint}/{upos_uri 去掉 upos://}`。
    ///
    /// `endpoint` 通常是协议相对的（`//upos-sz-...`），偶尔带协议，两种都要能拼。
    pub(crate) fn object_url(&self) -> String {
        let base = if self.endpoint.starts_with("http") {
            self.endpoint.clone()
        } else if self.endpoint.starts_with("//") {
            format!("https:{}", self.endpoint)
        } else {
            format!("https://{}", self.endpoint)
        };
        format!(
            "{}/{}",
            base.trim_end_matches('/'),
            self.upos_uri.trim_start_matches("upos://")
        )
    }

    /// 稿件提交时用的 `filename`：upos_uri 的文件名主干（不带扩展名）。
    ///
    /// 这是**对象 key**，不是给人看的标题——改它等于指向另一个对象。
    pub(crate) fn key(&self) -> Result<String, AppError> {
        Path::new(&self.upos_uri)
            .file_stem()
            .and_then(|stem| stem.to_str())
            .filter(|stem| !stem.is_empty())
            .map(str::to_owned)
            .ok_or_else(|| AppError::BiliApi {
                code: 0,
                message: format!("upos_uri has no usable key: {}", self.upos_uri),
                voucher: false,
            })
    }
}

/// 一个分片的边界。`chunk` 从 0 起，`part_number` 从 1 起——服务端两个都要。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Chunk {
    pub(crate) chunk: usize,
    pub(crate) part_number: usize,
    pub(crate) start: u64,
    pub(crate) end: u64,
    pub(crate) len: usize,
}

/// 把 `total` 字节按 `chunk_size` 切片。
///
/// 空文件直接报错：preupload 之后才发现传了 0 字节，错误会出现在一个和原因
/// 毫无关系的收尾步骤上。
pub(crate) fn chunk_plan(total: u64, chunk_size: usize) -> Result<Vec<Chunk>, AppError> {
    if chunk_size == 0 {
        return Err(AppError::BiliApi {
            code: 0,
            message: "chunk_size must be greater than zero".to_owned(),
            voucher: false,
        });
    }
    if total == 0 {
        return Err(AppError::BiliApi {
            code: 0,
            message: "refusing to upload an empty file".to_owned(),
            voucher: false,
        });
    }

    let chunks = total.div_ceil(chunk_size as u64);
    let mut plan = Vec::with_capacity(chunks as usize);
    for index in 0..chunks {
        let start = index * chunk_size as u64;
        let len = (total - start).min(chunk_size as u64) as usize;
        plan.push(Chunk {
            chunk: index as usize,
            part_number: index as usize + 1,
            start,
            end: start + len as u64,
            len,
        });
    }
    Ok(plan)
}

/// 分片 PUT 的 query。参数名是 camelCase，写错一个就是 400。
fn chunk_query(
    object_url: &str,
    upload_id: &str,
    total: u64,
    chunks: usize,
    part: Chunk,
) -> String {
    format!(
        "{object_url}?uploadId={}&chunks={chunks}&total={total}&chunk={}&size={}&partNumber={}&start={}&end={}",
        encode_component(upload_id),
        part.chunk,
        part.len,
        part.part_number,
        part.start,
        part.end,
    )
}

/// 收尾时要回传的 parts 清单，按 `partNumber` 升序且必须连续。
fn parts_json(parts: &[Chunk]) -> Value {
    let mut sorted = parts.to_vec();
    sorted.sort_by_key(|part| part.part_number);
    Value::from(
        sorted
            .iter()
            .map(|part| serde_json::json!({ "partNumber": part.part_number, "eTag": "etag" }))
            .collect::<Vec<_>>(),
    )
}

/// 申请上传桶。要 Cookie。
pub(crate) fn preupload(
    client: &BiliClient,
    file_name: &str,
    size: u64,
) -> Result<Bucket, AppError> {
    let url = format!(
        "{PREUPLOAD_URL}?{LINE_QUERY}&name={}&r=upos&profile=ugcupos%2Fbup&ssl=0&version=2.14.0&build=2140000&size={size}",
        encode_component(file_name)
    );
    let body = client.get_url(&url)?;
    let value: Value = serde_json::from_str(&body).map_err(|source| AppError::BiliApi {
        code: 0,
        message: format!("preupload response is not JSON: {source}"),
        voucher: false,
    })?;
    Bucket::from_json(&value)
}

/// 把整个文件传上去，返回稿件提交要用的对象 key。
pub(crate) fn upload(
    client: &BiliClient,
    bucket: &Bucket,
    path: &Path,
) -> Result<String, AppError> {
    let file_name = path
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or_else(|| AppError::BiliApi {
            code: 0,
            message: format!("cannot read a file name from {}", path.display()),
            voucher: false,
        })?
        .to_owned();

    let mut file = File::open(path).map_err(|source| AppError::BiliApi {
        code: 0,
        message: format!("cannot open {}: {source}", path.display()),
        voucher: false,
    })?;
    let total = file
        .metadata()
        .map_err(|source| AppError::BiliApi {
            code: 0,
            message: format!("cannot stat {}: {source}", path.display()),
            voucher: false,
        })?
        .len();

    let plan = chunk_plan(total, bucket.chunk_size())?;
    let object_url = bucket.object_url();

    // 1. upload_id
    let init = client.upos_post(
        &format!("{object_url}?uploads&output=json"),
        &bucket.auth,
        None,
        UPLOAD_TIMEOUTS,
    )?;
    let upload_id = serde_json::from_str::<Value>(&init)
        .ok()
        .and_then(|value| {
            value
                .get("upload_id")
                .and_then(Value::as_str)
                .map(str::to_owned)
        })
        .ok_or_else(|| AppError::BiliApi {
            code: 0,
            message: format!(
                "upos did not return an upload_id: {}",
                super::client::clip(&init, 200)
            ),
            voucher: false,
        })?;

    // 2. 分片
    let mut buffer = vec![0_u8; bucket.chunk_size()];
    for part in &plan {
        file.read_exact(&mut buffer[..part.len])
            .map_err(|source| AppError::BiliApi {
                code: 0,
                message: format!(
                    "cannot read bytes {}-{} of {}: {source}",
                    part.start,
                    part.end,
                    path.display()
                ),
                voucher: false,
            })?;
        let url = chunk_query(&object_url, &upload_id, total, plan.len(), *part);
        client.upos_put(&url, &bucket.auth, &buffer[..part.len], UPLOAD_TIMEOUTS)?;
        eprintln!(
            "moonpub bili: uploaded part {}/{} ({} bytes)",
            part.part_number,
            plan.len(),
            part.len
        );
    }

    // 3. 收尾
    let finish_url = format!(
        "{object_url}?name={}&uploadId={}&biz_id={}&output=json&profile=ugcupos%2Fbup",
        encode_component(&file_name),
        encode_component(&upload_id),
        bucket.biz_id,
    );
    let done = client.upos_post(
        &finish_url,
        &bucket.auth,
        Some(&serde_json::json!({ "parts": parts_json(&plan) })),
        UPLOAD_TIMEOUTS,
    )?;
    let ok = serde_json::from_str::<Value>(&done)
        .ok()
        .and_then(|value| value.get("OK").and_then(Value::as_i64))
        .unwrap_or(0);
    if ok != 1 {
        return Err(AppError::BiliApi {
            code: 0,
            message: format!(
                "upos did not confirm the upload (OK != 1): {}",
                super::client::clip(&done, 200)
            ),
            voucher: false,
        });
    }

    bucket.key()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bucket() -> Bucket {
        Bucket::from_json(&serde_json::json!({
            "chunk_size": 10 * 1024 * 1024,
            "auth": "secret-auth",
            "endpoint": "//upos-sz-upcdnbldsa.bilivideo.com",
            "biz_id": 123456,
            "upos_uri": "upos://bucket/6f0a/8b2c.mp4",
        }))
        .expect("bucket")
    }

    #[test]
    fn object_url_joins_endpoint_and_upos_uri() {
        assert_eq!(
            bucket().object_url(),
            "https://upos-sz-upcdnbldsa.bilivideo.com/bucket/6f0a/8b2c.mp4"
        );
    }

    /// `endpoint` 带协议时不能再拼一个 `https:`，否则地址是 `https:https://…`。
    #[test]
    fn object_url_accepts_an_endpoint_that_already_has_a_scheme() {
        let mut bucket = bucket();
        bucket.endpoint = "https://upos.example.com".to_owned();
        assert_eq!(
            bucket.object_url(),
            "https://upos.example.com/bucket/6f0a/8b2c.mp4"
        );
    }

    /// 提交用的 filename 是对象 key（不带扩展名），不是给人看的标题。
    #[test]
    fn key_is_the_upos_uri_stem() {
        assert_eq!(bucket().key().expect("key"), "8b2c");
    }

    #[test]
    fn missing_bucket_fields_are_reported_by_name() {
        for missing in ["chunk_size", "auth", "endpoint", "biz_id", "upos_uri"] {
            let mut value = serde_json::json!({
                "chunk_size": 1,
                "auth": "a",
                "endpoint": "//e",
                "biz_id": 1,
                "upos_uri": "upos://b/k.mp4",
            });
            value.as_object_mut().expect("object").remove(missing);
            let err = Bucket::from_json(&value).expect_err("缺字段必须报错");
            assert!(err.to_string().contains(missing), "{missing}: {err}");
        }
    }

    #[test]
    fn zero_chunk_size_is_refused() {
        let value = serde_json::json!({
            "chunk_size": 0,
            "auth": "a",
            "endpoint": "//e",
            "biz_id": 1,
            "upos_uri": "upos://b/k.mp4",
        });
        assert!(Bucket::from_json(&value).is_err());
    }

    /// 分片必须正好覆盖整个文件，末片可以短，但不能多也不能少。
    #[test]
    fn chunk_plan_covers_exactly_the_whole_file() {
        let plan = chunk_plan(25, 10).expect("plan");

        assert_eq!(plan.len(), 3);
        assert_eq!(
            plan[0],
            Chunk {
                chunk: 0,
                part_number: 1,
                start: 0,
                end: 10,
                len: 10
            }
        );
        assert_eq!(
            plan[1],
            Chunk {
                chunk: 1,
                part_number: 2,
                start: 10,
                end: 20,
                len: 10
            }
        );
        assert_eq!(
            plan[2],
            Chunk {
                chunk: 2,
                part_number: 3,
                start: 20,
                end: 25,
                len: 5
            }
        );

        let covered: u64 = plan.iter().map(|part| part.len as u64).sum();
        assert_eq!(covered, 25);
        assert_eq!(plan.last().expect("last").end, 25);
    }

    /// 整除时不能多切一个空片：空片 PUT 上去，收尾会拿到不连续的 parts。
    #[test]
    fn an_exact_multiple_does_not_produce_a_trailing_empty_chunk() {
        let plan = chunk_plan(20, 10).expect("plan");
        assert_eq!(plan.len(), 2);
        assert!(plan.iter().all(|part| part.len > 0));
    }

    #[test]
    fn empty_file_and_zero_chunk_size_are_refused() {
        assert!(chunk_plan(0, 10).is_err());
        assert!(chunk_plan(10, 0).is_err());
    }

    /// parts 清单必须按 partNumber 升序连续，否则收尾直接失败。
    #[test]
    fn parts_are_sorted_and_contiguous() {
        let plan = chunk_plan(25, 10).expect("plan");
        let parts = parts_json(&plan);
        let numbers: Vec<i64> = parts
            .as_array()
            .expect("array")
            .iter()
            .map(|part| part["partNumber"].as_i64().expect("number"))
            .collect();
        assert_eq!(numbers, vec![1, 2, 3]);
        assert_eq!(parts[0]["eTag"], "etag");
    }

    /// 分片 query 的参数名是 camelCase，写错一个就是 400。
    #[test]
    fn chunk_query_uses_the_camel_case_names_upos_expects() {
        let url = chunk_query(
            "https://upos.example.com/b/k.mp4",
            "upload-id",
            25,
            3,
            Chunk {
                chunk: 1,
                part_number: 2,
                start: 10,
                end: 20,
                len: 10,
            },
        );

        for expected in [
            "uploadId=upload-id",
            "chunks=3",
            "total=25",
            "chunk=1",
            "size=10",
            "partNumber=2",
            "start=10",
            "end=20",
        ] {
            assert!(url.contains(expected), "{expected} 不在 {url}");
        }
    }
}
