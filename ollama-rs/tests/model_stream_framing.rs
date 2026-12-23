//! Verifies that streamed model create, push, and pull statuses are framed by newline, not by HTTP chunk.
//!
//! Ollama streams these endpoints as newline-delimited JSON. A chunk may hold several records or
//! cut a record in two, so the client must buffer bytes until a full line has arrived.
#![cfg(feature = "stream")]

use ollama_rs::{models::create::CreateModelRequest, Ollama};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use tokio_stream::StreamExt;

#[tokio::test]
async fn push_stream_reads_records_sharing_one_http_chunk() {
    let body = "{\"status\":\"pushing manifest\"}\n{\"status\":\"success\"}\n";
    let (addr, server) = serve_chunks(vec![body.as_bytes().to_vec()]).await;

    let ollama = Ollama::try_new(format!("http://{addr}")).unwrap();
    let mut stream = ollama
        .push_model_stream("ns/model:tag".into(), false)
        .await
        .unwrap();

    let first = stream.next().await.expect("first status").unwrap();
    assert_eq!(first.message, "pushing manifest");
    let second = stream.next().await.expect("second status").unwrap();
    assert_eq!(second.message, "success");
    assert!(stream.next().await.is_none());

    server.await.unwrap();
}

#[tokio::test]
async fn create_stream_reads_a_record_split_across_http_chunks() {
    let line = "{\"status\":\"creating system layer\"}\n";
    let (head, tail) = line.as_bytes().split_at(12);
    let (addr, server) = serve_chunks(vec![head.to_vec(), tail.to_vec()]).await;

    let ollama = Ollama::try_new(format!("http://{addr}")).unwrap();
    let request = CreateModelRequest::new("test".into());
    let mut stream = ollama.create_model_stream(request).await.unwrap();

    let status = stream.next().await.expect("a status").unwrap();
    assert_eq!(status.message, "creating system layer");
    assert!(stream.next().await.is_none());

    server.await.unwrap();
}

#[tokio::test]
async fn pull_stream_reads_a_record_without_trailing_newline() {
    let body = "{\"status\":\"pulling manifest\"}";
    let (addr, server) = serve_chunks(vec![body.as_bytes().to_vec()]).await;

    let ollama = Ollama::try_new(format!("http://{addr}")).unwrap();
    let mut stream = ollama
        .pull_model_stream("ns/model:tag".into(), false)
        .await
        .unwrap();

    let status = stream.next().await.expect("a status").unwrap();
    assert_eq!(status.message, "pulling manifest");
    assert!(stream.next().await.is_none());

    server.await.unwrap();
}

async fn serve_chunks(chunks: Vec<Vec<u8>>) -> (std::net::SocketAddr, tokio::task::JoinHandle<()>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();

    let server = tokio::spawn(async move {
        let (mut socket, _) = listener.accept().await.unwrap();

        // Drain the request so the client's write side doesn't error.
        let mut request = [0; 4096];
        let _ = socket.read(&mut request).await.unwrap();

        socket
            .write_all(
                b"HTTP/1.1 200 OK\r\ntransfer-encoding: chunked\r\ncontent-type: application/x-ndjson\r\n\r\n",
            )
            .await
            .unwrap();

        for part in chunks {
            socket
                .write_all(format!("{:x}\r\n", part.len()).as_bytes())
                .await
                .unwrap();
            socket.write_all(&part).await.unwrap();
            socket.write_all(b"\r\n").await.unwrap();
            socket.flush().await.unwrap();
            tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        }
        socket.write_all(b"0\r\n\r\n").await.unwrap();
    });

    (addr, server)
}
