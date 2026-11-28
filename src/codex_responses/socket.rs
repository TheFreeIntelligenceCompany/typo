//! Synchronous, cancellable WebSocket transport for the Codex Responses API.
mod proxy;
use crate::{Error, provider::Cancellation};
use rustls::{ClientConfig, ClientConnection, RootCertStore, StreamOwned, pki_types::ServerName};
use std::{
    io::{self, Read, Write},
    net::{Shutdown, TcpStream, ToSocketAddrs},
    sync::{Arc, OnceLock, mpsc},
    time::{Duration, Instant},
};
use tungstenite::{
    Message, WebSocket,
    client::IntoClientRequest,
    http::{HeaderName, HeaderValue},
};

const POLL: Duration = Duration::from_millis(50);

#[derive(Clone)]
struct Operation {
    deadline: Instant,
    cancel: Cancellation,
}

impl Operation {
    fn new(timeout: Duration, cancel: &Cancellation) -> Result<Self, Error> {
        Ok(Self {
            deadline: Instant::now()
                .checked_add(timeout)
                .ok_or("WebSocket timeout is too long")?,
            cancel: cancel.clone(),
        })
    }
    fn remaining(&self) -> io::Result<Duration> {
        if self.cancel.aborted() {
            return Err(io::Error::new(
                io::ErrorKind::ConnectionAborted,
                "WebSocket operation aborted",
            ));
        }
        self.deadline
            .checked_duration_since(Instant::now())
            .filter(|d| !d.is_zero())
            .ok_or_else(|| io::Error::new(io::ErrorKind::TimedOut, "WebSocket operation timed out"))
    }
}

enum Probe {
    Data,
    Empty,
    Closed,
}

enum Wire {
    Tcp(TcpStream),
    #[cfg(all(unix, test))]
    Local(std::os::unix::net::UnixStream),
}

fn classify_probe(result: io::Result<usize>) -> io::Result<Probe> {
    match result {
        Ok(0) => Ok(Probe::Closed),
        Ok(_) => Ok(Probe::Data),
        Err(error) if error.kind() == io::ErrorKind::WouldBlock => Ok(Probe::Empty),
        Err(error) => Err(error),
    }
}

impl Wire {
    fn probe(&self) -> io::Result<Probe> {
        match self {
            Self::Tcp(socket) => {
                socket.set_nonblocking(true)?;
                let mut byte = [0; 1];
                let result = classify_probe(socket.peek(&mut byte));
                socket.set_nonblocking(false)?;
                result
            }
            #[cfg(all(unix, test))]
            Self::Local(_) => Ok(Probe::Empty),
        }
    }
    fn nonblocking(&self, enabled: bool) -> io::Result<()> {
        match self {
            Self::Tcp(socket) => socket.set_nonblocking(enabled),
            #[cfg(all(unix, test))]
            Self::Local(socket) => socket.set_nonblocking(enabled),
        }
    }
}
trait ReadWrite: Read + Write {}
impl<T: Read + Write> ReadWrite for T {}
impl Wire {
    fn io(&mut self) -> &mut dyn ReadWrite {
        match self {
            Self::Tcp(s) => s,
            #[cfg(all(unix, test))]
            Self::Local(s) => s,
        }
    }
    fn shutdown(&self) -> io::Result<()> {
        match self {
            Self::Tcp(s) => s.shutdown(Shutdown::Both),
            #[cfg(all(unix, test))]
            Self::Local(s) => s.shutdown(Shutdown::Both),
        }
    }
}
struct TimedTcp {
    socket: Wire,
    operation: Operation,
}

