use crate::error::AppError;
use reqwest::{Client, StatusCode};
use serde::Serialize;
use std::time::{Duration, Instant};

pub(super) const CENTRAL: &str = "https://repo.maven.apache.org/maven2/";
const SECONDARY: &str = "https://repo1.maven.org/maven2/";
const MAX_ATTEMPTS: u8 = 3;

#[derive(Clone, Copy, Serialize, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub enum Phase {
    Metadata,
    Download,
    Verify,
    Unpack,
}

#[derive(Clone, Copy, Serialize, Debug)]
pub struct Progress {
    pub phase: Phase,
    pub attempt: u8,
    pub received: u64,
    pub total: Option<u64>,
}

pub(super) type Report<'a> = &'a (dyn Fn(Progress) + Send + Sync);

impl Progress {
    pub(super) fn stage(phase: Phase) -> Self {
        Self {
            phase,
            attempt: 1,
            received: 0,
            total: None,
        }
    }
}

pub(super) fn client() -> Result<Client, AppError> {
    Client::builder()
        .https_only(true)
        .user_agent("DbPaw JDBC manager")
        .connect_timeout(Duration::from_secs(15))
        .read_timeout(Duration::from_secs(30))
        .timeout(Duration::from_secs(300))
        .build()
        .map_err(|e| AppError::internal(e.to_string()))
}

fn retryable(status: StatusCode) -> bool {
    matches!(status.as_u16(), 408 | 429 | 500 | 502 | 503 | 504)
}

fn endpoint(url: &str, attempt: u8) -> String {
    if attempt == 2 {
        if let Some(path) = url.strip_prefix(CENTRAL) {
            return format!("{SECONDARY}{path}");
        }
    }
    url.to_owned()
}

// Only retry idempotent asset requests. Parsing, checksum and storage failures
// are handled by the caller and never cause a second download.
pub(super) async fn get(
    client: &Client,
    url: &str,
    max: usize,
    phase: Phase,
    report: Report<'_>,
) -> Result<Vec<u8>, AppError> {
    let transfer = async {
        for attempt in 1..=MAX_ATTEMPTS {
            let progress = Progress {
                attempt,
                ..Progress::stage(phase)
            };
            report(progress);
            match request(client, &endpoint(url, attempt), max, progress, report).await {
                Ok(data) => return Ok(data),
                Err((error, retry)) => {
                    if !retry || attempt == MAX_ATTEMPTS {
                        return Err(error);
                    }
                    tokio::time::sleep(Duration::from_millis(500 * u64::from(attempt))).await;
                }
            }
        }
        unreachable!()
    };
    tokio::time::timeout(Duration::from_secs(300), transfer)
        .await
        .map_err(|_| AppError::internal("JDBC download timed out"))?
}

async fn request(
    client: &Client,
    url: &str,
    max: usize,
    mut progress: Progress,
    report: Report<'_>,
) -> Result<Vec<u8>, (AppError, bool)> {
    let mut response = client.get(url).send().await.map_err(|e| {
        let transient = e.is_connect() || e.is_timeout();
        (
            AppError::internal(format!("JDBC download failed: {}", e.without_url())),
            transient,
        )
    })?;
    let status = response.status();
    if !status.is_success() {
        // Don't retry earlier than an explicit server backoff requirement.
        let retry = retryable(status)
            && !response
                .headers()
                .contains_key(reqwest::header::RETRY_AFTER);
        return Err((
            AppError::internal(format!("JDBC download HTTP {status}")),
            retry,
        ));
    }
    let oversized = || (AppError::validation("Download exceeds size limit"), false);
    progress.total = response.content_length();
    if progress.total.is_some_and(|n| n > max as u64) {
        return Err(oversized());
    }
    let mut data = Vec::new();
    let mut last = Instant::now();
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(|_| (AppError::internal("JDBC download interrupted"), true))?
    {
        if chunk.len() > max - data.len() {
            return Err(oversized());
        }
        data.extend_from_slice(&chunk);
        progress.received = data.len() as u64;
        if last.elapsed() >= Duration::from_millis(150) {
            report(progress);
            last = Instant::now();
        }
    }
    report(progress);
    Ok(data)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;
    use tokio::{
        io::{AsyncBufReadExt, AsyncWriteExt, BufReader},
        net::TcpListener,
    };

    #[test]
    fn only_central_uses_the_alternate_endpoint() {
        let path = "org/example/a.jar.sha1";
        let url = format!("{CENTRAL}{path}");
        assert_eq!(endpoint(&url, 1), url);
        assert_eq!(endpoint(&url, 2), format!("{SECONDARY}{path}"));
        assert_eq!(endpoint(&url, 3), url);
        let other = "https://github.com/adoptium/temurin21-binaries/releases/download/a";
        assert_eq!(endpoint(other, 2), other);
        assert!(!retryable(StatusCode::NOT_FOUND));
        assert!(retryable(StatusCode::BAD_GATEWAY));
    }

    // A plain HTTP client is injected only for this loopback fixture.
    async fn simulate(responses: Vec<&'static str>) -> (Result<Vec<u8>, AppError>, Vec<Progress>) {
        let server = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}/artifact", server.local_addr().unwrap());
        let serve = async move {
            for response in responses {
                let (mut socket, _) = server.accept().await.unwrap();
                let mut lines = BufReader::new(&mut socket).lines();
                assert!(lines
                    .next_line()
                    .await
                    .unwrap()
                    .unwrap()
                    .starts_with("GET "));
                while !lines.next_line().await.unwrap().unwrap().is_empty() {}
                socket
                    .write_all(format!("HTTP/1.1 {response}").as_bytes())
                    .await
                    .unwrap();
            }
        };
        let events = Mutex::new(Vec::new());
        let client = Client::builder().no_proxy().build().unwrap();
        // A regression in the attempt count should fail quickly instead of leaving
        // a fixture thread blocked forever waiting for the next connection.
        let result = tokio::time::timeout(Duration::from_secs(10), async {
            let report = |p| events.lock().unwrap().push(p);
            let (_, result) = tokio::join!(serve, get(&client, &url, 5, Phase::Download, &report));
            result
        })
        .await
        .unwrap();
        (result, events.into_inner().unwrap())
    }

    #[tokio::test]
    async fn transient_status_and_truncated_body_restart_from_zero() {
        let (result, events) = simulate(vec![
            "503 Unavailable\r\nContent-Length: 0\r\n\r\n",
            "200 OK\r\nContent-Length: 5\r\n\r\nxx",
            "200 OK\r\nContent-Length: 5\r\n\r\nhello",
        ])
        .await;
        assert_eq!(result.unwrap(), b"hello");
        assert_eq!(
            events
                .iter()
                .filter(|e| e.received == 0)
                .map(|e| e.attempt)
                .collect::<Vec<_>>(),
            [1, 2, 3]
        );
        let last = events.last().unwrap();
        assert_eq!((last.received, last.total), (5, Some(5)));
    }

    #[tokio::test]
    async fn permanent_errors_are_not_retried() {
        for response in [
            "404 Missing\r\nContent-Length: 0\r\n\r\n",
            "429 Limited\r\nRetry-After: 90\r\nContent-Length: 0\r\n\r\n",
            "200 OK\r\nContent-Length: 6\r\n\r\n",
            "200 OK\r\nConnection: close\r\n\r\n123456",
        ] {
            let (result, events) = simulate(vec![response]).await;
            assert!(result.is_err());
            assert_eq!(events.len(), 1);
        }
    }
}
