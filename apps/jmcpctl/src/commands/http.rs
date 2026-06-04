use anyhow::Result;
use serde_json::Value;

pub(super) fn print_json(value: &Value) -> Result<()> {
    println!("{}", serde_json::to_string_pretty(value)?);
    Ok(())
}

pub(super) async fn get_json(client: &reqwest::Client, server: &str, path: &str) -> Result<Value> {
    let response = client.get(format!("{server}{path}")).send().await?;
    read_json_response(path, response).await
}

pub(super) async fn post_json<T: serde::Serialize + ?Sized>(
    client: &reqwest::Client,
    server: &str,
    path: &str,
    body: &T,
) -> Result<Value> {
    let response = client
        .post(format!("{server}{path}"))
        .json(body)
        .send()
        .await?;
    read_json_response(path, response).await
}

async fn read_json_response(path: &str, response: reqwest::Response) -> Result<Value> {
    let status = response.status();
    let text = response.text().await?;
    if !status.is_success() {
        anyhow::bail!("JMCP API {path} returned {status}: {text}");
    }
    Ok(serde_json::from_str(&text)?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::thread;

    #[tokio::test]
    async fn request_error_includes_path_status_and_body() {
        let server = serve_once("HTTP/1.1 418 I'm a teapot", r#"{"error":"short"}"#);
        let client = reqwest::Client::new();
        let err = get_json(&client, &server, "/health").await.unwrap_err();
        let message = err.to_string();

        assert!(message.contains("JMCP API /health returned 418"));
        assert!(message.contains(r#"{"error":"short"}"#));
    }

    fn serve_once(status_line: &'static str, body: &'static str) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();

        thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut request = [0; 1024];
            let _ = stream.read(&mut request);
            let response = format!(
                "{status_line}\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
                body.len()
            );
            stream.write_all(response.as_bytes()).unwrap();
            stream.flush().unwrap();
        });

        format!("http://{addr}")
    }
}
