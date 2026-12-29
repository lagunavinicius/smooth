//! Fetching documents, and new versions of the program.
use std::ffi::c_void;
use windows::core::*;
use windows::Win32::Foundation::{ERROR_FILE_TOO_LARGE, E_INVALIDARG};
use windows::Win32::Networking::WinHttp::*;

struct Handle(*mut c_void);
impl Handle {
    fn new(p: *mut c_void) -> Result<Handle> {
        if p.is_null() {
            Err(Error::from_thread())
        } else {
            Ok(Handle(p))
        }
    }
}
impl Drop for Handle {
    fn drop(&mut self) {
        unsafe {
            let _ = WinHttpCloseHandle(self.0);
        }
    }
}

const LIMIT: usize = 8 << 20;

pub fn get(url: &str) -> Result<String> {
    get_up_to(url, LIMIT)
}
/// The same for what may be longer.
pub fn get_up_to(url: &str, limit: usize) -> Result<String> {
    fetch(url, limit, |_| {}).map(|b| String::from_utf8_lossy(&b).into_owned())
}
/// The server has answered that there is no such thing.
pub fn missing(e: &Error) -> bool {
    e.code() == status(404)
}
fn status(code: u32) -> HRESULT {
    HRESULT(0x8019_0000u32 as i32 | code as i32)
}

/// What is longer than `limit` bytes is an error: a part of it could be taken for the whole. `so_far` hears how many there are.
pub fn fetch(url: &str, limit: usize, so_far: impl FnMut(usize)) -> Result<Vec<u8>> {
    let t = Talk::open("GET", &Address::read(url)?)?;
    t.send(&[], &[])?;
    let code = t.code()?;
    if code != 200 {
        return Err(Error::new(status(code), format!("HTTP {code}")));
    }
    t.body(limit, so_far)
}

/// A request to a service that wants to know who asks. It may carry what nobody else should see, so it has no `Debug`.
pub struct Request<'a> {
    pub method: &'a str,
    pub url: &'a str,
    pub headers: &'a [(&'a str, &'a str)],
    pub body: &'a str,
}
/// What came back, whether it is good news or not.
pub struct Answer {
    pub code: u32,
    /// The header `Retry-After`.
    pub wait: Option<String>,
    pub body: String,
}
/// Ask one server and nobody else: a redirect is an answer like any other, because WinHTTP would take the headers
/// along to wherever it leads. No cookies are kept or sent. More than `limit` bytes are an error.
pub fn ask(r: &Request, limit: usize) -> Result<Answer> {
    ask_at(&Address::read(r.url)?, r, limit)
}
fn ask_at(to: &Address, r: &Request, limit: usize) -> Result<Answer> {
    // A line break in a header would begin another one.
    if r.headers.iter().any(|(k, v)| k.is_empty() || !k.bytes().chain(v.bytes()).all(|b| b == b' ' || b.is_ascii_graphic())) {
        return Err(E_INVALIDARG.into());
    }
    let t = Talk::open(r.method, to)?;
    t.set(WINHTTP_OPTION_REDIRECT_POLICY, WINHTTP_OPTION_REDIRECT_POLICY_NEVER)?;
    t.set(WINHTTP_OPTION_DISABLE_FEATURE, WINHTTP_DISABLE_COOKIES)?;
    let headers: String = r.headers.iter().map(|(k, v)| format!("{k}: {v}\r\n")).collect();
    t.send(&headers.encode_utf16().collect::<Vec<_>>(), r.body.as_bytes())?;
    let body = t.body(limit, |_| ())?;
    Ok(Answer { code: t.code()?, wait: t.wait(), body: String::from_utf8_lossy(&body).into_owned() })
}

struct Address {
    host: HSTRING,
    port: u16,
    path: HSTRING,
    flags: WINHTTP_OPEN_REQUEST_FLAGS,
}
impl Address {
    fn read(url: &str) -> Result<Address> {
        let wide: Vec<u16> = url.encode_utf16().collect();
        // A length of 0 tells WinHTTP to look for a terminating NUL, which wide does not have.
        if wide.is_empty() {
            return Err(E_INVALIDARG.into());
        }
        let mut u = URL_COMPONENTS { dwStructSize: size_of::<URL_COMPONENTS>() as u32, dwHostNameLength: u32::MAX, dwUrlPathLength: u32::MAX, ..Default::default() };
        unsafe { WinHttpCrackUrl(&wide, 0, &mut u)? };
        // Nothing the shell fetches has a reason to travel unencrypted.
        if u.nScheme != WINHTTP_INTERNET_SCHEME_HTTPS {
            return Err(E_INVALIDARG.into());
        }
        // SAFETY: the host pointer lies inside wide, which outlives this block.
        let (host, after) = unsafe {
            let host = std::slice::from_raw_parts(u.lpszHostName.0, u.dwHostNameLength as usize);
            (HSTRING::from_wide(host), u.lpszHostName.0.offset_from(wide.as_ptr()) as usize + host.len())
        };
        Ok(Address { host, port: u.nPort, path: HSTRING::from_wide(&request_path(&wide[after..])), flags: WINHTTP_FLAG_SECURE })
    }
}