impl TimedTcp {
    fn connect(host: String, port: u16, operation: Operation) -> Result<Self, Error> {
        operation.remaining()?;
        let (sender, receiver) = mpsc::channel();
        let connecting = operation.clone();
        std::thread::Builder::new()
            .name("websocket-connect".into())
            .spawn(move || {
                let attempt = || -> io::Result<TcpStream> {
                    let addresses: Vec<_> = (host.as_str(), port).to_socket_addrs()?.collect();
                    let mut last =
                        io::Error::new(io::ErrorKind::NotFound, "WebSocket host has no addresses");
                    for (i, address) in addresses.iter().enumerate() {
                        let left = connecting.remaining()?;
                        let timeout = left
                            .div_f64((addresses.len() - i) as f64)
                            .max(Duration::from_micros(1));
                        match TcpStream::connect_timeout(address, timeout) {
                            Ok(s) => return Ok(s),
                            Err(e) => last = e,
                        }
                    }
                    Err(last)
                };
                let _ = sender.send(attempt());
            })?;
        let socket = loop {
            match receiver.recv_timeout(operation.remaining()?.min(POLL)) {
                Ok(result) => break result?,
                Err(mpsc::RecvTimeoutError::Timeout) => continue,
                Err(mpsc::RecvTimeoutError::Disconnected) => {
                    return Err("WebSocket connection worker exited".into());
                }
            }
        };
        socket.set_nodelay(true)?;
        socket.set_read_timeout(Some(POLL))?;
        socket.set_write_timeout(Some(POLL))?;
        Ok(Self {
            socket: Wire::Tcp(socket),
            operation,
        })
    }
    fn io<T>(
        &mut self,
        mut action: impl FnMut(&mut dyn ReadWrite) -> io::Result<T>,
    ) -> io::Result<T> {
        loop {
            self.operation.remaining()?;
            match action(self.socket.io()) {
                Err(e)
                    if matches!(
                        e.kind(),
                        io::ErrorKind::WouldBlock
                            | io::ErrorKind::TimedOut
                            | io::ErrorKind::Interrupted
                    ) =>
                {
                    continue;
                }
                result => return result,
            }
        }
    }
}

impl Read for TimedTcp {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        self.io(|s| s.read(out))
    }
}
impl Write for TimedTcp {
    fn write(&mut self, data: &[u8]) -> io::Result<usize> {
        self.io(|s| s.write(data))
    }
    fn flush(&mut self) -> io::Result<()> {
        self.io(|s| s.flush())
    }
}

enum Transport {
    Plain(TimedTcp),
    Tls(Box<StreamOwned<ClientConnection, Transport>>),
}
impl Transport {
    fn secure(self, config: Arc<ClientConfig>, name: ServerName<'static>) -> Result<Self, Error> {
        let conn = ClientConnection::new(config, name)?;
        Ok(Self::Tls(Box::new(StreamOwned::new(conn, self))))
    }
    fn tcp(&mut self) -> &mut TimedTcp {
        match self {
            Self::Plain(t) => t,
            Self::Tls(t) => t.sock.tcp(),
        }
    }
}
impl Read for Transport {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        match self {
            Self::Plain(t) => t.read(out),
            Self::Tls(t) => t.read(out),
        }
    }
}
impl Write for Transport {
    fn write(&mut self, data: &[u8]) -> io::Result<usize> {
        match self {
            Self::Plain(t) => t.write(data),
            Self::Tls(t) => t.write(data),
        }
    }
    fn flush(&mut self) -> io::Result<()> {
        match self {
            Self::Plain(t) => t.flush(),
            Self::Tls(t) => t.flush(),
        }
    }
}

fn tls_config() -> Result<Arc<ClientConfig>, Error> {
    static TLS: OnceLock<Arc<ClientConfig>> = OnceLock::new();
    if let Some(config) = TLS.get() {
        return Ok(Arc::clone(config));
    }
    let mut roots = RootCertStore::empty();
    roots.add_parsable_certificates(rustls_native_certs::load_native_certs().certs);
    if roots.is_empty() {
        return Err("No trusted root certificates are available for WebSocket TLS".into());
    }
    let config =
        ClientConfig::builder_with_provider(Arc::new(rustls::crypto::ring::default_provider()))
            .with_safe_default_protocol_versions()?
            .with_root_certificates(roots)
            .with_no_client_auth();
    Ok(Arc::clone(TLS.get_or_init(|| Arc::new(config))))
}

pub(super) struct Socket {
    ws: WebSocket<Transport>,
    timeout: Duration,
}

