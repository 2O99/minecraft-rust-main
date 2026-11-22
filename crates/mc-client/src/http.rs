//! A small blocking HTTPS client for the account and session services.
//!
//! authlib reaches them through `HttpURLConnection`
//! (`HttpAuthenticationService.performPostRequest` / `performGetRequest`):
//! 15-second timeouts, UTF-8 bodies, and an error status read like any
//! other answer. The JDK does the TLS there; here Windows' WinHTTP does
//! it, and elsewhere the system's `curl`. One [`Client`] keeps the cookies
//! services set across its requests, as the Microsoft sign-in expects.

use std::io;

/// authlib's connect and read timeouts.
const TIMEOUT_MS: i32 = 15_000;
/// What `HttpURLConnection` calls itself in the launcher's Java.
const AGENT: &str = "Java/1.8.0_51";

/// An answer: the status and the body as text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Response {
    pub status: u16,
    pub body: String,
}

impl Response {
    pub fn is_success(&self) -> bool {
        (200..300).contains(&self.status)
    }

    /// The body as JSON, or `Null` when it is not.
    pub fn json(&self) -> serde_json::Value {
        serde_json::from_str(&self.body).unwrap_or(serde_json::Value::Null)
    }
}

/// The parts of an `http` or `https` URL a request needs.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Url<'a> {
    secure: bool,
    host: &'a str,
    port: u16,
    /// The path and query.
    path: &'a str,
}

fn parse_url(url: &str) -> io::Result<Url<'_>> {
    let bad = || io::Error::new(io::ErrorKind::InvalidInput, format!("bad URL {url}"));
    let (secure, rest) = if let Some(r) = url.strip_prefix("https://") {
        (true, r)
    } else if let Some(r) = url.strip_prefix("http://") {
        (false, r)
    } else {
        return Err(bad());
    };
    let (authority, path) = match rest.find('/') {
        Some(i) => (&rest[..i], &rest[i..]),
        None => (rest, "/"),
    };
    let (host, port) = match authority.rsplit_once(':') {
        Some((h, p)) => (h, p.parse().map_err(|_| bad())?),
        None => (authority, if secure { 443 } else { 80 }),
    };
    if host.is_empty() {
        return Err(bad());
    }
    Ok(Url {
        secure,
        host,
        port,
        path,
    })
}

/// `application/x-www-form-urlencoded`.
pub fn form_encode(fields: &[(&str, &str)]) -> String {
    let escape = |s: &str| {
        let mut out = String::with_capacity(s.len());
        for b in s.bytes() {
            match b {
                b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'*' => {
                    out.push(b as char)
                }
                b' ' => out.push('+'),
                _ => out.push_str(&format!("%{b:02X}")),
            }
        }
        out
    };
    fields
        .iter()
        .map(|(k, v)| format!("{}={}", escape(k), escape(v)))
        .collect::<Vec<_>>()
        .join("&")
}

/// One client: a WinHTTP session (or a cookie jar for `curl`).
pub struct Client {
    #[cfg(windows)]
    inner: winhttp::Client,
    #[cfg(not(windows))]
    inner: curl::Client,
}

impl Client {
    pub fn new() -> io::Result<Self> {
        Ok(Client {
            #[cfg(windows)]
            inner: winhttp::Client::new(AGENT, TIMEOUT_MS)?,
            #[cfg(not(windows))]
            inner: curl::Client::new(AGENT, TIMEOUT_MS)?,
        })
    }

    /// One exchange: the status and the body's bytes.
    fn exchange(
        &self,
        method: &str,
        url: &str,
        headers: &[(&str, &str)],
        body: Option<(&str, &[u8])>,
    ) -> io::Result<(u16, Vec<u8>)> {
        let parsed = parse_url(url)?;
        let mut all: Vec<(&str, &str)> = headers.to_vec();
        if let Some((content_type, _)) = body {
            all.push(("Content-Type", content_type));
        }
        let data = body.map_or(&[][..], |(_, d)| d);
        self.inner.request(method, url, &parsed, &all, data)
    }

