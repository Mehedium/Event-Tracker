//! Firestore over REST (v1), blocking reqwest. Only what the portal pages need: list a
//! collection, batch-get by id, run a query, and commit a set of writes atomically.
//!
//! Documents are kept as plain JSON (`serde_json::Value` objects). Firestore timestamps
//! become `{"$ts": "<RFC 3339>"}` so they survive a round trip (an undo re-creates a deleted
//! document with its original `createdAt`).

use std::time::Duration;

use serde_json::{json, Map, Value};

/// One document: id, fields as plain JSON, and Firestore's `updateTime` (for preconditions).
#[derive(Clone, Debug, PartialEq)]
pub struct Doc {
    pub id: String,
    pub fields: Map<String, Value>,
    pub update_time: String,
}

#[derive(Debug)]
pub enum FsError {
    /// No connection (or a timeout): the write can be queued and retried.
    Offline(String),
    /// A precondition failed: the document changed (or was deleted) since it was read.
    Conflict,
    NotFound,
    /// The sign-in was refused (expired or revoked).
    Auth(String),
    Other(String),
}

impl std::fmt::Display for FsError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            FsError::Offline(m) => write!(f, "Offline: {m}"),
            FsError::Conflict => write!(f, "It changed on the web in the meantime."),
            FsError::NotFound => write!(f, "Not found."),
            FsError::Auth(m) => write!(f, "Sign-in expired: {m}"),
            FsError::Other(m) => write!(f, "{m}"),
        }
    }
}

pub type FsResult<T> = Result<T, FsError>;

// ── Value codec ─────────────────────────────────────────────────────────────

pub fn decode(v: &Value) -> Value {
    let Some(o) = v.as_object() else { return Value::Null };
    if let Some(s) = o.get("stringValue") {
        return s.clone();
    }
    if let Some(i) = o.get("integerValue") {
        return match i {
            Value::String(s) => s.parse::<i64>().map(Value::from).unwrap_or(Value::Null),
            other => other.clone(),
        };
    }
    if let Some(d) = o.get("doubleValue") {
        return match d {
            Value::String(s) => s.parse::<f64>().ok().and_then(|f| serde_json::Number::from_f64(f).map(Value::Number)).unwrap_or(Value::Null),
            other => other.clone(),
        };
    }
    if let Some(b) = o.get("booleanValue") {
        return b.clone();
    }
    if o.contains_key("nullValue") {
        return Value::Null;
    }
    if let Some(t) = o.get("timestampValue") {
        return json!({ "$ts": t });
    }
    if let Some(m) = o.get("mapValue") {
        return Value::Object(decode_fields(m.get("fields")));
    }
    if let Some(a) = o.get("arrayValue") {
        return Value::Array(a.get("values").and_then(Value::as_array).map(|vs| vs.iter().map(decode).collect()).unwrap_or_default());
    }
    if let Some(r) = o.get("referenceValue") {
        return r.clone();
    }
    Value::Null
}

pub fn decode_fields(fields: Option<&Value>) -> Map<String, Value> {
    fields.and_then(Value::as_object).map(|m| m.iter().map(|(k, v)| (k.clone(), decode(v))).collect()).unwrap_or_default()
}

/// Plain JSON → Firestore value. Whole numbers go out as `integerValue`, like the JS SDK.
pub fn encode(v: &Value) -> Value {
    match v {
        Value::Null => json!({ "nullValue": null }),
        Value::Bool(b) => json!({ "booleanValue": b }),
        Value::Number(n) => {
            if let Some(i) = n.as_i64() {
                json!({ "integerValue": i.to_string() })
            } else {
                let f = n.as_f64().unwrap_or(0.0);
                if f.fract() == 0.0 && f.abs() < 9.0e15 {
                    json!({ "integerValue": (f as i64).to_string() })
                } else {
                    json!({ "doubleValue": f })
                }
            }
        }
        Value::String(s) => json!({ "stringValue": s }),
        Value::Array(a) => json!({ "arrayValue": { "values": a.iter().map(encode).collect::<Vec<_>>() } }),
        Value::Object(o) => {
            if let (1, Some(Value::String(t))) = (o.len(), o.get("$ts")) {
                return json!({ "timestampValue": t });
            }
            json!({ "mapValue": { "fields": encode_fields(o) } })
        }
    }
}

pub fn encode_fields(m: &Map<String, Value>) -> Value {
    Value::Object(m.iter().map(|(k, v)| (k.clone(), encode(v))).collect())
}

fn doc_from(v: &Value) -> Option<Doc> {
    let name = v.get("name")?.as_str()?;
    Some(Doc { id: name.rsplit('/').next()?.to_string(), fields: decode_fields(v.get("fields")), update_time: v.get("updateTime").and_then(Value::as_str).unwrap_or("").to_string() })
}