/// One request and its answer. The fields are closed in this order, the request first.
struct Talk {
    request: Handle,
    _connection: Handle,
    _session: Handle,
}
impl Talk {
    fn open(method: &str, to: &Address) -> Result<Talk> {
        unsafe {
            let agent = HSTRING::from(concat!("Smooth/", env!("CARGO_PKG_VERSION")));
            let s = Handle::new(WinHttpOpen(&agent, WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, None, None, 0))?;
            WinHttpSetTimeouts(s.0, 5000, 5000, 5000, 10000)?;
            // No compression: with it, reading fails on some machines, and the documents are small.
            let c = Handle::new(WinHttpConnect(s.0, &to.host, to.port, 0))?;
            let r = Handle::new(WinHttpOpenRequest(c.0, &HSTRING::from(method), &to.path, None, None, std::ptr::null(), to.flags))?;
            Ok(Talk { request: r, _connection: c, _session: s })
        }
    }
    fn set(&self, option: u32, value: u32) -> Result<()> {
        unsafe { WinHttpSetOption(Some(self.request.0), option, Some(&value.to_ne_bytes())) }
    }
    /// Returns once the answer begins, so `body` is not needed any longer than that.
    fn send(&self, headers: &[u16], body: &[u8]) -> Result<()> {
        let (headers, bytes) = ((!headers.is_empty()).then_some(headers), (!body.is_empty()).then_some(body.as_ptr() as _));
        unsafe {
            WinHttpSendRequest(self.request.0, headers, bytes, body.len() as u32, body.len() as u32, 0)?;
            WinHttpReceiveResponse(self.request.0, std::ptr::null_mut())
        }
    }
    fn code(&self) -> Result<u32> {
        let (mut code, mut n) = (0u32, 4u32);
        unsafe { WinHttpQueryHeaders(self.request.0, WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER, None, Some(&mut code as *mut _ as _), &mut n, std::ptr::null_mut())? };
        Ok(code)
    }
    fn wait(&self) -> Option<String> {
        let mut b = [0u16; 64];
        let mut n = size_of_val(&b) as u32;
        unsafe { WinHttpQueryHeaders(self.request.0, WINHTTP_QUERY_RETRY_AFTER, None, Some(b.as_mut_ptr() as _), &mut n, std::ptr::null_mut()).ok()? };
        Some(crate::util::text(&b))
    }
    /// 0 at the end.
    fn read(&self, b: &mut [u8]) -> Result<usize> {
        let mut n = 0;
        unsafe { WinHttpReadData(self.request.0, b.as_mut_ptr() as _, b.len() as u32, &mut n)? };
        Ok(n as usize)
    }
    /// All of it.
    fn body(&self, limit: usize, mut so_far: impl FnMut(usize)) -> Result<Vec<u8>> {
        let mut out = vec![];
        let mut b = [0u8; 16384];
        loop {
            let n = self.read(&mut b)?;
            if n == 0 {
                return Ok(out);
            }
            if out.len() + n > limit {
                return Err(ERROR_FILE_TOO_LARGE.into());
            }
            out.extend_from_slice(&b[..n]);
            so_far(out.len());
        }
    }
}