    fn request(
        &self,
        method: &str,
        url: &str,
        headers: &[(&str, &str)],
        body: Option<(&str, &[u8])>,
    ) -> io::Result<Response> {
        let (status, bytes) = self.exchange(method, url, headers, body)?;
        Ok(Response {
            status,
            body: String::from_utf8_lossy(&bytes).into_owned(),
        })
    }

    /// `performGetRequest`.
    pub fn get(&self, url: &str, headers: &[(&str, &str)]) -> io::Result<Response> {
        self.request("GET", url, headers, None)
    }

    /// A GET whose answer is kept as bytes (`ThreadDownloadImageData`
    /// reading an image off `HttpURLConnection.getInputStream`).
    pub fn get_bytes(&self, url: &str) -> io::Result<(u16, Vec<u8>)> {
        self.exchange("GET", url, &[], None)
    }

    /// `performPostRequest(url, gson.toJson(input), "application/json")`.
    pub fn post_json(
        &self,
        url: &str,
        headers: &[(&str, &str)],
        json: &serde_json::Value,
    ) -> io::Result<Response> {
        let mut h = headers.to_vec();
        h.push(("Accept", "application/json"));
        self.request(
            "POST",
            url,
            &h,
            Some((
                "application/json; charset=utf-8",
                json.to_string().as_bytes(),
            )),
        )
    }

    /// A PUT of a JSON body (the cosmetics database's REST).
    pub fn put_json(&self, url: &str, json: &serde_json::Value) -> io::Result<Response> {
        self.request(
            "PUT",
            url,
            &[("Accept", "application/json")],
            Some((
                "application/json; charset=utf-8",
                json.to_string().as_bytes(),
            )),
        )
    }

    /// A form post, as OAuth endpoints take them.
    pub fn post_form(&self, url: &str, fields: &[(&str, &str)]) -> io::Result<Response> {
        let body = form_encode(fields);
        self.request(
            "POST",
            url,
            &[("Accept", "application/json")],
            Some(("application/x-www-form-urlencoded", body.as_bytes())),
        )
    }
}

