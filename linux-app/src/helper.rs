//! Elevated `--helper-scan` worker: scan as root, write an unlinked snapshot, pass the FD.

use scanner_core::ffi::{
    scanner_free, scanner_poll_progress, scanner_start, scanner_write_snapshot_fd, ScanConfig,
};
use scanner_core::ScanProgress;
use std::ffi::CString;
use std::os::unix::io::{AsRawFd, IntoRawFd};
use std::os::unix::net::{UnixListener, UnixStream};

pub fn run(args: &[String]) {
    let mut socket = None;
    let mut paths = Vec::new();
    let mut i = 1;
    while i < args.len() {
        match args[i].as_str() {
            "--helper-scan" => i += 1,
            "--socket" if i + 1 < args.len() => {
                socket = Some(args[i + 1].clone());
                i += 2;
            }
            other if !other.starts_with('-') => {
                paths.push(other.to_string());
                i += 1;
            }
            _ => i += 1,
        }
    }
    if paths.is_empty() {
        paths.push("/".into());
    }
    let c_paths: Vec<CString> = paths.iter().filter_map(|p| CString::new(p.as_str()).ok()).collect();
    let ptrs: Vec<*const std::os::raw::c_char> = c_paths.iter().map(|c| c.as_ptr()).collect();
    let cfg = ScanConfig {
        target_paths: ptrs.as_ptr(),
        target_count: ptrs.len(),
        exclude_paths: std::ptr::null(),
        exclude_count: 0,
        thread_count: 0,
    };
    unsafe {
        let h = scanner_start(&cfg);
        if h.is_null() {
            return;
        }
        loop {
            let mut p = ScanProgress::default();
            scanner_poll_progress(h, &mut p);
            if p.state >= 2 {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        if let Some(sock) = socket {
            if let Some(fd) = snapshot_fd(h) {
                let _ = send_fd(&sock, fd);
                libc::close(fd);
            }
        }
        scanner_free(h);
    }
}

fn snapshot_fd(handle: *mut scanner_core::ffi::ScanHandle) -> Option<i32> {
    #[cfg(target_os = "linux")]
    {
        let name = CString::new("diamonddisk").ok()?;
        let fd = unsafe { libc::memfd_create(name.as_ptr(), libc::MFD_CLOEXEC) };
        if fd >= 0 && unsafe { scanner_write_snapshot_fd(handle, fd) } {
            return Some(fd);
        }
        if fd >= 0 {
            unsafe { libc::close(fd) };
        }
    }
    let path = format!("/tmp/diamonddisk-snap-{}.bin", std::process::id());
    let f = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(true)
        .open(&path)
        .ok()?;
    let _ = std::fs::remove_file(&path);
    let fd = f.into_raw_fd();
    if unsafe { scanner_write_snapshot_fd(handle, fd) } {
        Some(fd)
    } else {
        unsafe { libc::close(fd) };
        None
    }
}

fn send_fd(sock_path: &str, fd: i32) -> std::io::Result<()> {
    let stream = UnixStream::connect(sock_path)?;
    send_fd_raw(stream.as_raw_fd(), fd)
}

pub fn recv_admin_snapshot(sock_path: &str, timeout: std::time::Duration) -> Option<i32> {
    let listener = UnixListener::bind(sock_path).ok()?;
    listener.set_nonblocking(true).ok()?;
    let start = std::time::Instant::now();
    loop {
        match listener.accept() {
            Ok((stream, _)) => return recv_fd_raw(stream.as_raw_fd()),
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                if start.elapsed() > timeout {
                    return None;
                }
                std::thread::sleep(std::time::Duration::from_millis(50));
            }
            Err(_) => return None,
        }
    }
}

fn send_fd_raw(sock: i32, fd: i32) -> std::io::Result<()> {
    unsafe {
        let mut byte = [0u8; 1];
        let mut iov = libc::iovec {
            iov_base: byte.as_mut_ptr() as *mut _,
            iov_len: 1,
        };
        let mut cmsg_buf = [0u8; 64];
        let mut msg: libc::msghdr = std::mem::zeroed();
        msg.msg_iov = &mut iov;
        msg.msg_iovlen = 1;
        msg.msg_control = cmsg_buf.as_mut_ptr() as *mut _;
        msg.msg_controllen = libc::CMSG_SPACE(std::mem::size_of::<i32>() as _) as _;
        let cmsg = libc::CMSG_FIRSTHDR(&msg);
        if cmsg.is_null() {
            return Err(std::io::Error::other("cmsg"));
        }
        (*cmsg).cmsg_level = libc::SOL_SOCKET;
        (*cmsg).cmsg_type = libc::SCM_RIGHTS;
        (*cmsg).cmsg_len = libc::CMSG_LEN(std::mem::size_of::<i32>() as _) as _;
        std::ptr::write(libc::CMSG_DATA(cmsg) as *mut i32, fd);
        if libc::sendmsg(sock, &msg, 0) < 0 {
            return Err(std::io::Error::last_os_error());
        }
    }
    Ok(())
}

fn recv_fd_raw(sock: i32) -> Option<i32> {
    unsafe {
        let mut byte = [0u8; 1];
        let mut iov = libc::iovec {
            iov_base: byte.as_mut_ptr() as *mut _,
            iov_len: 1,
        };
        let mut cmsg_buf = [0u8; 64];
        let mut msg: libc::msghdr = std::mem::zeroed();
        msg.msg_iov = &mut iov;
        msg.msg_iovlen = 1;
        msg.msg_control = cmsg_buf.as_mut_ptr() as *mut _;
        msg.msg_controllen = cmsg_buf.len() as _;
        if libc::recvmsg(sock, &mut msg, 0) < 0 {
            return None;
        }
        let cmsg = libc::CMSG_FIRSTHDR(&msg);
        if cmsg.is_null() || (*cmsg).cmsg_type != libc::SCM_RIGHTS {
            return None;
        }
        Some(std::ptr::read(libc::CMSG_DATA(cmsg) as *const i32))
    }
}
