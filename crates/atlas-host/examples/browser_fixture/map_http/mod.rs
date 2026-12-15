//! HTTP helpers for the supplied-map browser fixture.
use std::io;
use tiny_http::{Header, Request};
pub mod assets;
pub mod static_files;
pub fn decode_request<T: serde::de::DeserializeOwned>(request: &mut Request) -> io::Result<T> {
    // JavaScript numbers may use either CBOR integer or float encoding. Requests
    // are structured values; deserialize through that model before typed fields.
    let value: serde_json::Value =
        ciborium::from_reader(request.as_reader()).map_err(io::Error::other)?;
    serde_json::from_value(value).map_err(io::Error::other)
}
fn header(name: &str, value: &str) -> io::Result<Header> {
    Header::from_bytes(name, value).map_err(|_| io::Error::other("Invalid HTTP header"))
}
