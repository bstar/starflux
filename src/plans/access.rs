//! Peer-checked local control socket. Browser tickets, sessions and previews
//! live only in this incarnation. A comparison code alone conveys no authority.
use super::*;
use std::{
    collections::{BTreeMap, VecDeque},
    net::{Ipv4Addr, TcpListener},
    os::unix::{fs::PermissionsExt, io::AsRawFd, net::UnixListener},
    sync::atomic::AtomicUsize,
};

const PAIR_TTL: Duration = Duration::from_secs(60);
const IDLE: Duration = Duration::from_secs(1800);

struct Challenge {
    code: String,
    requested: String,
    at: Instant,
    approval: Option<(Vec<Folder>, bool)>,
}
pub(super) struct Session {
    pub actor: String,
    pub folders: Vec<Folder>,
    pub owner: bool,
    csrf: String,
    seen: Mutex<Instant>,
    revoked: AtomicBool,
    pub previews: Mutex<BTreeMap<String, actions::Preview>>,
}
impl Session {
    pub fn valid(&self) -> bool {
        !self.revoked.load(Ordering::Acquire) && self.seen.lock().unwrap().elapsed() < IDLE
    }
    pub fn folder(&self, id: &str) -> Result<&Folder> {
        ensure!(self.valid(), "Pair this browser again");
        self.folders
            .iter()
            .find(|f| f.key == id)
            .context("Folder is outside this pairing")
    }
    pub fn touch(&self) {
        *self.seen.lock().unwrap() = Instant::now();
    }
}
#[derive(Default)]
struct Grants {
    challenges: BTreeMap<String, Challenge>,
    sessions: BTreeMap<String, Arc<Session>>,
    attempts: VecDeque<Instant>,
}
impl Grants {
    fn expire(&mut self) {
        self.challenges.retain(|_, c| c.at.elapsed() < PAIR_TTL);
        self.sessions.retain(|_, s| s.valid());
        self.attempts.retain(|t| t.elapsed() < PAIR_TTL);
    }
    fn begin(&mut self, requested: String) -> Result<Value> {
        self.expire();
        ensure!(
            self.attempts.len() < 30 && self.sessions.len() < 48,
            "Too many pair requests. Wait a minute"
        );
        ensure!(
            requested.is_empty()
                || (requested.len() == 28
                    && requested.starts_with("dir_")
                    && requested[4..].bytes().all(|b| b.is_ascii_hexdigit())),
            "Invalid folder"
        );
        self.attempts.push_back(Instant::now());
        let code = loop {
            let candidate = format!("{:08}", uuid::Uuid::new_v4().as_u128() % 100_000_000);
            if !self.challenges.values().any(|c| c.code == candidate) {
                break candidate;
            }
        };
        let ticket = token();
        let response = json!({"ticket":ticket,"code":code,"seconds":PAIR_TTL.as_secs()});
        self.challenges.insert(
            ticket,
            Challenge {
                code,
                requested,
                at: Instant::now(),
                approval: None,
            },
        );
        Ok(response)
    }
    // A paste selects one waiting tab. Only the subsequent Pair request can
    // approve it, after checking the expiry and folder again.
    fn compare(&self, folder: &str, code: Option<&str>) -> Result<&str> {
        let mut waiting = self.challenges.values().filter(|c| c.approval.is_none());
        if let Some(code) = code {
            let tab = waiting
                .find(|c| c.code == code)
                .context("Code invalid or expired. Copy a new code from the browser")?;
            ensure!(
                tab.requested.is_empty() || tab.requested == folder,
                "Open Plans in the folder that requested this code"
            );
            return Ok(&tab.code);
        }
        let mut matching = waiting.filter(|c| c.requested == folder);
        let tab = matching
            .next()
            .context("No pairing request. Open this plan in the browser first")?;
        ensure!(
            matching.next().is_none(),
            "Multiple tabs waiting. Copy the code from the tab you want and paste it here"
        );
        Ok(&tab.code)
    }
    fn redeem(&mut self, ticket: &str) -> Result<Value> {
        self.expire();
        let challenge = self.challenges.get_mut(ticket).context("Pairing expired")?;
        let Some((folders, owner)) = challenge.approval.take() else {
            return Ok(json!({"pending":true}));
        };
        self.challenges.remove(ticket);
        let key = token();
        let csrf = token();
        let response = json!({"session":key,"csrf":csrf,"owner":owner,"version":1});
        let session = Session {
            actor: token(),
            folders,
            owner,
            csrf,
            seen: Mutex::new(Instant::now()),
            revoked: AtomicBool::new(false),
            previews: Mutex::new(BTreeMap::new()),
        };
        self.sessions.insert(key, Arc::new(session));
        Ok(response)
    }
    fn revoke(&mut self) {
        for s in self.sessions.values() {
            s.revoked.store(true, Ordering::Release);
        }
        self.sessions.clear();
        self.challenges.clear();
    }
}
pub(super) struct Server {
    pub host: String,
    pub build: String,
    pub stopping: AtomicBool,
    grants: Mutex<Grants>,
    requests: AtomicUsize,
    pub streams: AtomicUsize,
}
impl Server {
    pub fn authorize(&self, session: &str, csrf: Option<&str>) -> Option<Arc<Session>> {
        let mut g = self.grants.lock().ok()?;
        g.expire();
        let s = g.sessions.get(session)?;
        if csrf.is_some_and(|a| a != s.csrf) {
            return None;
        }
        Some(s.clone())
    }
    pub fn begin(&self, f: String) -> Result<Value> {
        self.grants.lock().unwrap().begin(f)
    }
    pub fn redeem(&self, t: &str) -> Result<Value> {
        self.grants.lock().unwrap().redeem(t)
    }
    fn local(&self, req: Control) -> Result<Value> {
        if let Control::Pair { folders, .. } = &req {
            ensure!(!folders.is_empty(), "Choose a folder to pair");
            for folder in folders {
                folder.config()?;
            }
        }
        let mut g = self.grants.lock().unwrap();
        g.expire();
        match req {
            Control::Status => {
                return Ok(
                    json!({"url":format!("http://{}/",self.host),"sessions":g.sessions.len(),
                           "build":self.build,"compare_code":true}),
                );
            }
            Control::Revoke => g.revoke(),
            Control::Stop => {
                g.revoke();
                self.stopping.store(true, Ordering::Release);
            }
            Control::Valid { actor } => {
                return Ok(
                    json!({"valid":g.sessions.values().any(|s|s.actor==actor && s.valid())}),
                );
            }
            Control::Compare { folder, code } => {
                let code = g.compare(&folder.key, code.as_deref())?;
                return Ok(json!({"code":code}));
            }
            Control::Pair {
                code,
                folders,
                read_only,
            } => {
                let c = g
                    .challenges
                    .values_mut()
                    .find(|c| c.code == code && c.approval.is_none())
                    .context("The comparison code is invalid or expired")?;
                ensure!(
                    c.requested.is_empty() || folders.iter().any(|f| f.key == c.requested),
                    "This code is for a different folder"
                );
                c.approval = Some((folders, !read_only));
            }
        }
        Ok(json!({"ok":true}))
    }
}