impl Socket {
    #[cfg(all(unix, test))]
    pub(super) fn from_upgraded(stream: std::os::unix::net::UnixStream) -> Result<Self, Error> {
        stream.set_read_timeout(Some(POLL))?;
        stream.set_write_timeout(Some(POLL))?;
        let timeout = Duration::from_secs(15);
        let operation = Operation::new(timeout, &Cancellation::default())?;
        let ws = WebSocket::from_raw_socket(
            Transport::Plain(TimedTcp {
                socket: Wire::Local(stream),
                operation,
            }),
            tungstenite::protocol::Role::Client,
            None,
        );
        Ok(Self { ws, timeout })
    }
    pub(super) fn connect(
        url: &str,
        headers: &[(String, String)],
        timeout: Duration,
        cancel: &Cancellation,
    ) -> Result<Self, Error> {
        let operation = Operation::new(timeout, cancel)?;
        operation.remaining()?;
        let target = url::Url::parse(url)?;
        if !matches!(target.scheme(), "ws" | "wss")
            || !target.username().is_empty()
            || target.password().is_some()
            || target.fragment().is_some()
        {
            return Err("Invalid WebSocket endpoint".into());
        }
        let host = target.host().ok_or("Missing WebSocket hostname")?;
        let host = match host {
            url::Host::Domain(name) => name.to_owned(),
            url::Host::Ipv4(ip) => ip.to_string(),
            url::Host::Ipv6(ip) => ip.to_string(),
        };
        let port = target
            .port_or_known_default()
            .ok_or("Missing WebSocket port")?;
        let request = Self::request(url, headers)?;
        let proxy = proxy::resolve(&host, port, target.scheme() == "wss", |name| {
            crate::process_env::var(name).and_then(|v| v.into_string().ok())
        })?;
        let transport = if let Some(proxy) = proxy {
            let address = proxy
                .host_str()
                .ok_or("Missing WebSocket proxy hostname")?
                .trim_start_matches('[')
                .trim_end_matches(']')
                .to_owned();
            let proxy_port = proxy
                .port_or_known_default()
                .ok_or("Missing WebSocket proxy port")?;
            let mut stream =
                Transport::Plain(TimedTcp::connect(address.clone(), proxy_port, operation)?);
            if proxy.scheme() == "https" {
                stream = stream.secure(tls_config()?, ServerName::try_from(address)?)?;
            }
            proxy::tunnel(&mut stream, &proxy, &host, port)?;
            stream
        } else {
            Transport::Plain(TimedTcp::connect(host.clone(), port, operation)?)
        };
        let tls = if target.scheme() == "wss" {
            Some((tls_config()?, ServerName::try_from(host)?))
        } else {
            None
        };
        Self::upgrade(request, transport, tls, timeout)
    }
    fn request(
        url: &str,
        headers: &[(String, String)],
    ) -> Result<tungstenite::handshake::client::Request, Error> {
        let mut request = url.into_client_request()?;
        for (name, value) in headers {
            let name = HeaderName::from_bytes(name.as_bytes())?;
            if matches!(
                name.as_str(),
                "host" | "connection" | "upgrade" | "sec-websocket-key" | "sec-websocket-version"
            ) {
                continue;
            }
            request
                .headers_mut()
                .insert(name, HeaderValue::from_str(value)?);
        }
        Ok(request)
    }
    fn upgrade(
        request: tungstenite::handshake::client::Request,
        transport: Transport,
        tls: Option<(Arc<ClientConfig>, ServerName<'static>)>,
        timeout: Duration,
    ) -> Result<Self, Error> {
        let transport = if let Some((config, name)) = tls {
            transport.secure(config, name)?
        } else {
            transport
        };
        let (ws, _) = tungstenite::client(request, transport).map_err(|err| match err {
            tungstenite::HandshakeError::Failure(error) => error.to_string(),
            tungstenite::HandshakeError::Interrupted(_) => {
                "WebSocket handshake interrupted".to_owned()
            }
        })?;
        Ok(Self { ws, timeout })
    }
    pub(super) fn reusable(&mut self) -> bool {
        if !self.ws.can_read() || !self.ws.can_write() {
            return false;
        }
        let pending = match self.ws.get_mut().tcp().socket.probe() {
            Ok(Probe::Empty) => false,
            Ok(Probe::Data) => true,
            Ok(Probe::Closed) | Err(_) => return false,
        };
        let Ok(operation) = Operation::new(Duration::from_millis(1), &Cancellation::default())
        else {
            return false;
        };
        self.ws.get_mut().tcp().operation = operation;
        if self.ws.get_mut().tcp().socket.nonblocking(true).is_err() {
            return false;
        }
        let reusable = loop {
            match self.ws.read() {
                Ok(Message::Ping(_) | Message::Pong(_) | Message::Frame(_)) => {}
                Ok(Message::Text(_) | Message::Binary(_) | Message::Close(_)) => break false,
                Err(tungstenite::Error::Io(error))
                    if matches!(
                        error.kind(),
                        io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut
                    ) =>
                {
                    break !pending;
                }
                Err(_) => break false,
            }
        };
        let restored = self.ws.get_mut().tcp().socket.nonblocking(false).is_ok();
        reusable && restored
    }
    pub(super) fn send_text(&mut self, text: &str, cancel: &Cancellation) -> Result<(), Error> {
        let operation = Operation::new(self.timeout, cancel)?;
        operation.remaining()?;
        self.ws.get_mut().tcp().operation = operation;
        self.ws.send(Message::text(text))?;
        Ok(())
    }
    pub(super) fn next_text(
        &mut self,
        timeout: Duration,
        cancel: &Cancellation,
    ) -> Result<String, Error> {
        let operation = Operation::new(timeout, cancel)?;
        self.ws.get_mut().tcp().operation = operation;
        loop {
            self.ws.get_mut().tcp().operation.remaining()?;
            match self.ws.read()? {
                Message::Text(s) => return Ok(s.to_string()),
                Message::Binary(b) => return Ok(String::from_utf8(b.to_vec())?),
                Message::Ping(_) => self.ws.flush()?,
                Message::Pong(_) | Message::Frame(_) => {}
                Message::Close(_) => return Err("WebSocket peer closed the connection".into()),
            }
        }
    }
}

impl Drop for Socket {
    fn drop(&mut self) {
        // A dropped session never waits for a close reply from its peer.
        if let Ok(op) = Operation::new(POLL, &Cancellation::default()) {
            self.ws.get_mut().tcp().operation = op;
            let _ = self.ws.close(None);
        }
        let _ = self.ws.get_mut().tcp().socket.shutdown();
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use rustls::{
        ServerConfig, ServerConnection,
        pki_types::{CertificateDer, PrivatePkcs8KeyDer},
    };
    use std::os::unix::net::UnixStream;

    const TIMEOUT: Duration = Duration::from_secs(3);
    fn tls_exchange(
        name: &'static str,
        trust_root: bool,
        use_proxy: bool,
    ) -> (
        Result<Socket, Error>,
        std::thread::JoinHandle<Result<(), String>>,
    ) {
        let root = CertificateDer::from(
            include_bytes!("../../tests/fixtures/websocket/root.der").as_slice(),
        );
        let leaf = CertificateDer::from(
            include_bytes!("../../tests/fixtures/websocket/server.der").as_slice(),
        );
        let key = PrivatePkcs8KeyDer::from(
            include_bytes!("../../tests/fixtures/websocket/test-key.der").as_slice(),
        );
        let crypto = Arc::new(rustls::crypto::ring::default_provider());
        let config = ServerConfig::builder_with_provider(crypto.clone())
            .with_safe_default_protocol_versions()
            .unwrap()
            .with_no_client_auth()
            .with_single_cert(vec![leaf], key.into())
            .unwrap();
        let (client, server) = UnixStream::pair().unwrap();
        server.set_read_timeout(Some(TIMEOUT)).unwrap();
        server.set_write_timeout(Some(TIMEOUT)).unwrap();
        let peer = std::thread::spawn(move || {
            let config = Arc::new(config);
            let stream: Box<dyn ReadWrite> = if use_proxy {
                let mut proxy =
                    StreamOwned::new(ServerConnection::new(config.clone()).unwrap(), server);
                let mut req = Vec::new();
                while !req.ends_with(b"\r\n\r\n") {
                    let mut b = [0];
                    proxy.read_exact(&mut b).unwrap();
                    req.push(b[0]);
                }
                assert_eq!(req,b"CONNECT ws.fixture.test:443 HTTP/1.1\r\nHost: ws.fixture.test:443\r\nProxy-Authorization: Basic dTpwQA==\r\n\r\n");
                proxy
                    .write_all(b"HTTP/1.1 200 Connection Established\r\n\r\n")
                    .unwrap();
                proxy.flush().unwrap();
                Box::new(proxy)
            } else {
                Box::new(server)
            };
            let io = StreamOwned::new(ServerConnection::new(config).unwrap(), stream);
            let mut ws = tungstenite::accept_hdr(
                io,
                |r: &tungstenite::handshake::server::Request, response| {
                    assert_eq!(r.headers()["authorization"], "Bearer fixture");
                    assert_eq!(r.headers()["host"], "ws.fixture.test");
                    assert!(!r.headers().contains_key("proxy-authorization"));
                    assert_eq!(
                        r.uri().path_and_query().unwrap().as_str(),
                        "/stream?session=test"
                    );
                    Ok(response)
                },
            )
            .map_err(|e| e.to_string())?;
            assert_eq!(ws.read().unwrap(), Message::text("client"));
            ws.send(Message::Ping(vec![1, 2].into())).unwrap();
            ws.send(Message::text("server")).unwrap();
            assert_eq!(ws.read().unwrap(), Message::Pong(vec![1, 2].into()));
            assert!(matches!(ws.read().unwrap(), Message::Close(_)));
            Ok(())
        });
        let mut roots = RootCertStore::empty();
        if trust_root {
            roots.add(root).unwrap();
        }
        let config = ClientConfig::builder_with_provider(crypto)
            .with_safe_default_protocol_versions()
            .unwrap()
            .with_root_certificates(roots)
            .with_no_client_auth();
        client.set_read_timeout(Some(POLL)).unwrap();
        client.set_write_timeout(Some(POLL)).unwrap();
        let io = TimedTcp {
            socket: Wire::Local(client),
            operation: Operation::new(TIMEOUT, &Cancellation::default()).unwrap(),
        };
        let request = Socket::request(
            "wss://ws.fixture.test/stream?session=test",
            &[
                ("authorization".into(), "Bearer fixture".into()),
                ("host".into(), "spoofed.test".into()),
            ],
        )
        .unwrap();
        let config = Arc::new(config);
        let mut transport = Transport::Plain(io);
        if use_proxy {
            transport = transport
                .secure(
                    config.clone(),
                    ServerName::try_from("ws.fixture.test").unwrap(),
                )
                .unwrap();
            proxy::tunnel(
                &mut transport,
                &url::Url::parse("https://u:p%40@ws.fixture.test").unwrap(),
                "ws.fixture.test",
                443,
            )
            .unwrap();
        }
        (
            Socket::upgrade(
                request,
                transport,
                Some((config, ServerName::try_from(name).unwrap())),
                TIMEOUT,
            ),
            peer,
        )
    }
    #[test]
    fn secure_upgrade_exchanges_text_and_control_frames() {
        for use_proxy in [false, true] {
            let (result, peer) = tls_exchange("ws.fixture.test", true, use_proxy);
            let mut client = result.unwrap();
            let cancel = Cancellation::default();
            client.send_text("client", &cancel).unwrap();
            assert_eq!(client.next_text(TIMEOUT, &cancel).unwrap(), "server");
            drop(client);
            peer.join().unwrap().unwrap();
        }
    }
    #[test]
    fn rejects_untrusted_certificates_and_wrong_hostnames() {
        for (name, trusted, reason) in [
            ("ws.fixture.test", false, "UnknownIssuer"),
            ("wrong.test", true, "not valid for name"),
        ] {
            let (result, peer) = tls_exchange(name, trusted, false);
            let err = result.err().unwrap().to_string();
            assert!(err.contains(reason), "{err}");
            assert!(peer.join().unwrap().is_err());
        }
    }
    #[test]
    fn idle_socket_observes_deadlines_and_abort() {
        let (client, _server) = UnixStream::pair().unwrap();
        let mut client = Socket::from_upgraded(client).unwrap();
        let cancel = Cancellation::default();
        assert!(
            client
                .next_text(POLL, &cancel)
                .unwrap_err()
                .to_string()
                .contains("timed out")
        );
        let control = cancel.clone();
        let abort = std::thread::spawn(move || {
            std::thread::sleep(POLL);
            control.abort()
        });
        let start = Instant::now();
        assert!(
            client
                .next_text(TIMEOUT, &cancel)
                .unwrap_err()
                .to_string()
                .contains("aborted")
        );
        assert!(start.elapsed() < Duration::from_secs(2));
        abort.join().unwrap();
    }
}