#[cfg(windows)]
mod winhttp {
    use super::Url;
    use std::ffi::c_void;
    use std::io;
    use std::ptr::{null, null_mut};
    use windows_sys::Win32::Networking::WinHttp::*;

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(Some(0)).collect()
    }

    /// The last WinHTTP error, named where the code alone says little.
    fn last_error(what: &str) -> io::Error {
        let e = io::Error::last_os_error();
        let text = match e.raw_os_error() {
            Some(12002) => "the request timed out".to_string(),
            Some(12007) => "the server name could not be resolved".to_string(),
            Some(12029) => "the connection could not be made".to_string(),
            Some(12030) => "the connection was ended".to_string(),
            Some(12175) => "the secure connection failed".to_string(),
            _ => e.to_string(),
        };
        io::Error::new(e.kind(), format!("{what}: {text}"))
    }

    struct Handle(*mut c_void);

    impl Handle {
        fn new(h: *mut c_void, what: &str) -> io::Result<Self> {
            if h.is_null() {
                Err(last_error(what))
            } else {
                Ok(Handle(h))
            }
        }
    }

    impl Drop for Handle {
        fn drop(&mut self) {
            // SAFETY: a handle WinHTTP returned, closed once.
            unsafe { WinHttpCloseHandle(self.0) };
        }
    }

    pub struct Client {
        session: Handle,
    }

    // SAFETY: WinHTTP session handles may be used from any thread, and
    // each request opens its own connection and request handles.
    unsafe impl Send for Client {}
    unsafe impl Sync for Client {}

    impl Client {
        pub fn new(agent: &str, timeout_ms: i32) -> io::Result<Self> {
            let agent = wide(agent);
            // SAFETY: valid null-terminated strings, no proxy names.
            let open = |access| unsafe { WinHttpOpen(agent.as_ptr(), access, null(), null(), 0) };
            let mut h = open(WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY);
            if h.is_null() {
                // Before Windows 8.1.
                h = open(WINHTTP_ACCESS_TYPE_DEFAULT_PROXY);
            }
            let session = Handle::new(h, "WinHttpOpen")?;
            // SAFETY: an open session handle.
            unsafe {
                WinHttpSetTimeouts(session.0, timeout_ms, timeout_ms, timeout_ms, timeout_ms)
            };
            Ok(Client { session })
        }

        pub fn request(
            &self,
            method: &str,
            _full: &str,
            url: &Url,
            headers: &[(&str, &str)],
            body: &[u8],
        ) -> io::Result<(u16, Vec<u8>)> {
            let host = wide(url.host);
            // SAFETY: an open session and a null-terminated host name.
            let connect = Handle::new(
                unsafe { WinHttpConnect(self.session.0, host.as_ptr(), url.port, 0) },
                "WinHttpConnect",
            )?;
            let verb = wide(method);
            let path = wide(url.path);
            let flags = if url.secure { WINHTTP_FLAG_SECURE } else { 0 };
            // SAFETY: an open connection; HTTP/1.1, no referrer, any type.
            let request = Handle::new(
                unsafe {
                    WinHttpOpenRequest(
                        connect.0,
                        verb.as_ptr(),
                        path.as_ptr(),
                        null(),
                        null(),
                        null(),
                        flags,
                    )
                },
                "WinHttpOpenRequest",
            )?;
            let header_text: String = headers
                .iter()
                .map(|(k, v)| format!("{k}: {v}\r\n"))
                .collect();
            let header_wide = wide(&header_text);
            let (header_ptr, header_len) = if header_text.is_empty() {
                (null(), 0)
            } else {
                // -1: the headers are null-terminated.
                (header_wide.as_ptr(), u32::MAX)
            };
            let len = body.len() as u32;
            // SAFETY: the buffers outlive the call, which is synchronous.
            let sent = unsafe {
                WinHttpSendRequest(
                    request.0,
                    header_ptr,
                    header_len,
                    body.as_ptr() as *const c_void,
                    len,
                    len,
                    0,
                )
            };
            if sent == 0 {
                return Err(last_error(url.host));
            }
            // SAFETY: a sent request.
            if unsafe { WinHttpReceiveResponse(request.0, null_mut()) } == 0 {
                return Err(last_error(url.host));
            }
            let mut status: u32 = 0;
            let mut size = std::mem::size_of::<u32>() as u32;
            // SAFETY: a four-byte buffer for the numeric status.
            let ok = unsafe {
                WinHttpQueryHeaders(
                    request.0,
                    WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
                    null(),
                    &mut status as *mut u32 as *mut c_void,
                    &mut size,
                    null_mut(),
                )
            };
            if ok == 0 {
                return Err(last_error(url.host));
            }
            let mut out = Vec::new();
            let mut buf = vec![0u8; 16 * 1024];
            loop {
                let mut read = 0u32;
                // SAFETY: `buf` holds `buf.len()` bytes.
                let ok = unsafe {
                    WinHttpReadData(
                        request.0,
                        buf.as_mut_ptr() as *mut c_void,
                        buf.len() as u32,
                        &mut read,
                    )
                };
                if ok == 0 {
                    return Err(last_error(url.host));
                }
                if read == 0 {
                    break;
                }
                out.extend_from_slice(&buf[..read as usize]);
            }
            drop(request);
            drop(connect);
            Ok((status as u16, out))
        }
    }
}

/// `curl -K -`: the request's options, tokens included, go through stdin
/// rather than the command line other users can read.
#[cfg(any(not(windows), test))]
mod curl {
    use super::Url;
    use std::io::{self, Write};
    use std::path::PathBuf;
    use std::process::{Command, Stdio};

    pub struct Client {
        agent: String,
        timeout_s: i32,
        /// The cookie jar, removed with the client.
        jar: PathBuf,
    }

    impl Client {
        pub fn new(agent: &str, timeout_ms: i32) -> io::Result<Self> {
            let mut id = [0u8; 8];
            mc_protocol::crypt::random_bytes(&mut id).map_err(io::Error::other)?;
            let name: String = id.iter().map(|b| format!("{b:02x}")).collect();
            Ok(Client {
                agent: agent.to_string(),
                timeout_s: (timeout_ms / 1000).max(1),
                jar: std::env::temp_dir().join(format!("mc-client-cookies-{name}.txt")),
            })
        }

