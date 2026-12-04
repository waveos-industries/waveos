use crate::{Error, Result};
use reqwest::{Url, redirect};
use std::{
    net::{IpAddr, Ipv4Addr, Ipv6Addr},
    time::Duration,
};

const MAX_REDIRECTS: usize = 5;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Redirects {
    Refuse,
    Validated,
    SameOrigin,
}

pub fn http_client(timeout: Duration, redirects: Redirects) -> Result<reqwest::Client> {
    let policy = match redirects {
        Redirects::Refuse => redirect::Policy::none(),
        Redirects::Validated | Redirects::SameOrigin => {
            let same_origin = redirects == Redirects::SameOrigin;
            redirect::Policy::custom(move |attempt| {
                match check_redirect(attempt.previous(), attempt.url(), same_origin) {
                    Ok(()) => attempt.follow(),
                    Err(reason) => attempt.error(reason),
                }
            })
        }
    };
    reqwest::Client::builder()
        .timeout(timeout)
        .redirect(policy)
        .build()
        .map_err(|error| Error::Invalid(format!("HTTP client error: {error}")))
}

pub fn check_redirect(
    chain: &[Url],
    next: &Url,
    same_origin: bool,
) -> std::result::Result<(), String> {
    let (Some(origin), Some(previous)) = (chain.first(), chain.last()) else {
        return Err("Redirect without an originating request".into());
    };
    if chain.len() > MAX_REDIRECTS {
        return Err(format!("More than {MAX_REDIRECTS} redirects"));
    }
    if !next.username().is_empty() || next.password().is_some() {
        return Err("Redirect target carries credentials".into());
    }
    let local_origin = is_local(origin);
    let local_target = is_local(next);
    match next.scheme() {
        "https" => {}
        "http" if local_target && local_origin => {}
        _ => return Err(format!("Redirect to {} is not HTTPS", redacted(next))),
    }
    if local_target && !local_origin {
        return Err(format!(
            "Redirect to local or private address {} refused",
            redacted(next)
        ));
    }
    if same_origin && next.origin() != previous.origin() {
        return Err(format!(
            "Cross-origin redirect to {} refused",
            redacted(next)
        ));
    }
    Ok(())
}

fn redacted(url: &Url) -> String {
    url.origin().ascii_serialization()
}

fn is_local(url: &Url) -> bool {
    let Some(host) = url.host_str() else {
        return true;
    };
    let host = host.trim_start_matches('[').trim_end_matches(']');
    match host.parse::<IpAddr>() {
        Ok(IpAddr::V4(address)) => local_v4(address),
        Ok(IpAddr::V6(address)) => local_v6(address),
        Err(_) => {
            let domain = host.trim_end_matches('.').to_ascii_lowercase();
            domain == "localhost" || domain.ends_with(".localhost")
        }
    }
}

fn local_v4(address: Ipv4Addr) -> bool {
    address.is_loopback()
        || address.is_private()
        || address.is_link_local()
        || address.is_unspecified()
        || address.is_broadcast()
        || (address.octets()[0] == 100 && (address.octets()[1] & 0xc0) == 64)
}

fn local_v6(address: Ipv6Addr) -> bool {
    if let Some(mapped) = address.to_ipv4_mapped() {
        return local_v4(mapped);
    }
    let first = address.segments()[0];
    address.is_loopback()
        || address.is_unspecified()
        || (first & 0xfe00) == 0xfc00
        || (first & 0xffc0) == 0xfe80
}

#[derive(Debug)]
pub enum ReadFailure {
    TooLarge(usize),
    Transport(reqwest::Error),
}

impl std::fmt::Display for ReadFailure {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::TooLarge(limit) => write!(formatter, "Response exceeds the {limit} byte limit"),
            Self::Transport(error) => write!(formatter, "Failed reading response: {error}"),
        }
    }
}

pub async fn read_capped(
    mut response: reqwest::Response,
    limit: usize,
) -> std::result::Result<Vec<u8>, ReadFailure> {
    if response
        .content_length()
        .is_some_and(|length| length > limit as u64)
    {
        return Err(ReadFailure::TooLarge(limit));
    }
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(ReadFailure::Transport)? {
        if bytes.len() + chunk.len() > limit {
            return Err(ReadFailure::TooLarge(limit));
        }
        bytes.extend_from_slice(&chunk);
    }
    Ok(bytes)
}

pub async fn read_limited(response: reqwest::Response, limit: usize) -> Result<Vec<u8>> {
    read_capped(response, limit)
        .await
        .map_err(|failure| Error::Invalid(failure.to_string()))
}

