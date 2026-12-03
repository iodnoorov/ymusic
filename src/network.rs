use socket2::{Domain, Protocol, Socket, Type};
use std::ffi::CStr;
use std::io;
use std::net::{SocketAddr, TcpStream};
use std::time::Duration;

/// Interfaces with an IP address that can be selected in settings.
pub fn interfaces() -> Vec<String> {
    let mut list = std::ptr::null_mut();
    // SAFETY: getifaddrs writes a linked-list pointer to the supplied storage.
    if unsafe { libc::getifaddrs(&mut list) } != 0 {
        return Vec::new();
    }
    let mut names = Vec::new();
    let mut next = list;
    // SAFETY: the successful call owns a null-terminated list until freeifaddrs.
    unsafe {
        while let Some(entry) = next.as_ref() {
            next = entry.ifa_next;
            let flags = entry.ifa_flags as libc::c_int;
            if flags & libc::IFF_UP == 0 || flags & libc::IFF_LOOPBACK != 0 {
                continue;
            }
            if let Some(addr) = entry.ifa_addr.as_ref()
                && matches!(i32::from(addr.sa_family), libc::AF_INET | libc::AF_INET6)
                && let Ok(name) = CStr::from_ptr(entry.ifa_name).to_str()
            {
                names.push(name.to_owned());
            }
        }
        libc::freeifaddrs(list);
    }
    names.sort_unstable();
    names.dedup();
    names
}

pub fn connect(
    addr: SocketAddr,
    interface: Option<&str>,
    timeout: Duration,
) -> io::Result<TcpStream> {
    let Some(interface) = interface else {
        return TcpStream::connect_timeout(&addr, timeout);
    };
    let socket = Socket::new(Domain::for_address(addr), Type::STREAM, Some(Protocol::TCP))?;
    #[cfg(target_os = "linux")]
    socket.bind_device(Some(interface.as_bytes()))?;
    #[cfg(target_os = "macos")]
    {
        let name = std::ffi::CString::new(interface)?;
        // SAFETY: name points to a valid NUL-terminated interface name.
        let index = unsafe { libc::if_nametoindex(name.as_ptr()) };
        let index = std::num::NonZeroU32::new(index).ok_or_else(io::Error::last_os_error)?;
        if addr.is_ipv4() {
            socket.bind_device_by_index_v4(Some(index))?;
        } else {
            socket.bind_device_by_index_v6(Some(index))?;
        }
    }
    socket.connect_timeout(&addr.into(), timeout)?;
    socket.set_nonblocking(false)?;
    Ok(socket.into())
}
