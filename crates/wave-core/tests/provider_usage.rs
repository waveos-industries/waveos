#![expect(
    clippy::unwrap_used,
    reason = "Fixture setup errors must fail the test"
)]

use serde_json::json;
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpListener,
};
use wave_core::provider_usage::{collect_codex, collect_openrouter, collect_vercel, decode_codex};

async fn serve(routes: Vec<(&'static str, u16, String)>) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    tokio::spawn(async move {
        loop {
            let Ok((mut socket, _)) = listener.accept().await else {
                return;
            };
            let routes = routes.clone();
            tokio::spawn(async move {
                let mut buffer = vec![0u8; 4096];
                let count = socket.read(&mut buffer).await.unwrap_or(0);
                let request = String::from_utf8_lossy(&buffer[..count]).to_string();
                let path = request.split_whitespace().nth(1).unwrap_or("").to_owned();
                let authorized = request.contains("Bearer test-key");
                let (status, body) = match routes.iter().find(|(p, _, _)| *p == path) {
                    Some((_, _, _)) if !authorized => (401, "{}".to_owned()),
                    Some((_, status, body)) => (*status, body.clone()),
                    None => (404, "{}".to_owned()),
                };
                let response = format!(
                    "HTTP/1.1 {status} X\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                let _ = socket.write_all(response.as_bytes()).await;
            });
        }
    });
    format!("http://{address}")
}

#[test]
fn codex_limits_decode_windows_credits_and_reject_empty_payloads() {
    let snapshot = decode_codex(&json!({
        "planType": "plus",
        "primary": {"usedPercent": 42.5, "windowDurationMins": 300, "resetsAt": 1_800_000_000},
        "secondary": {"usedPercent": 10, "windowDurationMins": 10080},
        "credits": {"balance": "12.50"}
    }))
    .unwrap();
    assert_eq!(snapshot.plan.as_deref(), Some("plus"));
    assert_eq!(snapshot.windows.len(), 2);
    assert_eq!(snapshot.windows[0].id, "session");
    assert_eq!(snapshot.windows[0].duration_secs, Some(18_000));
    assert_eq!(snapshot.windows[1].used_percent, Some(10.0));
    assert_eq!(snapshot.balance_usd, Some(12.5));
    assert!(decode_codex(&json!({})).is_err());
    assert!(decode_codex(&json!({"primary": {"usedPercent": -1}})).is_err());
}

#[tokio::test]
async fn codex_usage_is_read_through_the_app_server_rpc() {
    let dir = tempfile::tempdir().unwrap();
    let script = dir.path().join("codex.py");
    std::fs::write(
        &script,
        r#"import sys,json
for line in sys.stdin:
 r=json.loads(line);m=r.get('method')
 if 'id' not in r:continue
 if m=='initialize':v={'userAgent':'x'}
 elif m=='account/rateLimits/read':v={'rateLimits':{'planType':'pro','primary':{'usedPercent':7,'windowDurationMins':300}}}
 else:v={}
 print(json.dumps({'id':r['id'],'result':v}),flush=True)
"#,
    )
    .unwrap();
    let path = std::env::var("PATH").unwrap();
    let snapshot = collect_codex(
        &["python3".into(), script.to_string_lossy().into_owned()],
        vec![("PATH".into(), path)],
    )
    .await
    .unwrap();
    assert_eq!(snapshot.plan.as_deref(), Some("pro"));
    assert_eq!(snapshot.windows[0].used_percent, Some(7.0));
}

#[tokio::test]
async fn openrouter_usage_combines_key_cap_and_credit_balance() {
    let base = serve(vec![
        (
            "/api/v1/key",
            200,
            json!({"data": {"limit": 10.0, "usage": 4.0, "limit_reset": "daily", "usage_daily": 1.5}}).to_string(),
        ),
        (
            "/api/v1/credits",
            200,
            json!({"data": {"total_credits": "25.5", "total_usage": "5.5"}}).to_string(),
        ),
    ])
    .await;
    let snapshot = collect_openrouter(&base, "test-key").await.unwrap();
    assert_eq!(snapshot.spend_used_usd, Some(1.5));
    assert_eq!(snapshot.spend_limit_usd, Some(10.0));
    assert_eq!(snapshot.balance_usd, Some(20.0));

    let error = collect_openrouter(&base, "wrong-key").await.unwrap_err();
    assert!(
        error.to_string().contains("rejected the API key"),
        "{error}"
    );
    assert!(!error.to_string().contains("wrong-key"));
}

#[tokio::test]
async fn vercel_usage_reads_balance_and_lifetime_spend() {
    let base = serve(vec![(
        "/v1/credits",
        200,
        json!({"balance": "90.25", "total_used": "9.75"}).to_string(),
    )])
    .await;
    let snapshot = collect_vercel(&base, "test-key").await.unwrap();
    assert_eq!(snapshot.balance_usd, Some(90.25));
    assert_eq!(snapshot.spend_used_usd, Some(9.75));
}