#[cfg(target_os = "linux")]
pub(super) fn check_peer(s: &UnixStream) -> Result<()> {
    let mut cred: libc::ucred = unsafe { std::mem::zeroed() };
    let mut size = std::mem::size_of_val(&cred) as libc::socklen_t;
    let result = unsafe {
        libc::getsockopt(
            s.as_raw_fd(),
            libc::SOL_SOCKET,
            libc::SO_PEERCRED,
            (&mut cred as *mut libc::ucred).cast(),
            &mut size,
        )
    };
    ensure!(
        result == 0
            && size as usize == std::mem::size_of_val(&cred)
            && cred.uid == unsafe { libc::geteuid() },
        "Invalid Plans control peer"
    );
    Ok(())
}
#[cfg(not(target_os = "linux"))]
pub(super) fn check_peer(_: &UnixStream) -> Result<()> {
    bail!("Local Plans control requires Linux peer credentials")
}

fn handle(server: &Server, mut connection: UnixStream) -> Result<()> {
    check_peer(&connection)?;
    connection.set_read_timeout(Some(Duration::from_secs(2)))?;
    connection.set_write_timeout(Some(Duration::from_secs(2)))?;
    let mut line = String::new();
    BufReader::new((&connection).take(262_144)).read_line(&mut line)?;
    ensure!(line.ends_with('\n'), "Invalid control frame");
    let result = server
        .local(serde_json::from_str(&line)?)
        .unwrap_or_else(|e| json!({"error":e.to_string()}));
    connection.write_all(&serde_json::to_vec(&result)?)?;
    Ok(())
}
pub(super) fn serve(port: Option<u16>) -> Result<()> {
    let path = socket()?;
    let _guard =
        crate::project_sync::Transaction::try_acquire(path.with_extension("service.lock"))?
            .context("Plans is already running")?;
    let saved = store()?.join("port");
    let preferred = match port {
        Some(p) => p,
        None if saved.exists() => fs::read_to_string(&saved)?.trim().parse()?,
        None => 0,
    };
    let tcp = TcpListener::bind((Ipv4Addr::LOCALHOST, preferred))
        .context("Plans port unavailable. Select another with --port")?;
    let addr = tcp.local_addr()?;
    if path.exists() {
        use std::os::unix::fs::FileTypeExt;
        let metadata = fs::symlink_metadata(&path)?;
        ensure!(
            metadata.file_type().is_socket()
                && metadata.uid() == unsafe { libc::geteuid() }
                && UnixStream::connect(&path).is_err(),
            "Control socket in use"
        );
        fs::remove_file(&path)?;
    }
    let ipc = UnixListener::bind(&path)?;
    fs::set_permissions(&path, fs::Permissions::from_mode(0o600))?;
    starcore::fs::write_private(&saved, addr.port().to_string().as_bytes())?;
    let server = Arc::new(Server {
        host: addr.to_string(),
        build: http::build(),
        grants: Mutex::new(Grants::default()),
        stopping: AtomicBool::new(false),
        requests: AtomicUsize::new(0),
        streams: AtomicUsize::new(0),
    });
    tcp.set_nonblocking(true)?;
    let local = server.clone();
    std::thread::Builder::new()
        .name("plans-control".into())
        .spawn(move || {
            for socket in ipc.incoming().flatten() {
                let _ = handle(&local, socket);
                if local.stopping.load(Ordering::Acquire) {
                    break;
                }
            }
        })?;
    println!("STAR/FLUX Plans · http://{addr}/");
    std::io::stdout().flush()?;
    while !server.stopping.load(Ordering::Acquire) {
        match tcp.accept() {
            Ok((stream, _)) => {
                if server.requests.fetch_add(1, Ordering::Relaxed) >= 64 {
                    server.requests.fetch_sub(1, Ordering::Relaxed);
                    continue;
                }
                let connection = server.clone();
                let spawned =
                    std::thread::Builder::new()
                        .name("plans-http".into())
                        .spawn(move || {
                            struct Release(Arc<Server>);
                            impl Drop for Release {
                                fn drop(&mut self) {
                                    self.0.requests.fetch_sub(1, Ordering::Relaxed);
                                }
                            }
                            let release = Release(connection);
                            let _ = http::handle(&release.0, stream);
                        });
                if spawned.is_err() {
                    server.requests.fetch_sub(1, Ordering::Relaxed);
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                std::thread::sleep(Duration::from_millis(24))
            }
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(e.into()),
        }
    }
    fs::remove_file(path)?;
    // A confirmed write may already be between its durable intent and receipt.
    while server.requests.load(Ordering::Relaxed) > 0 {
        std::thread::sleep(Duration::from_millis(30));
    }
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_comparison_code_is_not_a_ticket_and_a_ticket_can_only_be_used_once() {
        let mut g = Grants::default();
        let challenge = g.begin(String::new()).unwrap();
        let ticket = challenge["ticket"].as_str().unwrap();
        assert!(g.redeem(challenge["code"].as_str().unwrap()).is_err());
        assert_eq!(g.redeem(ticket).unwrap(), json!({"pending":true}));
        g.challenges.get_mut(ticket).unwrap().approval = Some((vec![], false));
        let grant = g.redeem(ticket).unwrap();
        let session = g.sessions[grant["session"].as_str().unwrap()].clone();
        assert!(!session.owner && session.valid());
        assert!(g.redeem(ticket).is_err());
        g.revoke();
        assert!(!session.valid());
    }
    #[test]
    fn pasting_selects_only_the_intended_waiting_tab_and_never_approves_it() {
        let mut g = Grants::default();
        let folder = "dir_aaaaaaaaaaaaaaaaaaaaaaaa";
        let first = g.begin(folder.into()).unwrap();
        let code = first["code"].as_str().unwrap();
        let ticket = first["ticket"].as_str().unwrap();
        assert_eq!(g.compare(folder, None).unwrap(), code);
        let other = g.begin(folder.into()).unwrap();
        assert!(g.compare(folder, None).is_err());
        assert!(
            g.compare("dir_bbbbbbbbbbbbbbbbbbbbbbbb", Some(code))
                .is_err()
        );
        assert_eq!(g.compare(folder, Some(code)).unwrap(), code);
        assert_eq!(g.redeem(ticket).unwrap(), json!({"pending":true}));
        assert_eq!(
            g.redeem(other["ticket"].as_str().unwrap()).unwrap(),
            json!({"pending":true})
        );
        g.challenges.get_mut(ticket).unwrap().approval = Some((vec![], false));
        assert!(g.compare(folder, Some(code)).is_err());
        g.expire();
        let second = other["ticket"].as_str().unwrap();
        g.challenges.get_mut(second).unwrap().at -= PAIR_TTL;
        g.expire();
        assert!(g.compare(folder, other["code"].as_str()).is_err());
        assert!(g.sessions.is_empty());
    }

    #[test]
    fn expired_requests_cannot_claim_a_grant() {
        let mut g = Grants::default();
        let challenge = g.begin(String::new()).unwrap();
        let ticket = challenge["ticket"].as_str().unwrap();
        g.challenges.get_mut(ticket).unwrap().at -= PAIR_TTL;
        assert!(g.redeem(ticket).is_err());
        for _ in 1..30 {
            g.begin(String::new()).unwrap();
        }
        assert!(g.begin(String::new()).is_err());
    }
}