        /// A quoted value in curl's config syntax.
        fn quote(s: &str) -> String {
            let mut out = String::with_capacity(s.len() + 2);
            out.push('"');
            for c in s.chars() {
                match c {
                    '\\' => out.push_str("\\\\"),
                    '"' => out.push_str("\\\""),
                    '\n' => out.push_str("\\n"),
                    '\r' => out.push_str("\\r"),
                    '\t' => out.push_str("\\t"),
                    c => out.push(c),
                }
            }
            out.push('"');
            out
        }

        pub fn request(
            &self,
            method: &str,
            full: &str,
            _url: &Url,
            headers: &[(&str, &str)],
            body: &[u8],
        ) -> io::Result<(u16, Vec<u8>)> {
            let q = Self::quote;
            let jar = self.jar.to_string_lossy();
            let mut config = format!(
                "url = {}\nrequest = {}\nuser-agent = {}\nsilent\nshow-error\n\
                 connect-timeout = {t}\nmax-time = {t2}\ncookie = {j}\ncookie-jar = {j}\n\
                 write-out = \"\\n%{{http_code}}\"\n",
                q(full),
                q(method),
                q(&self.agent),
                t = self.timeout_s,
                t2 = self.timeout_s * 2,
                j = q(&jar),
            );
            for (k, v) in headers {
                config.push_str(&format!("header = {}\n", q(&format!("{k}: {v}"))));
            }
            if !body.is_empty() {
                config.push_str(&format!(
                    "data-binary = {}\n",
                    q(&String::from_utf8_lossy(body))
                ));
            }
            let mut child = Command::new("curl")
                .args(["-K", "-"])
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .spawn()?;
            if let Some(mut stdin) = child.stdin.take() {
                stdin.write_all(config.as_bytes())?;
            }
            let out = child.wait_with_output()?;
            // The body, then `write-out`'s newline and status code.
            let stdout = out.stdout;
            let split = stdout.iter().rposition(|&b| b == b'\n');
            let (body, code) = match split {
                Some(i) => (&stdout[..i], &stdout[i + 1..]),
                None => (&[][..], &stdout[..]),
            };
            match String::from_utf8_lossy(code).trim().parse::<u16>() {
                Ok(status) if status != 0 => Ok((status, body.to_vec())),
                _ => Err(io::Error::other(
                    String::from_utf8_lossy(&out.stderr).trim().to_string(),
                )),
            }
        }
    }

    impl Drop for Client {
        fn drop(&mut self) {
            let _ = std::fs::remove_file(&self.jar);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufRead, BufReader, Read, Write};
    use std::net::TcpListener;

    #[test]
    fn urls_split_into_host_port_and_path() {
        assert_eq!(
            parse_url("https://login.live.com/oauth20_token.srf?a=b").unwrap(),
            Url {
                secure: true,
                host: "login.live.com",
                port: 443,
                path: "/oauth20_token.srf?a=b"
            }
        );
        assert_eq!(
            parse_url("http://127.0.0.1:8080").unwrap(),
            Url {
                secure: false,
                host: "127.0.0.1",
                port: 8080,
                path: "/"
            }
        );
        assert!(parse_url("ftp://x/").is_err());
        assert!(parse_url("https://:1/").is_err());
    }

    #[test]
    fn forms_are_url_encoded() {
        assert_eq!(
            form_encode(&[
                ("scope", "service::user.auth.xboxlive.com::MBI_SSL"),
                ("a b", "x&y=z~")
            ]),
            "scope=service%3A%3Auser.auth.xboxlive.com%3A%3AMBI_SSL&a+b=x%26y%3Dz%7E"
        );
    }

    /// One HTTP exchange on a local port: what the client sent, and the
    /// canned answer.
    fn serve_once(
        status: &'static str,
        body: &'static str,
    ) -> (String, std::thread::JoinHandle<String>) {
        serve_bytes_once(status, body.as_bytes())
    }

