use crate::pairing::{parse_ticket, Ticket};
use anyhow::{anyhow, bail, ensure, Result};
use serde_json::{json, Value};
use snow::{Builder, TransportState};
use std::sync::atomic::{AtomicBool, Ordering};
enum Live {
    Stop,
    Toggle(bool),
    Text(String),
}
pub const CLIP_MAX: usize = 256 * 1024;
use std::{
    fs::{self, File, OpenOptions},
    io::{Read, Write},
    net::*,
    path::{Path, PathBuf},
    sync::{mpsc, Arc, Mutex},
    thread,
    time::{Duration, Instant},
};
const PORT: u16 = 43872;
const CHUNK: usize = 60000;
const MAX: u64 = 4 * 1024 * 1024 * 1024;
const TEXT_MAX: u64 = 2 * 1024 * 1024;
const PING: &[u8] = b"LUMO1?";
const PONG: &[u8] = b"LUMO1!";
type Cipher = Arc<(Mutex<TransportState>, Mutex<()>)>;
type Publish = Box<dyn Fn(&Path, &str) -> Result<String> + Send + Sync>;
type Notify = Box<dyn Fn(Value) + Send + Sync>;
struct Link {
    socket: TcpStream,
    approval: mpsc::SyncSender<()>,
    jobs: Option<mpsc::SyncSender<Job>>,
    live: Option<mpsc::SyncSender<Live>>,
}
pub struct Engine {
    root: PathBuf,
    emit: Notify,
    publish: Publish,
    link: Mutex<Option<Link>>,
    ticket: Mutex<Option<Ticket>>,
    enabled: AtomicBool,
    remote: AtomicBool,
    resume: Mutex<Option<([u8; 32], SocketAddr)>>,
    retrying: AtomicBool,
}
pub enum Source {
    Text(String),
    File(PathBuf),
    Temp(PathBuf),
}
impl Drop for Source {
    fn drop(&mut self) {
        if let Self::Temp(p) = self {
            let _ = fs::remove_file(p);
        }
    }
}
struct Job {
    source: Source,
    name: String,
    id: String,
}
#[derive(serde::Serialize, serde::Deserialize)]
struct Header {
    id: String,
    name: String,
    size: u64,
    text: bool,
}
fn id() -> String {
    format!("{:016x}", getrandom::u64().expect("random"))
}
pub(crate) fn local(ip: Ipv4Addr) -> bool {
    ip.is_private()
        || ip.is_link_local()
        || ip.is_loopback()
        || (ip.octets()[0] == 100 && (64..128).contains(&ip.octets()[1]))
}
pub fn addresses() -> Vec<String> {
    let mut v = vec![];
    if let Ok(ifs) = if_addrs::get_if_addrs() {
        for i in ifs {
            if let IpAddr::V4(ip) = i.ip() {
                if !ip.is_loopback() && local(ip) {
                    v.push(ip.to_string())
                }
            }
        }
    }
    v.sort_by_key(|s| {
        (
            if s.starts_with("192.168.") {
                0
            } else if s.starts_with("100.") || s.starts_with("169.254.") {
                2
            } else {
                1
            },
            s.clone(),
        )
    });
    v.dedup();
    v
}
fn safe(s: &str) -> String {
    let clean: String = s
        .chars()
        .filter(|c| !c.is_control() && !matches!(c,'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}'))
        .map(|c| if r#"\/:*?"<>|"#.contains(c) { '_' } else { c })
        .take(110)
        .collect();
    let n = clean.trim_matches([' ', '.']);
    let base = n
        .split('.')
        .next()
        .unwrap_or("")
        .trim()
        .to_ascii_uppercase();
    if n.is_empty() {
        return "Fichier".into();
    }
    if matches!(
        base.as_str(),
        "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
    ) || base.starts_with("COM")
        || base.starts_with("LPT")
    {
        return format!("_{n}");
    }
    n.into()
}
pub fn store_file(temp: &Path, name: &str) -> Result<String> {
    let folder = temp.parent().unwrap();
    let p = Path::new(name);
    for i in 0..10000 {
        let n = if i == 0 {
            name.to_owned()
        } else {
            let stem = p.file_stem().unwrap().to_string_lossy();
            format!(
                "{stem} ({i}){}",
                p.extension()
                    .map(|e| format!(".{}", e.to_string_lossy()))
                    .unwrap_or_default()
            )
        };
        let dest = folder.join(&n);
        // Windows rename can replace an existing file. A hard link atomically claims a new name.
        match fs::hard_link(temp, &dest) {
            Ok(()) => return Ok(n),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(_) => {
                let mut out = match OpenOptions::new().write(true).create_new(true).open(&dest) {
                    Ok(f) => f,
                    Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
                    Err(e) => return Err(e.into()),
                };
                if let Err(e) =
                    std::io::copy(&mut File::open(temp)?, &mut out).and_then(|_| out.sync_all())
                {
                    drop(out);
                    let _ = fs::remove_file(dest);
                    return Err(e.into());
                }
                return Ok(n);
            }
        }
    }
    bail!("Trop de fichiers du même nom")
}
impl Engine {
    pub fn new(root: PathBuf, emit: Notify, publish: Publish) -> Arc<Self> {
        Arc::new(Self {
            root,
            emit,
            publish,
            link: Mutex::new(None),
            ticket: Mutex::new(None),
            enabled: AtomicBool::new(true),
            remote: AtomicBool::new(false),
            resume: Mutex::new(None),
            retrying: AtomicBool::new(false),
        })
    }
    pub fn error(&self, msg: &str) {
        (self.emit)(json!({"e":"error","msg":msg}))
    }
    pub fn ticket(&self, ips: &[String]) -> Result<String> {
        ensure!(!ips.is_empty(), "Aucune adresse locale");
        let mut key = [0; 32];
        getrandom::fill(&mut key).map_err(|_| anyhow!("Génération impossible"))?;
        let hex: String = key.iter().map(|b| format!("{:02X}", b)).collect();
        let result = format!("LUMO2:{}:{}", ips[..ips.len().min(8)].join(","), hex);
        parse_ticket(&result)?;
        *self.ticket.lock().unwrap() = Some(Ticket {
            key,
            since: Instant::now(),
        });
        Ok(result)
    }
    pub fn cancel_ticket(&self) {
        self.ticket.lock().unwrap().take();
    }
    pub fn scan_result(self: &Arc<Self>, code: &str) {
        let Ok((hosts, key)) = parse_ticket(code) else {
            return self.error("Scannez un QR code Lumo valide.");
        };
        let me = self.clone();
        thread::spawn(move || {
            for ip in hosts {
                if let Ok(s) =
                    TcpStream::connect_timeout(&(ip, PORT).into(), Duration::from_millis(1900))
                {
                    me.start(s, true, Some(key));
                    return;
                }
            }
            me.error("PC inaccessible. Vérifiez le Wi-Fi et le pare-feu.")
        });
    }
    fn report_sync(&self) {
        (self.emit)(
            json!({"e":"sync","enabled":self.enabled.load(Ordering::SeqCst),"remote":self.remote.load(Ordering::SeqCst)}),
        )
    }
    pub fn sync_enabled(&self) -> bool {
        self.enabled.load(Ordering::SeqCst) && self.remote.load(Ordering::SeqCst)
    }
    pub fn set_sync(&self, on: bool) {
        self.enabled.store(on, Ordering::SeqCst);
        if let Some(tx) = self
            .link
            .lock()
            .unwrap()
            .as_ref()
            .and_then(|l| l.live.as_ref())
        {
            if tx.try_send(Live::Toggle(on)).is_err() {
                self.error("Commande non transmise. Reconnectez les appareils.")
            }
        }
        self.report_sync()
    }
    pub fn clip(&self, text: String) {
        if !self.sync_enabled() || text.is_empty() {
            return;
        }
        if text.len() > CLIP_MAX {
            return self.error("Texte supérieur à 256 Kio. Utilisez l’envoi manuel.");
        }
        if let Some(tx) = self
            .link
            .lock()
            .unwrap()
            .as_ref()
            .and_then(|l| l.live.as_ref())
        {
            if tx.try_send(Live::Text(text)).is_err() {
                self.error("Presse-papiers occupé. Recopiez le texte.")
            }
        }
    }
    pub fn serve(self: &Arc<Self>) -> Result<()> {
        let tcp = TcpListener::bind((Ipv4Addr::UNSPECIFIED, PORT))?;
        let me = self.clone();
        thread::spawn(move || {
            for stream in tcp.incoming().flatten() {
                if matches!(stream.peer_addr(),Ok(SocketAddr::V4(a)) if local(*a.ip())) {
                    me.attach(stream, false)
                }
            }
        });
        thread::spawn(move || {
            if let Ok(u) = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, PORT)) {
                let mut buf = [0; 32];
                while let Ok((n, a)) = u.recv_from(&mut buf) {
                    if matches!(a,SocketAddr::V4(v) if local(*v.ip())) && &buf[..n] == PING {
                        let _ = u.send_to(PONG, a);
                    }
                }
            }
        });
        Ok(())
    }
    pub fn discover(self: &Arc<Self>) {
        let me = self.clone();
        thread::spawn(move || {
            if let Ok(u) = UdpSocket::bind("0.0.0.0:0") {
                let _ = u.set_broadcast(true);
                let _ = u.set_read_timeout(Some(Duration::from_millis(450)));
                let start = Instant::now();
                for _ in 0..3 {
                    let _ = u.send_to(PING, (Ipv4Addr::BROADCAST, PORT));
                    let mut b = [0; 32];
                    while let Ok((n, SocketAddr::V4(a))) = u.recv_from(&mut b) {
                        if &b[..n] == PONG && a.port() == PORT && local(*a.ip()) {
                            (me.emit)(json!({"e":"found","ip":a.ip().to_string()}))
                        }
                        if start.elapsed().as_secs() >= 3 {
                            return;
                        }
                    }
                }
            }
        });
    }
    pub fn connect(self: &Arc<Self>, ip: &str) {
        let Ok(ip) = ip.trim().parse::<Ipv4Addr>() else {
            return self.error("Adresse IPv4 incorrecte.");
        };
        if !local(ip) {
            return self.error("Utilisez l’adresse locale affichée sur le PC.");
        }
        let me = self.clone();
        thread::spawn(move || {
            match TcpStream::connect_timeout(&(ip, PORT).into(), Duration::from_secs(5)) {
                Ok(s) => me.attach(s, true),
                Err(_) => me
                    .error("PC inaccessible. Vérifiez le Wi-Fi, l’adresse et le pare-feu Windows."),
            }
        });
    }
    pub fn attach(self: &Arc<Self>, s: TcpStream, client: bool) {
        self.start(s, client, None)
    }
    pub fn attach_qr(self: &Arc<Self>, s: TcpStream, code: &str) -> Result<()> {
        self.start(s, true, Some(parse_ticket(code)?.1));
        Ok(())
    }
    fn start(self: &Arc<Self>, s: TcpStream, client: bool, secret: Option<[u8; 32]>) {
        self.open(s, client, secret, false)
    }
    fn open(self: &Arc<Self>, s: TcpStream, client: bool, secret: Option<[u8; 32]>, retry: bool) {
        let (tx, rx) = mpsc::sync_channel(1);
        {
            let mut l = self.link.lock().unwrap();
            if l.is_some() {
                return;
            }
            let Ok(socket) = s.try_clone() else { return };
            *l = Some(Link {
                socket,
                approval: tx,
                jobs: None,
                live: None,
            });
        }
        let me = self.clone();
        thread::spawn(move || {
            let result = me.session(s, client, rx, secret, retry);
            me.remote.store(false, Ordering::SeqCst);
            let mut l = me.link.lock().unwrap();
            if let Some(link) = l.take() {
                let _ = link.socket.shutdown(Shutdown::Both);
            }
            if client && me.resume.lock().unwrap().is_some() {
                (me.emit)(json!({"e":"reconnecting"}));
                if !me.retrying.swap(true, Ordering::SeqCst) {
                    let weak = Arc::downgrade(&me);
                    thread::spawn(move || {
                        for n in 1..=90 {
                            thread::sleep(Duration::from_secs(n.min(6)));
                            let Some(core) = weak.upgrade() else { return };
                            if !core.retrying.load(Ordering::SeqCst) {
                                return;
                            }
                            let candidate = *core.resume.lock().unwrap();
                            let Some((key, addr)) = candidate else { break };
                            if core.link.lock().unwrap().is_some() {
                                continue;
                            }
                            if let Ok(sock) =
                                TcpStream::connect_timeout(&addr, Duration::from_secs(3))
                            {
                                if *core.resume.lock().unwrap() == candidate {
                                    core.open(sock, true, Some(key), true);
                                }
                            }
                            if !core.retrying.load(Ordering::SeqCst) {
                                return;
                            }
                        }
                        if let Some(core) = weak.upgrade() {
                            if core.retrying.swap(false, Ordering::SeqCst) {
                                core.resume.lock().unwrap().take();
                                (core.emit)(json!({"e":"offline"}))
                            }
                        }
                    });
                }
                return;
            }
            (me.emit)(
                json!({"e":"offline","msg":result.err().map(|e|e.to_string()).unwrap_or_default()}),
            );
        });
    }
    pub fn approve(&self) {
        if let Some(l) = self.link.lock().unwrap().as_ref() {
            let _ = l.approval.try_send(());
        }
    }
    pub fn disconnect(&self) {
        self.resume.lock().unwrap().take();
        self.retrying.store(false, Ordering::SeqCst);
        if let Some(l) = self.link.lock().unwrap().as_ref() {
            if let Some(tx) = &l.live {
                if tx.try_send(Live::Stop).is_ok() {
                    return;
                }
            }
            let _ = l.socket.shutdown(Shutdown::Both);
            let _ = l.approval.try_send(());
        } else {
            (self.emit)(json!({"e":"offline"}))
        }
    }
    pub fn send(&self, source: Source, name: &str) {
        let link = self.link.lock().unwrap();
        let Some(tx) = link.as_ref().and_then(|l| l.jobs.as_ref()) else {
            return self.error("Connectez les deux appareils avant l’envoi.");
        };
        let id = id();
        if tx
            .try_send(Job {
                source,
                name: safe(name),
                id: id.clone(),
            })
            .is_err()
        {
            self.error("File d’attente pleine. Réessayez après le transfert.")
        }
    }
    fn session(
        self: &Arc<Self>,
        mut s: TcpStream,
        client: bool,
        approval: mpsc::Receiver<()>,
        mut secret: Option<[u8; 32]>,
        mut retry: bool,
    ) -> Result<()> {
        s.set_nodelay(true)?;
        s.set_read_timeout(Some(Duration::from_secs(8)))?;
        s.set_write_timeout(Some(Duration::from_secs(25)))?;
        if client {
            s.write_all(if retry {
                b"LUMO3R"
            } else if secret.is_some() {
                b"LUMO2Q"
            } else {
                b"LUMO2M"
            })?;
        } else {
            let mut pre = [0; 6];
            s.read_exact(&mut pre)?;
            if &pre == b"LUMO3R" {
                retry = true;
                secret = Some(
                    self.resume
                        .lock()
                        .unwrap()
                        .as_ref()
                        .ok_or_else(|| anyhow!("Session terminée"))?
                        .0,
                );
            } else if &pre == b"LUMO2Q" {
                secret = Some(
                    self.ticket
                        .lock()
                        .unwrap()
                        .as_ref()
                        .filter(|t| t.active())
                        .ok_or_else(|| anyhow!("QR expiré"))?
                        .key,
                );
            } else {
                ensure!(
                    &pre == b"LUMO2M",
                    "Mettez Lumo à jour sur les deux appareils."
                )
            }
        }
        let qr = secret.is_some();
        let b = Builder::new(
            if qr {
                "Noise_NNpsk0_25519_ChaChaPoly_BLAKE2s"
            } else {
                "Noise_XX_25519_ChaChaPoly_BLAKE2s"
            }
            .parse()?,
        );
        let key = b.generate_keypair()?;
        let b = b.prologue(b"Lumo v3")?;
        let b = if let Some(k) = secret.as_ref() {
            b.psk(0, k)?
        } else {
            b.local_private_key(&key.private)?
        };
        let mut hs = if client {
            b.build_initiator()?
        } else {
            b.build_responder()?
        };
        let mut buf = vec![0; 65535];
        while !hs.is_handshake_finished() {
            if hs.is_my_turn() {
                let n = hs.write_message(&[], &mut buf)?;
                write_frame(&mut s, &buf[..n])?
            } else {
                ensure!(
                    hs.read_message(&read_frame(&mut s)?, &mut buf)? == 0,
                    "Protocole incompatible"
                )
            }
        }
        let h = hs.get_handshake_hash();
        let code = format!(
            "{:02X}{:02X} {:02X}{:02X} {:02X}{:02X}",
            h[0], h[1], h[2], h[3], h[4], h[5]
        );
        let c = Arc::new((Mutex::new(hs.into_transport_mode()?), Mutex::new(())));
        if qr {
            if !client && !retry {
                let mut t = self.ticket.lock().unwrap();
                ensure!(
                    t.as_ref()
                        .is_some_and(|v| v.active() && Some(v.key) == secret),
                    "QR expiré"
                );
                t.take();
            }
            transmit(&mut s, &c, b"OK")?;
            ensure!(receive(&mut s, &c)? == b"OK", "QR refusé");
        } else {
            self.cancel_ticket();
            (self.emit)(json!({"e":"pair","code":code,"ip":s.peer_addr()?.ip().to_string()}));
            let start = Instant::now();
            s.set_read_timeout(Some(Duration::from_millis(50)))?;
            let mut peer = false;
            loop {
                if start.elapsed().as_secs() > 90 {
                    bail!("Délai de confirmation dépassé.")
                }
                if !peer {
                    match s.peek(&mut [0; 1]) {
                        Ok(0) => bail!("Connexion annulée."),
                        Ok(_) => {
                            s.set_read_timeout(Some(Duration::from_secs(5)))?;
                            ensure!(receive(&mut s, &c)? == b"OK", "Confirmation invalide");
                            peer = true
                        }
                        Err(e)
                            if matches!(
                                e.kind(),
                                std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
                            ) =>
                        {
                            ()
                        }
                        Err(e) => return Err(e.into()),
                    }
                }
                if approval.recv_timeout(Duration::from_millis(100)).is_ok() {
                    transmit(&mut s, &c, b"OK")?;
                    break;
                }
            }
            if !peer {
                s.set_read_timeout(Some(Duration::from_secs(95)))?;
                ensure!(receive(&mut s, &c)? == b"OK", "Connexion refusée")
            }
        }
        if retry {
            ensure!(
                self.resume.lock().unwrap().as_ref().map(|s| s.0) == secret,
                "Session terminée"
            );
        } else {
            let mut key = [0; 32];
            if client {
                key = receive(&mut s, &c)?
                    .try_into()
                    .map_err(|_| anyhow!("Session invalide"))?;
            } else {
                getrandom::fill(&mut key).map_err(|_| anyhow!("Session indisponible"))?;
                transmit(&mut s, &c, &key)?;
            }
            *self.resume.lock().unwrap() = Some((key, s.peer_addr()?));
        }
        self.retrying.store(false, Ordering::SeqCst);
        s.set_read_timeout(Some(Duration::from_secs(80)))?;
        let (out, live) = mpsc::sync_channel(16);
        let mut stream = s.try_clone()?;
        let crypto = c.clone();
        let core = self.clone();
        let (tx, rx) = mpsc::sync_channel(64);
        {
            let mut l = self.link.lock().unwrap();
            let link = l.as_mut().unwrap();
            link.jobs = Some(tx);
            link.live = Some(out.clone());
            out.try_send(Live::Toggle(self.enabled.load(Ordering::SeqCst)))?;
        }
        drop(out);
        let live_thread = thread::spawn(move || {
            while let Ok(msg) = live.recv() {
                let result = match msg {
                    Live::Stop => {
                        let _ = transmit(&mut stream, &crypto, &[7]);
                        let _ = stream.shutdown(Shutdown::Both);
                        break;
                    }
                    Live::Toggle(on) => transmit(&mut stream, &crypto, &[6, on as u8]),
                    Live::Text(body) if core.sync_enabled() => {
                        let mut chunks = body.as_bytes().chunks(CHUNK).peekable();
                        let mut result = Ok(());
                        while let Some(bytes) = chunks.next() {
                            let mut data = vec![if chunks.peek().is_some() { 4 } else { 5 }];
                            data.extend_from_slice(bytes);
                            result = transmit(&mut stream, &crypto, &data);
                            if result.is_err() {
                                break;
                            }
                        }
                        result
                    }
                    _ => continue,
                };
                if result.is_err() {
                    let _ = stream.shutdown(Shutdown::Both);
                    break;
                }
            }
        });
        (self.emit)(json!({"e":"online","ip":s.peer_addr()?.ip().to_string()}));
        let me = self.clone();
        let mut writer = s.try_clone()?;
        let wc = c.clone();
        let send_thread = thread::spawn(move || loop {
            let job = match rx.recv_timeout(Duration::from_secs(8)) {
                Ok(job) => job,
                Err(mpsc::RecvTimeoutError::Timeout) => {
                    if transmit(&mut writer, &wc, &[0]).is_err() {
                        let _ = writer.shutdown(Shutdown::Both);
                        break;
                    }
                    continue;
                }
                Err(_) => break,
            };
            if let Err(e) = me.write_job(&mut writer, &wc, job) {
                me.error(&format!("Envoi interrompu. {e}"));
                let _ = writer.shutdown(Shutdown::Both);
                break;
            }
        });
        let mut control = s.try_clone()?;
        let result = self.read_jobs(&mut s, &c, &mut control);
        let _ = s.shutdown(Shutdown::Both);
        {
            let mut l = self.link.lock().unwrap();
            let link = l.as_mut().unwrap();
            link.jobs = None;
            link.live = None;
        }
        let _ = live_thread.join();
        let _ = send_thread.join();
        result
    }
    fn write_job(&self, s: &mut TcpStream, c: &Cipher, job: Job) -> Result<()> {
        let text = matches!(job.source, Source::Text(_));
        let (mut reader, size): (Box<dyn Read>, u64) = match &job.source {
            Source::Text(t) => (Box::new(t.as_bytes()), t.len() as u64),
            Source::File(p) | Source::Temp(p) => {
                let Ok(f) = File::open(p) else {
                    self.error("Fichier inaccessible.");
                    return Ok(());
                };
                let m = f.metadata()?;
                if !m.is_file() {
                    self.error("Sélectionnez des fichiers individuels.");
                    return Ok(());
                }
                (Box::new(f), m.len())
            }
        };
        if size > MAX || text && size > TEXT_MAX {
            self.error("Limite de 4 Gio par fichier et 2 Mio par texte.");
            return Ok(());
        }
        let h = Header {
            id: job.id,
            name: job.name,
            size,
            text,
        };
        self.progress(&h, 0, true);
        let mut head = vec![1];
        head.extend(serde_json::to_vec(&h)?);
        transmit(s, c, &head)?;
        let mut buf = vec![2; CHUNK + 1];
        let mut at = 0;
        let mut last = Instant::now();
        while at < size {
            let n = (size - at).min(CHUNK as u64) as usize;
            reader.read_exact(&mut buf[1..=n])?;
            transmit(s, c, &buf[..=n])?;
            at += n as u64;
            if last.elapsed().as_millis() > 120 {
                self.progress(&h, at, true);
                last = Instant::now()
            }
        }
        let body = match &job.source {
            Source::Text(t) => Some(t),
            _ => None,
        };
        (self.emit)(json!({"e":"written","id":h.id,"body":body}));
        Ok(())
    }
    fn progress(&self, h: &Header, at: u64, out: bool) {
        (self.emit)(json!({"e":"progress","item":h,"at":at,"out":out}))
    }
    fn read_jobs(&self, s: &mut TcpStream, c: &Cipher, control: &mut TcpStream) -> Result<()> {
        let mut current: Option<Pending> = None;
        let mut clip = Vec::new();
        loop {
            let frame = receive(s, c)?;
            let (&kind, data) = frame.split_first().ok_or(anyhow!("Trame vide"))?;
            match kind {
                0 => continue,
                7 => {
                    self.resume.lock().unwrap().take();
                    return Ok(());
                }
                4 | 5 => {
                    ensure!(clip.len() + data.len() <= CLIP_MAX, "Texte trop long");
                    clip.extend_from_slice(data);
                    if kind == 5 {
                        let text = String::from_utf8(std::mem::take(&mut clip))?;
                        if self.sync_enabled() && !text.is_empty() {
                            (self.emit)(json!({"e":"clip","body":text}))
                        }
                    }
                    continue;
                }
                6 => {
                    ensure!(data == [0] || data == [1], "État invalide");
                    self.remote.store(data[0] == 1, Ordering::SeqCst);
                    self.report_sync();
                    continue;
                }
                1 => {
                    ensure!(current.is_none(), "Transfert incomplet");
                    let mut h: Header = serde_json::from_slice(data)?;
                    ensure!(
                        h.id.len() == 16
                            && h.id.bytes().all(|x| x.is_ascii_hexdigit())
                            && h.size <= MAX
                            && (!h.text || h.size <= TEXT_MAX),
                        "Format non accepté"
                    );
                    h.name = safe(&h.name);
                    self.progress(&h, 0, false);
                    let mut p = Pending {
                        h,
                        at: 0,
                        tmp: None,
                        f: None,
                        body: vec![],
                        last: Instant::now(),
                    };
                    if !p.h.text {
                        fs::create_dir_all(&self.root)?;
                        let path = self.root.join(format!(".lumo-{}.part", id()));
                        p.f = Some(
                            OpenOptions::new()
                                .create_new(true)
                                .write(true)
                                .open(&path)?,
                        );
                        p.tmp = Some(path);
                    }
                    current = Some(p);
                }
                2 => {
                    let p = current.as_mut().ok_or(anyhow!("Données inattendues"))?;
                    p.at += data.len() as u64;
                    ensure!(p.at <= p.h.size && !data.is_empty(), "Taille incorrecte");
                    if let Some(f) = &mut p.f {
                        f.write_all(data)?
                    } else {
                        p.body.extend(data)
                    }
                    if p.last.elapsed().as_millis() > 120 {
                        self.progress(&p.h, p.at, false);
                        p.last = Instant::now()
                    }
                }
                3 => {
                    let ack = std::str::from_utf8(data)?;
                    ensure!(ack.len() == 16, "Confirmation invalide");
                    (self.emit)(json!({"e":"ack","id":ack}));
                    continue;
                }
                _ => bail!("Version incompatible"),
            }
            if current.as_ref().is_some_and(|p| p.at == p.h.size) {
                let mut p = current.take().unwrap();
                let mut body = None;
                if let Some(f) = p.f.take() {
                    f.sync_all()?;
                    drop(f);
                    p.h.name = (self.publish)(p.tmp.as_ref().unwrap(), &p.h.name)?;
                } else {
                    body = Some(String::from_utf8(std::mem::take(&mut p.body))?)
                }
                (self.emit)(json!({"e":"done","item":p.h,"body":body}));
                let mut ack = vec![3];
                ack.extend(p.h.id.as_bytes());
                transmit(control, c, &ack)?;
            }
        }
    }
}
struct Pending {
    h: Header,
    at: u64,
    tmp: Option<PathBuf>,
    f: Option<File>,
    body: Vec<u8>,
    last: Instant,
}
impl Drop for Pending {
    fn drop(&mut self) {
        drop(self.f.take());
        if let Some(p) = &self.tmp {
            let _ = fs::remove_file(p);
        }
    }
}
fn read_frame(s: &mut TcpStream) -> Result<Vec<u8>> {
    let mut len = [0; 2];
    s.read_exact(&mut len)?;
    let mut v = vec![0; u16::from_be_bytes(len) as usize];
    s.read_exact(&mut v)?;
    Ok(v)
}
fn write_frame(s: &mut TcpStream, b: &[u8]) -> Result<()> {
    s.write_all(&(b.len() as u16).to_be_bytes())?;
    s.write_all(b)?;
    Ok(())
}
fn transmit(s: &mut TcpStream, c: &Cipher, plain: &[u8]) -> Result<()> {
    let mut buf = vec![0; plain.len() + 16];
    let _order = c.1.lock().unwrap();
    let n = c.0.lock().unwrap().write_message(plain, &mut buf)?;
    write_frame(s, &buf[..n])
}
fn receive(s: &mut TcpStream, c: &Cipher) -> Result<Vec<u8>> {
    let v = read_frame(s)?;
    let mut buf = vec![0; v.len()];
    let n = c.0.lock().unwrap().read_message(&v, &mut buf)?;
    buf.truncate(n);
    Ok(buf)
}

