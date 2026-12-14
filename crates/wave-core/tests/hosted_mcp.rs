#![expect(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "Fixture setup errors must fail the test"
)]

use std::time::Duration;
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpStream,
};
use wave_core::{extensions::hosted_mcp::HostedMcp, store::Store};

#[tokio::test]
async fn answers_a_request_sent_in_a_single_write() {
    let root = tempfile::tempdir().unwrap();
    let store = Store::open(root.path()).await.unwrap();
    let hosted = HostedMcp::start(root.path().to_path_buf(), store, "T-1".to_owned())
        .await
        .unwrap();
    let wave_acp::McpServer::Http { url, headers, .. } = hosted.mcp_server() else {
        panic!("hosted MCP must be HTTP");
    };
    let address = url.trim_start_matches("http://").trim_end_matches("/mcp");
    let body = r#"{"jsonrpc":"2.0","id":1,"method":"tools/list"}"#;
    let request = format!(
        "POST /mcp HTTP/1.1\r\nHost: {address}\r\nAuthorization: {}\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",
        headers[0].1,
        body.len()
    );
    let mut stream = TcpStream::connect(address).await.unwrap();
    stream.write_all(request.as_bytes()).await.unwrap();
    let mut response = String::new();
    tokio::time::timeout(Duration::from_secs(5), stream.read_to_string(&mut response))
        .await
        .expect("hosted MCP must answer without waiting for more bytes")
        .unwrap();
    assert!(response.starts_with("HTTP/1.1 200 OK"), "{response}");
    assert!(response.contains("wave__task_list"), "{response}");
}