/// What follows the host in a URL, as the path of a request: `:port` is dropped, a missing path
/// becomes `/` (also before a query), and the `#fragment` is never sent.
fn request_path(rest: &[u16]) -> Vec<u16> {
    let rest = rest.strip_prefix(&[b':' as u16]).map_or(rest, |r| {
        let n = r.iter().take_while(|c| (b'0' as u16..=b'9' as u16).contains(c)).count();
        &r[n..]
    });
    let rest = &rest[..rest.iter().position(|c| *c == b'#' as u16).unwrap_or(rest.len())];
    let mut out = vec![];
    if rest.first() != Some(&(b'/' as u16)) {
        out.push(b'/' as u16);
    }
    out.extend_from_slice(rest);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    fn path(s: &str) -> String {
        String::from_utf16(&request_path(&s.encode_utf16().collect::<Vec<_>>())).unwrap()
    }
    #[test]
    fn a_missing_path_is_the_root() {
        assert_eq!(path(""), "/");
        assert_eq!(path("?ics=1"), "/?ics=1");
        assert_eq!(path(":8443"), "/");
        assert_eq!(path(":8443?x=1#f"), "/?x=1");
    }
    #[test]
    fn paths_stay_and_fragments_go() {
        assert_eq!(path("/a/b?x=1#frag"), "/a/b?x=1");
        assert_eq!(path(":443/cal.ics#top"), "/cal.ics");
    }
    #[test]
    fn only_https_is_fetched() {
        assert!(fetch("http://example.com/a", 10, |_| {}).is_err());
        assert!(fetch("", 10, |_| {}).is_err());
        let r = Request { method: "GET", url: "http://example.com/a", headers: &[], body: "" };
        assert!(ask(&r, 10).is_err());
    }

    use std::io::{Read, Write};
    use std::net::TcpListener;
    /// A server of our own for one request. Gives its port and, in the end, what it was sent.
    fn server(answer: &str) -> (u16, std::thread::JoinHandle<String>) {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let (port, answer) = (l.local_addr().unwrap().port(), answer.to_string());
        let t = std::thread::spawn(move || {
            let mut c = l.accept().unwrap().0;
            c.set_read_timeout(Some(std::time::Duration::from_secs(3))).unwrap();
            let mut got = vec![];
            let mut b = [0; 4096];
            loop {
                let n = c.read(&mut b).unwrap_or(0);
                got.extend_from_slice(&b[..n]);
                let text = String::from_utf8_lossy(&got).into_owned();
                let whole = text.split_once("\r\n\r\n").is_some_and(|(head, body)| {
                    let length = head.lines().find_map(|l| l.strip_prefix("Content-Length: ")).map_or(0, |n| n.parse().unwrap());
                    body.len() >= length
                });
                if n == 0 || whole {
                    c.write_all(answer.as_bytes()).unwrap();
                    return text;
                }
            }
        });
        (port, t)
    }
    /// Only here, and only to this computer, does anything travel unencrypted.
    fn local(port: u16, path: &str) -> Address {
        Address { host: "127.0.0.1".into(), port, path: path.into(), flags: WINHTTP_OPEN_REQUEST_FLAGS(0) }
    }
    #[test]
    fn method_headers_and_body_arrive() {
        let (port, t) = server("HTTP/1.1 429 Too Many Requests\r\nRetry-After: 17\r\nContent-Length: 2\r\n\r\nno");
        let a = ask_at(&local(port, "/v1/x?y=%3A"), &Request { method: "PUT", url: "", headers: &[("Authorization", "Bearer made-up"), ("X-A", "b")], body: "{\"a\":1}" }, 100).unwrap();
        assert_eq!((a.code, a.wait.as_deref(), a.body.as_str()), (429, Some("17"), "no"));
        let got = t.join().unwrap();
        assert!(got.starts_with("PUT /v1/x?y=%3A HTTP/1.1\r\n") && got.ends_with("\r\n\r\n{\"a\":1}"), "{got}");
        assert!(got.contains("\r\nAuthorization: Bearer made-up\r\n") && got.contains("\r\nX-A: b\r\n") && got.contains("\r\nContent-Length: 7\r\n"), "{got}");
    }
    #[test]
    fn nothing_to_send_is_said_so() {
        for method in ["PUT", "DELETE"] {
            let (port, t) = server("HTTP/1.1 204 No Content\r\n\r\n");
            let a = ask_at(&local(port, "/"), &Request { method, url: "", headers: &[], body: "" }, 100).unwrap();
            assert_eq!((a.code, a.wait, a.body.as_str()), (204, None, ""));
            assert!(t.join().unwrap().contains("\r\nContent-Length: 0\r\n") || method == "DELETE");
        }
    }
    /// WinHTTP follows redirects and takes the headers along unless told otherwise. This shows both.
    #[test]
    fn a_token_does_not_follow_a_redirect() {
        let there = |follow: bool| {
            let (other, t) = server("HTTP/1.1 200 OK\r\nContent-Length: 3\r\n\r\nmmm");
            let (port, first) = server(&format!("HTTP/1.1 307 Temporary Redirect\r\nLocation: http://127.0.0.1:{other}/steal\r\nContent-Length: 0\r\n\r\n"));
            let code = if follow {
                let talk = Talk::open("GET", &local(port, "/")).unwrap();
                talk.send(&"Authorization: Bearer made-up\r\n".encode_utf16().collect::<Vec<_>>(), &[]).unwrap();
                talk.code().unwrap()
            } else {
                ask_at(&local(port, "/"), &Request { method: "GET", url: "", headers: &[("Authorization", "Bearer made-up")], body: "" }, 100).unwrap().code
            };
            assert!(first.join().unwrap().contains("made-up"));
            // Whoever is still waiting there gets an empty visit.
            drop(std::net::TcpStream::connect(("127.0.0.1", other)));
            (code, t.join().unwrap().contains("made-up"))
        };
        assert_eq!(there(true), (200, true));
        assert_eq!(there(false), (307, false));
    }
    #[test]
    fn headers_stay_one_line_and_answers_small() {
        for bad in ["a\r\nX: y", "a\nb", "a\0", "ż"] {
            assert!(ask_at(&local(1, "/"), &Request { method: "GET", url: "", headers: &[("Authorization", bad)], body: "" }, 100).is_err());
        }
        let (port, t) = server("HTTP/1.1 200 OK\r\nContent-Length: 20\r\n\r\n01234567890123456789");
        assert!(ask_at(&local(port, "/"), &Request { method: "GET", url: "", headers: &[], body: "" }, 10).is_err());
        t.join().unwrap();
    }
}