// ── Writes ──────────────────────────────────────────────────────────────────

pub enum Pre {
    None,
    /// Create only.
    Missing,
    Exists,
    UpdateTime(String),
}

pub enum Write {
    /// Set the given fields (all of them when `mask` is None) and, optionally, put the
    /// server's time into some fields (`createdAt`, `timestamp`).
    Set { coll: &'static str, id: String, fields: Map<String, Value>, mask: Option<Vec<String>>, server_time: Vec<&'static str>, pre: Pre },
    Delete { coll: &'static str, id: String, pre: Pre },
}

pub struct Committed {
    /// One per write, in order (empty for deletes).
    pub update_times: Vec<String>,
    pub commit_time: String,
}

// ── Client ──────────────────────────────────────────────────────────────────

pub struct Fs {
    project: String,
    http: reqwest::blocking::Client,
}

impl Fs {
    pub fn new(project: &str) -> Fs {
        let http = reqwest::blocking::Client::builder()
            .timeout(Duration::from_secs(25))
            .connect_timeout(Duration::from_secs(8))
            .user_agent(concat!("EventTracker/", env!("CARGO_PKG_VERSION")))
            .build()
            .unwrap_or_default();
        Fs { project: project.trim().to_string(), http }
    }

    fn root(&self) -> String {
        format!("projects/{}/databases/(default)/documents", self.project)
    }

    fn url(&self, tail: &str) -> String {
        format!("https://firestore.googleapis.com/v1/{}{}", self.root(), tail)
    }

    pub fn name(&self, coll: &str, id: &str) -> String {
        format!("{}/{}/{}", self.root(), coll, id)
    }

    fn send(&self, req: reqwest::blocking::RequestBuilder, token: &str) -> FsResult<Value> {
        let resp = req.bearer_auth(token).send().map_err(|e| {
            if e.is_connect() || e.is_timeout() || e.is_request() {
                FsError::Offline(e.to_string())
            } else {
                FsError::Other(e.to_string())
            }
        })?;
        let status = resp.status();
        let body: Value = resp.json().unwrap_or(Value::Null);
        if status.is_success() {
            return Ok(body);
        }
        let err = body.get("error");
        let code = err.and_then(|e| e.get("status")).and_then(Value::as_str).unwrap_or("");
        let msg = err.and_then(|e| e.get("message")).and_then(Value::as_str).unwrap_or(status.as_str()).to_string();
        Err(match (status.as_u16(), code) {
            (_, "FAILED_PRECONDITION") => FsError::Conflict,
            (404, _) | (_, "NOT_FOUND") => FsError::NotFound,
            (401, _) | (_, "UNAUTHENTICATED") => FsError::Auth(msg),
            (403, _) | (_, "PERMISSION_DENIED") => FsError::Other(format!("Permission denied: {msg}")),
            (500..=599, _) => FsError::Offline(msg),
            _ => FsError::Other(msg),
        })
    }

    /// Every document of a collection, 300 at a time.
    pub fn list_all(&self, token: &str, coll: &str) -> FsResult<Vec<Doc>> {
        let mut out = Vec::new();
        let mut page: Option<String> = None;
        loop {
            let mut req = self.http.get(self.url(&format!("/{coll}"))).query(&[("pageSize", "300")]);
            if let Some(p) = &page {
                req = req.query(&[("pageToken", p.as_str())]);
            }
            let v = self.send(req, token)?;
            if let Some(docs) = v.get("documents").and_then(Value::as_array) {
                out.extend(docs.iter().filter_map(doc_from));
            }
            match v.get("nextPageToken").and_then(Value::as_str) {
                Some(t) if !t.is_empty() => page = Some(t.to_string()),
                _ => break,
            }
        }
        Ok(out)
    }

    pub fn get(&self, token: &str, coll: &str, id: &str) -> FsResult<Option<Doc>> {
        match self.send(self.http.get(self.url(&format!("/{coll}/{id}"))), token) {
            Ok(v) => Ok(doc_from(&v)),
            Err(FsError::NotFound) => Ok(None),
            Err(e) => Err(e),
        }
    }

    /// Fetch documents by id: `(found, missing ids)`.
    pub fn batch_get(&self, token: &str, coll: &str, ids: &[String]) -> FsResult<(Vec<Doc>, Vec<String>)> {
        let (mut found, mut missing) = (Vec::new(), Vec::new());
        for chunk in ids.chunks(100) {
            let names: Vec<String> = chunk.iter().map(|id| self.name(coll, id)).collect();
            let v = self.send(self.http.post(self.url(":batchGet")).json(&json!({ "documents": names })), token)?;
            for item in v.as_array().into_iter().flatten() {
                if let Some(d) = item.get("found").and_then(doc_from) {
                    found.push(d);
                } else if let Some(m) = item.get("missing").and_then(Value::as_str) {
                    missing.push(m.rsplit('/').next().unwrap_or("").to_string());
                }
            }
        }
        Ok((found, missing))
    }