pub async fn read_json<T: serde::de::DeserializeOwned>(
    response: reqwest::Response,
    limit: usize,
) -> Result<T> {
    Ok(serde_json::from_slice(
        &read_limited(response, limit).await?,
    )?)
}

#[cfg(test)]
#[expect(
    clippy::unwrap_used,
    reason = "Fixture setup errors must fail the test"
)]
mod tests {
    use super::*;

    fn url(text: &str) -> Url {
        Url::parse(text).unwrap()
    }

    async fn read_request(socket: &mut tokio::net::TcpStream) {
        use tokio::io::AsyncReadExt;
        let mut request = Vec::new();
        let mut buffer = [0u8; 512];
        while !request.windows(4).any(|window| window == b"\r\n\r\n") {
            let count = socket.read(&mut buffer).await.unwrap();
            assert!(count > 0, "client closed before sending headers");
            request.extend_from_slice(&buffer[..count]);
        }
    }

    #[test]
    fn redirect_policy_accepts_https_hops_and_rejects_downgrades_and_local_targets() {
        let origin = [url("https://catalog.example/extensions.json")];
        assert!(check_redirect(&origin, &url("https://cdn.example/a?sig=1"), false).is_ok());
        for target in [
            "http://cdn.example/a",
            "http://127.0.0.1:4321/api/snapshot",
            "https://169.254.169.254/latest",
            "https://10.0.0.5/",
            "https://[::1]/",
            "https://[fd00::1]/",
            "https://localhost/",
            "https://user:pass@cdn.example/",
            "file:///etc/passwd",
        ] {
            assert!(
                check_redirect(&origin, &url(target), false).is_err(),
                "{target}"
            );
        }
        let local = [url("http://127.0.0.1:9000/catalog.json")];
        assert!(check_redirect(&local, &url("http://localhost:9000/other"), false).is_ok());
    }

    #[test]
    fn same_origin_policy_rejects_cross_origin_hops() {
        let origin = [url("https://auth.example/token")];
        assert!(check_redirect(&origin, &url("https://auth.example/v2/token"), true).is_ok());
        assert!(check_redirect(&origin, &url("https://other.example/token"), true).is_err());
        let long: Vec<_> = (0..=MAX_REDIRECTS)
            .map(|n| url(&format!("https://auth.example/{n}")))
            .collect();
        assert!(check_redirect(&long, &url("https://auth.example/next"), true).is_err());
    }

    #[tokio::test]
    async fn client_refuses_redirects_to_disallowed_targets() {
        use tokio::io::AsyncWriteExt;
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            for target in [
                "http://203.0.113.10/payload",
                "https://other.example/payload",
            ] {
                let (mut socket, _) = listener.accept().await.unwrap();
                read_request(&mut socket).await;
                socket
                    .write_all(
                        format!(
                            "HTTP/1.1 302 Found\r\nLocation: {target}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                        )
                        .as_bytes(),
                    )
                    .await
                    .unwrap();
            }
        });
        let base = format!("http://{address}/start");
        let validated = http_client(Duration::from_secs(5), Redirects::Validated).unwrap();
        let error = validated.get(&base).send().await.unwrap_err();
        assert!(error.is_redirect(), "{error}");
        let same_origin = http_client(Duration::from_secs(5), Redirects::SameOrigin).unwrap();
        let error = same_origin.get(&base).send().await.unwrap_err();
        assert!(error.is_redirect(), "{error}");
        server.await.unwrap();
    }

    #[tokio::test]
    async fn bounded_reads_reject_declared_and_streamed_oversize_bodies() {
        use tokio::io::AsyncWriteExt;
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            for response in [
                "HTTP/1.1 200 OK\r\nContent-Length: 64\r\nConnection: close\r\n\r\n0123456789012345678901234567890123456789012345678901234567890123".to_owned(),
                format!(
                    "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\nConnection: close\r\n\r\n20\r\n{}\r\n20\r\n{}\r\n0\r\n\r\n",
                    "a".repeat(32),
                    "b".repeat(32)
                ),
                "HTTP/1.1 200 OK\r\nContent-Length: 8\r\nConnection: close\r\n\r\nfixture!".to_owned(),
            ] {
                let (mut socket, _) = listener.accept().await.unwrap();
                read_request(&mut socket).await;
                socket.write_all(response.as_bytes()).await.unwrap();
            }
        });
        let client = http_client(Duration::from_secs(5), Redirects::Refuse).unwrap();
        let target = format!("http://{address}/");
        for _ in 0..2 {
            let response = client.get(&target).send().await.unwrap();
            assert!(read_limited(response, 40).await.is_err());
        }
        let response = client.get(&target).send().await.unwrap();
        assert_eq!(read_limited(response, 40).await.unwrap(), b"fixture!");
        server.await.unwrap();
    }
}
