//! Public HTTPS only. No LCU credentials, cookies or certificate exceptions.
use super::Result;
use std::ffi::c_void;
use std::ptr::{null, null_mut};
use std::time::{Duration, Instant};
use windows_sys::Win32::Networking::WinHttp::*;

struct Handle(*mut c_void);
impl Handle {
    fn new(raw: *mut c_void) -> Result<Self> {
        if raw.is_null() {
            Err("network")
        } else {
            Ok(Self(raw))
        }
    }
}
impl Drop for Handle {
    fn drop(&mut self) {
        unsafe {
            WinHttpCloseHandle(self.0);
        }
    }
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}

fn server(s: &str) -> Result<(&str, u16)> {
    let (host, port) = match s.split_once(':') {
        Some((host, port)) => (host, port.parse::<u16>().map_err(|_| "config")?),
        None => (s, 443),
    };
    if host.is_empty()
        || port == 0
        || !host
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b".-".contains(&c))
    {
        return Err("config");
    }
    Ok((host, port))
}

pub(super) fn get(url: &str, proxy: &str, limit: usize) -> Result<Vec<u8>> {
    let (authority, path) = url
        .strip_prefix("https://")
        .and_then(|u| u.split_once('/'))
        .ok_or("config")?;
    let (host, port) = server(authority)?;
    if path
        .chars()
        .any(|c| c.is_control() || matches!(c, '\\' | '?' | '#'))
    {
        return Err("config");
    }
    let proxy = if proxy.is_empty() {
        None
    } else {
        let value = proxy.strip_prefix("http://").ok_or("config")?;
        server(value)?;
        Some(wide(value))
    };
    let mode = if proxy.is_some() {
        WINHTTP_ACCESS_TYPE_NAMED_PROXY
    } else {
        WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY
    };
    let start = Instant::now();
    unsafe {
        let session = Handle::new(WinHttpOpen(
            wide("HexLoom").as_ptr(),
            mode,
            proxy.as_ref().map_or(null(), |p| p.as_ptr()),
            null(),
            0,
        ))?;
        if WinHttpSetTimeouts(session.0, 5000, 5000, 8000, 15000) == 0 {
            return Err("network");
        }
        let conn = Handle::new(WinHttpConnect(session.0, wide(host).as_ptr(), port, 0))?;
        let req = Handle::new(WinHttpOpenRequest(
            conn.0,
            null(),
            wide(&format!("/{path}")).as_ptr(),
            null(),
            null(),
            null(),
            WINHTTP_FLAG_SECURE,
        ))?;
        let disabled = WINHTTP_DISABLE_AUTHENTICATION | WINHTTP_DISABLE_COOKIES;
        if WinHttpSetOption(
            req.0,
            WINHTTP_OPTION_DISABLE_FEATURE,
            (&disabled as *const u32).cast(),
            4,
        ) == 0
            || WinHttpSendRequest(req.0, null(), 0, null(), 0, 0, 0) == 0
            || WinHttpReceiveResponse(req.0, null_mut()) == 0
        {
            return Err("network");
        }
        let mut status = 0u32;
        if WinHttpQueryHeaders(
            req.0,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            null(),
            (&mut status as *mut u32).cast(),
            &mut 4,
            null_mut(),
        ) == 0
            || status != 200
        {
            return Err("network");
        }
        let mut bytes = Vec::new();
        let mut buffer = [0u8; 16384];
        loop {
            let mut n = 0;
            if start.elapsed() > Duration::from_secs(90)
                || WinHttpReadData(
                    req.0,
                    buffer.as_mut_ptr().cast(),
                    buffer.len() as u32,
                    &mut n,
                ) == 0
            {
                return Err("network");
            }
            if n == 0 {
                return Ok(bytes);
            }
            if bytes.len() + n as usize > limit {
                return Err("invalid");
            }
            bytes.extend_from_slice(&buffer[..n as usize]);
        }
    }
}