    pub fn run_query(&self, token: &str, query: Value) -> FsResult<Vec<Doc>> {
        let v = self.send(self.http.post(self.url(":runQuery")).json(&json!({ "structuredQuery": query })), token)?;
        Ok(v.as_array().into_iter().flatten().filter_map(|r| r.get("document")).filter_map(doc_from).collect())
    }

    pub fn commit(&self, token: &str, writes: Vec<Write>) -> FsResult<Committed> {
        let pre_json = |p: &Pre| match p {
            Pre::None => None,
            Pre::Missing => Some(json!({ "exists": false })),
            Pre::Exists => Some(json!({ "exists": true })),
            Pre::UpdateTime(t) => Some(json!({ "updateTime": t })),
        };
        let body: Vec<Value> = writes
            .iter()
            .map(|w| match w {
                Write::Set { coll, id, fields, mask, server_time, pre } => {
                    let mut o = json!({ "update": { "name": self.name(coll, id), "fields": encode_fields(fields) } });
                    if let Some(m) = mask {
                        o["updateMask"] = json!({ "fieldPaths": m });
                    }
                    if !server_time.is_empty() {
                        o["updateTransforms"] = Value::Array(server_time.iter().map(|f| json!({ "fieldPath": f, "setToServerValue": "REQUEST_TIME" })).collect());
                    }
                    if let Some(p) = pre_json(pre) {
                        o["currentDocument"] = p;
                    }
                    o
                }
                Write::Delete { coll, id, pre } => {
                    let mut o = json!({ "delete": self.name(coll, id) });
                    if let Some(p) = pre_json(pre) {
                        o["currentDocument"] = p;
                    }
                    o
                }
            })
            .collect();
        let v = self.send(self.http.post(self.url(":commit")).json(&json!({ "writes": body })), token)?;
        Ok(Committed {
            update_times: v.get("writeResults").and_then(Value::as_array).map(|a| a.iter().map(|r| r.get("updateTime").and_then(Value::as_str).unwrap_or("").to_string()).collect()).unwrap_or_default(),
            commit_time: v.get("commitTime").and_then(Value::as_str).unwrap_or("").to_string(),
        })
    }
}

/// `field > timestamp`, oldest first.
pub fn audit_since(after_rfc3339: &str, limit: u32) -> Value {
    json!({
        "from": [{ "collectionId": super::AUDIT }],
        "where": { "fieldFilter": { "field": { "fieldPath": "timestamp" }, "op": "GREATER_THAN", "value": { "timestampValue": after_rfc3339 } } },
        "orderBy": [{ "field": { "fieldPath": "timestamp" }, "direction": "ASCENDING" }],
        "limit": limit
    })
}

/// The newest audit row (its server timestamp anchors the delta sync after a full read).
pub fn audit_latest() -> Value {
    json!({
        "from": [{ "collectionId": super::AUDIT }],
        "orderBy": [{ "field": { "fieldPath": "timestamp" }, "direction": "DESCENDING" }],
        "limit": 1
    })
}

pub fn track_num_taken(n: i64) -> Value {
    json!({
        "from": [{ "collectionId": super::PRODUCTS }],
        "where": { "fieldFilter": { "field": { "fieldPath": "trackNum" }, "op": "EQUAL", "value": { "integerValue": n.to_string() } } },
        "limit": 1
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn values_round_trip() {
        let plain = json!({
            "date": "2026-12-07", "sale": 12000, "profitPct": 0.18, "soldAtMillis": null, "ok": true,
            "createdAt": { "$ts": "2026-12-07T05:00:00.123Z" }, "tags": ["a", 2], "nested": { "x": 1.5 }
        });
        let enc = encode(&plain);
        assert_eq!(enc["mapValue"]["fields"]["sale"], json!({ "integerValue": "12000" }));
        assert_eq!(enc["mapValue"]["fields"]["profitPct"], json!({ "doubleValue": 0.18 }));
        assert_eq!(enc["mapValue"]["fields"]["createdAt"], json!({ "timestampValue": "2026-12-07T05:00:00.123Z" }));
        assert_eq!(decode(&enc), plain);
    }

    #[test]
    fn whole_floats_go_out_as_integers_like_the_js_sdk() {
        assert_eq!(encode(&json!(250.0)), json!({ "integerValue": "250" }));
        assert_eq!(encode(&json!(250.5)), json!({ "doubleValue": 250.5 }));
    }
}
