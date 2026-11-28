use std::{
    ffi::CString,
    io,
    os::{
        fd::{AsFd, AsRawFd, BorrowedFd, FromRawFd, OwnedFd},
        unix::ffi::OsStrExt,
    },
    path::{Path, PathBuf},
};

const MAX_PACKET_SIZE: usize = 64 * 1024;

fn socket() -> io::Result<OwnedFd> {
    // SAFETY: socket não recebe ponteiros; o OwnedFd assume um descritor novo e válido.
    let fd = unsafe {
        libc::socket(
            libc::AF_UNIX,
            libc::SOCK_SEQPACKET | libc::SOCK_CLOEXEC | libc::SOCK_NONBLOCK,
            0,
        )
    };
    if fd < 0 {
        Err(io::Error::last_os_error())
    } else {
        // SAFETY: fd foi criado acima e ainda não possui outro dono.
        Ok(unsafe { OwnedFd::from_raw_fd(fd) })
    }
}

fn address(path: &Path) -> io::Result<(libc::sockaddr_un, libc::socklen_t)> {
    let bytes = path.as_os_str().as_bytes();
    if bytes.len() >= 108 {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "caminho do socket Unix excede 107 bytes",
        ));
    }
    let mut address: libc::sockaddr_un = {
        // SAFETY: sockaddr_un é uma estrutura POD e todos os bytes serão inicializados.
        unsafe { std::mem::zeroed() }
    };
    address.sun_family = libc::AF_UNIX as libc::sa_family_t;
    for (target, source) in address.sun_path.iter_mut().zip(bytes) {
        *target = *source as libc::c_char;
    }
    let length = std::mem::size_of_val(&address.sun_family) + bytes.len() + 1;
    Ok((address, length as libc::socklen_t))
}

fn c_path(path: &Path) -> io::Result<CString> {
    CString::new(path.as_os_str().as_bytes())
        .map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "caminho contém NUL"))
}

pub struct SeqpacketListener {
    fd: OwnedFd,
    path: PathBuf,
}

impl SeqpacketListener {
    pub fn bind(path: impl AsRef<Path>) -> io::Result<Self> {
        let path = path.as_ref();
        if path.exists() {
            return Err(io::Error::new(
                io::ErrorKind::AddrInUse,
                format!("socket já existe: {}", path.display()),
            ));
        }
        let fd = socket()?;
        let (address, length) = address(path)?;
        // SAFETY: address e length apontam para uma sockaddr_un inicializada e válida.
        if unsafe {
            libc::bind(
                fd.as_raw_fd(),
                (&address as *const libc::sockaddr_un).cast(),
                length,
            )
        } < 0
        {
            return Err(io::Error::last_os_error());
        }
        let c_path = c_path(path)?;
        // SAFETY: c_path é NUL-terminado e permanece vivo durante a chamada.
        if unsafe { libc::chmod(c_path.as_ptr(), 0o600) } < 0 {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: fd é um socket válido; backlog fixo não requer ponteiros.
        if unsafe { libc::listen(fd.as_raw_fd(), 16) } < 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(Self {
            fd,
            path: path.to_path_buf(),
        })
    }

    pub fn accept(&self) -> io::Result<Seqpacket> {
        // SAFETY: accept4 retorna um descritor novo; flags preservam isolamento do processo.
        let fd = unsafe {
            libc::accept4(
                self.fd.as_raw_fd(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                libc::SOCK_CLOEXEC | libc::SOCK_NONBLOCK,
            )
        };
        if fd < 0 {
            Err(io::Error::last_os_error())
        } else {
            Ok(Seqpacket {
                // SAFETY: fd foi retornado por accept4 e possui um único dono.
                fd: unsafe { OwnedFd::from_raw_fd(fd) },
            })
        }
    }
}

impl AsFd for SeqpacketListener {
    fn as_fd(&self) -> BorrowedFd<'_> {
        self.fd.as_fd()
    }
}

impl Drop for SeqpacketListener {
    fn drop(&mut self) {
        if let Err(error) = std::fs::remove_file(&self.path) {
            if error.kind() != io::ErrorKind::NotFound {
                tracing::warn!(%error, path = %self.path.display(), "falha ao remover socket IPC");
            }
        }
    }
}

pub struct Seqpacket {
    fd: OwnedFd,
}

impl Seqpacket {
    pub fn connect(path: impl AsRef<Path>) -> io::Result<Self> {
        let fd = socket()?;
        let (address, length) = address(path.as_ref())?;
        // SAFETY: address e length apontam para uma sockaddr_un inicializada e válida.
        if unsafe {
            libc::connect(
                fd.as_raw_fd(),
                (&address as *const libc::sockaddr_un).cast(),
                length,
            )
        } < 0
        {
            return Err(io::Error::last_os_error());
        }
        Ok(Self { fd })
    }

    pub fn send(&self, packet: &[u8]) -> io::Result<()> {
        // SAFETY: packet aponta para packet.len() bytes válidos durante a chamada.
        let written = unsafe {
            libc::send(
                self.fd.as_raw_fd(),
                packet.as_ptr().cast(),
                packet.len(),
                libc::MSG_NOSIGNAL,
            )
        };
        if written < 0 {
            Err(io::Error::last_os_error())
        } else if written as usize != packet.len() {
            Err(io::Error::new(
                io::ErrorKind::WriteZero,
                "pacote SOCK_SEQPACKET parcial",
            ))
        } else {
            Ok(())
        }
    }

    pub fn recv(&self) -> io::Result<Option<Vec<u8>>> {
        let mut packet = vec![0_u8; MAX_PACKET_SIZE];
        // SAFETY: packet aponta para uma área gravável do tamanho informado.
        let read = unsafe {
            libc::recv(
                self.fd.as_raw_fd(),
                packet.as_mut_ptr().cast(),
                packet.len(),
                0,
            )
        };
        match read.cmp(&0) {
            std::cmp::Ordering::Less => Err(io::Error::last_os_error()),
            std::cmp::Ordering::Equal => Ok(None),
            std::cmp::Ordering::Greater => {
                packet.truncate(read as usize);
                Ok(Some(packet))
            }
        }
    }
}

impl AsFd for Seqpacket {
    fn as_fd(&self) -> BorrowedFd<'_> {
        self.fd.as_fd()
    }
}
