//! A base URL with a path (for example Ollama behind a reverse proxy at
//! `http://host/ollama`) must keep that path when endpoints are appended.

use ollama_rs::Ollama;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

#[tokio::test]
async fn requests_go_under_a_base_url_path_without_trailing_slash() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();

    let server = tokio::spawn(async move {
        let (mut socket, _) = listener.accept().await.unwrap();
        let mut request = [0; 4096];
        let n = socket.read(&mut request).await.unwrap();
        let request_line = String::from_utf8_lossy(&request[..n])
            .lines()
            .next()
            .unwrap_or_default()
            .to_string();
        let body = r#"{"models":[]}"#;
        socket
            .write_all(
                format!(
                    "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
                    body.len()
                )
                .as_bytes(),
            )
            .await
            .unwrap();
        request_line
    });

    let ollama = Ollama::try_new(format!("http://{addr}/ollama")).unwrap();
    let models = ollama.list_local_models().await.unwrap();
    assert!(models.is_empty());

    assert_eq!(server.await.unwrap(), "GET /ollama/api/tags HTTP/1.1");
}