    fn serve_bytes_once(
        status: &'static str,
        body: &'static [u8],
    ) -> (String, std::thread::JoinHandle<String>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!(
            "http://127.0.0.1:{}/session/join?x=1",
            listener.local_addr().unwrap().port()
        );
        let handle = std::thread::spawn(move || {
            let (s, _) = listener.accept().unwrap();
            let mut r = BufReader::new(s.try_clone().unwrap());
            let mut head = String::new();
            let mut length = 0;
            loop {
                let mut line = String::new();
                r.read_line(&mut line).unwrap();
                if let Some(v) = line.to_ascii_lowercase().strip_prefix("content-length:") {
                    length = v.trim().parse().unwrap();
                }
                head.push_str(&line);
                if line == "\r\n" {
                    break;
                }
            }
            let mut data = vec![0u8; length];
            r.read_exact(&mut data).unwrap();
            let mut s = s;
            write!(
                s,
                "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                body.len()
            )
            .unwrap();
            s.write_all(body).unwrap();
            head + &String::from_utf8(data).unwrap()
        });
        (url, handle)
    }

    fn check_exchange(send: impl Fn(&str) -> io::Result<Response>) {
        let (url, server) = serve_once(
            "403 Forbidden",
            r#"{"error":"ForbiddenOperationException"}"#,
        );
        let r = send(&url).unwrap();
        assert_eq!(r.status, 403);
        assert!(!r.is_success());
        assert_eq!(r.json()["error"], "ForbiddenOperationException");
        let sent = server.join().unwrap();
        assert!(
            sent.starts_with("POST /session/join?x=1 HTTP/1.1\r\n"),
            "{sent}"
        );
        let lower = sent.to_ascii_lowercase();
        assert!(
            lower.contains("content-type: application/json; charset=utf-8\r\n"),
            "{sent}"
        );
        assert!(lower.contains("authorization: bearer abc\r\n"), "{sent}");
        assert!(sent.ends_with(r#"{"serverId":"-5\"q"}"#), "{sent}");

        let (url, server) = serve_once("204 No Content", "");
        let r = send(&url).unwrap();
        assert_eq!((r.status, r.body.as_str()), (204, ""));
        server.join().unwrap();
    }

    #[test]
    fn the_platform_client_posts_and_reads_any_status() {
        let client = Client::new().unwrap();
        check_exchange(|url| {
            client.post_json(
                url,
                &[("Authorization", "Bearer abc")],
                &serde_json::json!({ "serverId": "-5\"q" }),
            )
        });
    }

    /// The `curl` client, where `curl` is installed.
    #[test]
    fn the_curl_client_posts_and_reads_any_status() {
        if std::process::Command::new("curl")
            .arg("--version")
            .output()
            .is_err()
        {
            return;
        }
        let client = curl::Client::new(AGENT, TIMEOUT_MS).unwrap();
        check_exchange(|url| {
            let parsed = parse_url(url).unwrap();
            let (status, body) = client.request(
                "POST",
                url,
                &parsed,
                &[
                    ("Authorization", "Bearer abc"),
                    ("Content-Type", "application/json; charset=utf-8"),
                ],
                br#"{"serverId":"-5\"q"}"#,
            )?;
            Ok(Response {
                status,
                body: String::from_utf8_lossy(&body).into_owned(),
            })
        });
    }

    /// An image comes back byte for byte, newlines and invalid UTF-8
    /// included.
    #[test]
    fn binary_bodies_are_kept_as_bytes() {
        const PNG: &[u8] = b"\x89PNG\r\n\x1a\n\0\xff\xfe\n";
        let client = Client::new().unwrap();
        let (url, server) = serve_bytes_once("200 OK", PNG);
        assert_eq!(client.get_bytes(&url).unwrap(), (200, PNG.to_vec()));
        let sent = server.join().unwrap();
        assert!(
            sent.starts_with("GET /session/join?x=1 HTTP/1.1\r\n"),
            "{sent}"
        );

        if std::process::Command::new("curl")
            .arg("--version")
            .output()
            .is_err()
        {
            return;
        }
        let curl = curl::Client::new(AGENT, TIMEOUT_MS).unwrap();
        let (url, server) = serve_bytes_once("404 Not Found", PNG);
        let parsed = parse_url(&url).unwrap();
        assert_eq!(
            curl.request("GET", &url, &parsed, &[], &[]).unwrap(),
            (404, PNG.to_vec())
        );
        server.join().unwrap();
    }
}