#[cfg(test)]
mod reconnect_test {
    use super::*;
    #[test]
    fn resume_after_loss() {
        let node = || {
            let (tx, rx) = mpsc::channel();
            (
                Engine::new(
                    ".".into(),
                    Box::new(move |v| {
                        let _ = tx.send(v);
                    }),
                    Box::new(store_file),
                ),
                rx,
            )
        };
        let (pc, a) = node();
        let (phone, b) = node();
        let next = |rx: &mpsc::Receiver<Value>, name: &str| loop {
            let v = rx.recv_timeout(Duration::from_secs(8)).unwrap();
            if v["e"] == name {
                return v;
            }
        };
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let host = pc.clone();
        thread::spawn(move || {
            for sock in listener.incoming().take(2) {
                host.attach(sock.unwrap(), false)
            }
        });
        let code = pc.ticket(&["127.0.0.1".into()]).unwrap();
        phone
            .attach_qr(TcpStream::connect(addr).unwrap(), &code)
            .unwrap();
        next(&a, "sync");
        next(&b, "sync");
        pc.link
            .lock()
            .unwrap()
            .as_ref()
            .unwrap()
            .socket
            .shutdown(Shutdown::Both)
            .unwrap();
        next(&b, "reconnecting");
        next(&a, "sync");
        next(&b, "sync");
        phone.clip("après coupure".into());
        assert_eq!(next(&a, "clip")["body"], "après coupure");
        pc.disconnect();
        next(&b, "offline");
        assert!(phone.resume.lock().unwrap().is_none());
    }
}
